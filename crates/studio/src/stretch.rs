use crate::{Studio, storage, ui::Modal};
use anyhow::{Context, Result, ensure};
use cadence_audio::{MediaWriter, Stretch};
use cadence_core::*;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};

#[cfg(test)]
mod tests;

type Rendered = (Arc<Sample>, usize);

#[derive(Default)]
struct Progress {
    stopped: AtomicBool,
    percent: AtomicUsize,
}

struct Active {
    revision: u64,
    snapshot: Arc<Project>,
    selected: (Option<u64>, Option<u64>),
    author: Author,
    plan: Arc<StretchPlan>,
    progress: Arc<Progress>,
    result: mpsc::Receiver<Result<Rendered>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.progress.stopped.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct State {
    active: Option<Active>,
    job: u64,
    status: Value,
}

impl State {
    pub fn active(&self) -> bool {
        self.active.is_some()
    }

    pub fn selected(&self, track: Option<u64>, clip: Option<u64>) {
        if let Some(a) = &self.active
            && a.selected != (track, clip)
        {
            a.progress.stopped.store(true, Ordering::Relaxed);
        }
    }

    pub fn progress(&self) -> Option<(u64, usize, Author)> {
        let a = self.active.as_ref()?;
        Some((
            self.job,
            a.progress.percent.load(Ordering::Relaxed),
            a.author,
        ))
    }

    pub fn status(&self, revision: u64) -> Value {
        if self.active() || self.status["revision"] == revision {
            self.status.clone()
        } else {
            Value::Null
        }
    }
}

impl Studio {
    pub fn start_stretch(&mut self, request: StretchRequest, author: Author) -> Result<Value> {
        ensure!(!self.stretch.active(), "A stretch is already rendering");
        ensure!(!self.hand_editing(), "Finish editing before stretching");
        let snapshot = self.session.project().clone();
        let plan = Arc::new(request.plan(&snapshot, self.selection.clip)?);
        let revision = self.session.revision();
        let job = self.stretch.job.max(revision) + 1;
        let mut status = json!({
            "job":job, "clip":plan.clip, "author":author, "revision":revision,
            "state":"rendering", "percent":0, "beats":plan.beats, "seconds":plan.seconds,
            "semitones":request.semitones, "mode":plan.mode, "anchors":request.anchors.len(),
            "restore":plan.restore, "input_source":plan.input.source,
        });
        if plan.restore {
            self.stage_stretch(&plan, author, None, "Restore original window")?;
            status["state"] = "ready".into();
            status["percent"] = 100.into();
            status["revision"] = self.session.revision().into();
        } else {
            let progress = Arc::new(Progress::default());
            let (tx, result) = mpsc::sync_channel(1);
            let active = Active {
                revision,
                snapshot: snapshot.clone(),
                author,
                selected: (self.selection.track, self.selection.clip),
                plan: plan.clone(),
                progress: progress.clone(),
                result,
            };
            let wake = self.services.as_ref().map(|s| s.wake.clone());
            std::thread::Builder::new()
                .name("cadence-stretch".into())
                .spawn(move || {
                    let _ = tx.send(render(&snapshot, &plan, &progress, &storage::home()));
                    if let Some(wake) = wake {
                        wake();
                    }
                })?;
            self.stretch.active = Some(active);
            self.busy += 1;
        }
        self.stretch.job = job;
        self.stretch.status = status.clone();
        Ok(status)
    }

    pub fn cancel_stretch(&mut self, job: u64, author: Author) -> Result<Value> {
        let active = self
            .stretch
            .active
            .as_ref()
            .context("No stretch is running")?;
        ensure!(self.stretch.job == job, "Stale stretch job ID");
        ensure!(
            author == Author::You || active.author == Author::Agent,
            "Only the musician can cancel their render"
        );
        active.progress.stopped.store(true, Ordering::Relaxed);
        self.stretch.status["state"] = "cancelling".into();
        Ok(self.stretch.status.clone())
    }

    pub fn pump_stretch(&mut self) -> bool {
        let Some(a) = &self.stretch.active else {
            return false;
        };
        let stale = a.revision != self.session.revision()
            || !Arc::ptr_eq(&a.snapshot, self.session.project())
            || a.selected != (self.selection.track, self.selection.clip)
            || self.session.variation().is_some()
            || self.hand_editing()
            || self.recording.is_some()
            || self.input.take.is_some()
            || (a.author == Author::Agent && self.ui.editing_dialog())
            || (a.author == Author::You && self.ui.modal != Some(Modal::Stretch));
        if stale {
            a.progress.stopped.store(true, Ordering::Relaxed);
        }
        let result = match a.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                let percent = a.progress.percent.load(Ordering::Relaxed);
                let changed = self.stretch.status["percent"] != percent;
                self.stretch.status["percent"] = percent.into();
                return changed;
            }
            Err(_) => Err(anyhow::anyhow!("Stretch worker stopped unexpectedly")),
            Ok(r) => r,
        };
        let active = self.stretch.active.take().unwrap();
        self.busy = self.busy.saturating_sub(1);
        if active.progress.stopped.load(Ordering::Relaxed) {
            self.stretch.status["state"] = "cancelled".into();
            self.stretch.status["revision"] = self.session.revision().into();
            if stale {
                self.stretch.status["error"] = "Song or selection changed".into();
            }
            return true;
        }
        let result = result.and_then(|(sample, hits)| {
            let shift = self.stretch.status["semitones"]
                .as_f64()
                .unwrap_or_default();
            let label = if shift == 0. {
                format!("Stretch · {:.3} s", active.plan.seconds)
            } else {
                format!("Pitch {shift:+.2} st · {:.3} s", active.plan.seconds)
            };
            self.stage_stretch(&active.plan, active.author, Some(sample), &label)?;
            self.stretch.status["attacks"] = hits.into();
            Ok(())
        });
        if let Err(e) = result {
            let problem = format!("{e:#}");
            self.stretch.status["state"] = "failed".into();
            self.stretch.status["error"] = problem.clone().into();
            if active.author == Author::You {
                self.error(problem);
            }
        } else {
            self.stretch.status["state"] = "ready".into();
            self.stretch.status["percent"] = 100.into();
            self.stretch.status["revision"] = self.session.revision().into();
        }
        true
    }

    fn stage_stretch(
        &mut self,
        plan: &StretchPlan,
        author: Author,
        sample: Option<Arc<Sample>>,
        label: &str,
    ) -> Result<()> {
        plan.stage(&mut self.session, author, sample, label)?;
        self.prepare_comparison(Some((plan.start, plan.start + plan.beats)));
        self.normalize_selection();
        self.update_engine();
        if author == Author::You {
            self.dismiss();
            self.act(Command::Cue { enabled: true });
        }
        self.message(format!("Take B · {label}"));
        Ok(())
    }
}

fn render(
    p: &Project,
    plan: &StretchPlan,
    progress: &Progress,
    root: &std::path::Path,
) -> Result<Rendered> {
    let a = plan.input;
    let source = p.sample(a.source).context("Missing stretch source")?;
    let rate = source.sample_rate;
    let first = (a.offset * rate as f64).round() as usize;
    let last = ((a.offset + plan.input_seconds * a.speed) * rate as f64).round() as usize;
    ensure!(
        first < last && last <= source.frame_count(),
        "Trim is outside the recording"
    );
    let output = (plan.seconds * a.speed * rate as f64 - 1e-8).ceil() as usize;
    ensure!(
        output > 0 && output <= WAV_FRAMES,
        "Stretch would exceed one WAV source"
    );
    let mut writer = MediaWriter::new(root, rate)?;
    let spec = Stretch {
        rate,
        input: last - first,
        output,
        semitones: plan.pitch,
        drums: plan.mode == StretchMode::Drums,
    };
    let hits = spec.render(
        |x| plan.position(p, x),
        |from, dst| {
            if a.reverse {
                source.read_frames(last - from - dst.len(), dst)?;
                dst.reverse();
                Ok(())
            } else {
                source.read_frames(first + from, dst)
            }
        },
        |data| writer.write(data),
        |n| {
            ensure!(
                !progress.stopped.load(Ordering::Relaxed),
                "Stretch cancelled"
            );
            progress.percent.store(
                (n as u64 * 100 / output as u64).min(99) as usize,
                Ordering::Relaxed,
            );
            Ok(())
        },
    )?;
    let name: String = source.name.chars().take(53).collect();
    let sample = writer.finish(
        format!("{name} · Stretch"),
        MAX_SAMPLE_FRAMES.saturating_sub(p.sample_frames()),
    )?;
    Ok((sample, hits))
}
