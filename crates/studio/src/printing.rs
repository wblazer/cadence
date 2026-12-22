use crate::{Studio, storage, ui::Modal};
use anyhow::{Context, Result, ensure};
use cadence_audio::PrintSpan;
use cadence_bridge::Call;
use cadence_core::*;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};

#[cfg(test)]
mod tests;

#[derive(Default)]
struct Progress {
    stopped: AtomicBool,
    percent: AtomicUsize,
}

#[derive(Clone, Copy)]
enum Task {
    Print {
        span: PrintSpan,
        frames: usize,
        next: u64,
    },
    Return {
        print: u64,
    },
}

impl Task {
    fn run(
        self,
        snapshot: &Project,
        source: u64,
        rate: u32,
        progress: &Progress,
    ) -> Result<Project> {
        let check = || {
            ensure!(!progress.stopped.load(Ordering::Relaxed), "Print cancelled");
            Ok(())
        };
        match self {
            Self::Print { span, frames, next } => {
                let root = storage::home();
                storage::directory(&root)?;
                let printed =
                    cadence_audio::print_track(snapshot, source, rate, &root, span, |done| {
                        progress.percent.store(
                            (done as u64 * 100 / frames as u64).min(99) as usize,
                            Ordering::Relaxed,
                        );
                        check()
                    })?;
                install(snapshot, source, next, printed, span)
            }
            Self::Return { print } => {
                let t = snapshot.print_source(source)?;
                let mut checked = std::collections::HashSet::new();
                for slot in t.plugins.iter().filter(|slot| !slot.bypass) {
                    check()?;
                    let entry =
                        cadence_clap::lookup(&slot.id).context("Plug-in is no longer approved")?;
                    if checked.insert((entry.binary.path.clone(), entry.binary.sha256.clone())) {
                        entry
                            .verify_binary()
                            .with_context(|| format!("Restore or bypass {}", slot.name))?;
                    }
                }
                if snapshot.sources().any(|s| s.missing()) {
                    let mut isolated = snapshot.clone();
                    isolated.tracks.retain(|t| t.id == source);
                    isolated.reconcile_sources(snapshot);
                    isolated.require_audio()?;
                }
                let mut result = snapshot.clone();
                result.transfer_part(print, source)?;
                Ok(result)
            }
        }
    }
}

struct Active {
    author: Author,
    revision: u64,
    snapshot: Arc<Project>,
    shelf: Option<u64>,
    selected: (Option<u64>, Option<u64>),
    task: Task,
    source: u64,
    rate: u32,
    progress: Arc<Progress>,
    result: mpsc::Receiver<Result<Project>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.progress.stopped.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct State {
    active: Option<Active>,
    pub reply: Option<Call>,
    job: u64,
    status: Value,
}

impl State {
    pub fn active(&self) -> bool {
        self.active.is_some()
    }

    pub fn returning(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| matches!(a.task, Task::Return { .. }))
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

    pub fn status(&self, revision: u64) -> &Value {
        if self.active() || self.status["revision"] == revision {
            &self.status
        } else {
            &Value::Null
        }
    }
}

impl Studio {
    fn can_print(&self) -> Result<()> {
        self.ensure_audio_ready()?;
        ensure!(!self.source_active(), "Finish auditioning audio first");
        ensure!(!self.printing.active(), "A track is already printing");
        ensure!(
            !self.hand_editing() && !self.stretch.active(),
            "Finish the current edit first"
        );
        ensure!(
            self.recording.is_none() && self.input.take.is_none(),
            "Finish recording first"
        );
        ensure!(
            self.session.variation().is_none(),
            "Keep or discard the take first"
        );
        Ok(())
    }

    pub fn start_print(&mut self, track: u64, span: PrintSpan, author: Author) -> Result<Value> {
        self.can_print()?;
        let rate = self.status.sample_rate;
        let snapshot = self.session.project();
        let source = snapshot.print_source(track)?;
        ensure!(
            span == PrintSpan::Plugins || !source.muted,
            "Unmute this track before printing it"
        );
        let rack = source.plugins.iter().any(|p| !p.bypass);
        ensure!(
            span != PrintSpan::Plugins || rack,
            "Turn on at least one plug-in to print"
        );
        let frames = span.frames(snapshot, rate)?;
        let next = self.session.next_id();
        ensure!(next <= MAX_ID - 2, "Not enough free IDs for a print");
        self.start_task(track, Task::Print { span, frames, next }, author)
    }

    fn start_task(&mut self, track: u64, task: Task, author: Author) -> Result<Value> {
        let rate = self.status.sample_rate;
        let snapshot = self.session.project().clone();
        let source = snapshot.print_source(track)?;
        let shelf = source
            .plugins
            .iter()
            .any(|p| !p.bypass)
            .then(cadence_clap::generation);
        cadence_clap::check(&source.plugins)?;
        let revision = self.session.revision();
        let job = self.printing.job.max(revision) + 1;
        let progress = Arc::new(Progress::default());
        let (tx, result) = mpsc::sync_channel(1);
        let active = Active {
            author,
            revision,
            snapshot: snapshot.clone(),
            shelf,
            selected: (self.selection.track, self.selection.clip),
            source: track,
            task,
            rate,
            progress: progress.clone(),
            result,
        };
        let wake = self.services.as_ref().map(|s| s.wake.clone());
        std::thread::Builder::new()
            .name("cadence-print".into())
            .spawn(move || {
                let _ = tx.send(task.run(&snapshot, track, rate, &progress));
                if let Some(wake) = wake {
                    wake();
                }
            })?;
        self.printing.job = job;
        self.printing.active = Some(active);
        self.printing.status = match task {
            Task::Print { span, frames, .. } => json!({
                "job":job,"state":"rendering","source":track,"author":author,"revision":revision,
                "sample_rate":rate,"frames":frames,"percent":0,"include_release":span == PrintSpan::Track,
            }),
            Task::Return { print } => json!({
                "job":job,"state":"verifying","source":track,"track":print,"author":author,"revision":revision,
            }),
        };
        self.busy += 1;
        Ok(self.printing.status.clone())
    }

    pub fn cancel_print(&mut self, job: u64, author: Author) -> Result<Value> {
        let a = self
            .printing
            .active
            .as_ref()
            .context("No track is printing")?;
        ensure!(self.printing.job == job, "Stale print job ID");
        ensure!(
            author == Author::You || author == a.author,
            "Only the musician can cancel their print"
        );
        a.progress.stopped.store(true, Ordering::Relaxed);
        self.printing.status["state"] = "cancelling".into();
        Ok(self.printing.status.clone())
    }

    pub fn pump_print(&mut self) -> bool {
        let Some(a) = &self.printing.active else {
            return false;
        };
        let stale = a.revision != self.session.revision()
            || !Arc::ptr_eq(&a.snapshot, self.session.project())
            || a.rate != self.status.sample_rate
            || a.shelf.is_some_and(|g| g != cadence_clap::generation())
            || a.selected != (self.selection.track, self.selection.clip)
            || self.session.variation().is_some()
            || self.hand_editing()
            || self.source_active()
            || self.ensure_audio_ready().is_err()
            || self.recording.is_some()
            || self.input.take.is_some()
            || self.stretch.active()
            || (a.author == Author::Agent
                && (self.ui.editing_dialog() || self.midi_input.performing()))
            || (a.author == Author::You && self.ui.modal != Some(Modal::Print));
        if stale {
            a.progress.stopped.store(true, Ordering::Relaxed);
        }
        let result = match a.result.try_recv() {
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("Print worker stopped unexpectedly"))
            }
            Err(mpsc::TryRecvError::Empty) => {
                let percent = a.progress.percent.load(Ordering::Relaxed);
                let changed = self.printing.status["percent"] != percent;
                self.printing.status["percent"] = percent.into();
                return changed;
            }
            Ok(r) => r,
        };
        let active = self.printing.active.take().unwrap();
        self.busy = self.busy.saturating_sub(1);
        let cancelled = active.progress.stopped.load(Ordering::Relaxed);
        let result = if cancelled {
            Err(anyhow::anyhow!(if stale {
                "Print cancelled · Song, selection or setup changed"
            } else {
                "Print cancelled"
            }))
        } else {
            result.and_then(|project| match active.task {
                Task::Print { next, .. } => self.finish_print(project, next, active.author),
                Task::Return { .. } => self.finish_return(project, active.source, active.author),
            })
        };
        let revision = self.session.revision();
        self.printing.status["revision"] = revision.into();
        if let Err(error) = result {
            let message = format!("{error:#}");
            self.printing.status["state"] = if cancelled { "cancelled" } else { "failed" }.into();
            self.printing.status["error"] = message.clone().into();
            if let Some(call) = self.printing.reply.take() {
                call.respond(Response::failure(revision, message));
            } else if active.author == Author::You && !cancelled {
                self.error(message);
            }
        } else if let Some(call) = self.printing.reply.take() {
            call.respond(Response::success(revision, self.summary()));
        }
        true
    }

    fn finish_print(&mut self, project: Project, track: u64, author: Author) -> Result<()> {
        let disk = project
            .media
            .last()
            .is_some_and(|m| m.sample.disk.is_some());
        self.session
            .commit("Print audio · source muted", author, Arc::new(project))?;
        self.select(Some(track), Some(track + 1), None, Some(Panel::Notes))?;
        self.changed();
        self.printing.status["state"] = "ready".into();
        self.printing.status["percent"] = 100.into();
        self.printing.status["track"] = track.into();
        self.printing.status["clip"] = (track + 1).into();
        self.printing.status["disk"] = disk.into();
        if author == Author::You {
            self.dismiss();
        }
        self.message(if disk {
            "Printed · Original muted · Save with .media folder"
        } else {
            "Printed · Original muted · Track → Return to source"
        });
        Ok(())
    }

    pub fn return_to_source(&mut self, track: u64, source: u64, author: Author) -> Result<Value> {
        self.can_print()?;
        let p = self.session.project();
        let print = p.print_source(track)?;
        ensure!(
            print.print_source == Some(source),
            "Not the linked source of this print"
        );
        let original = p.print_source(source)?;
        ensure!(
            !print.muted && original.muted,
            "Switch from an active print to its muted source"
        );
        self.start_task(source, Task::Return { print: track }, author)
    }

    fn finish_return(&mut self, project: Project, source: u64, author: Author) -> Result<()> {
        self.session
            .commit("Return to source · print muted", author, Arc::new(project))?;
        self.select(Some(source), None, None, Some(Panel::Notes))?;
        self.changed();
        self.printing.status["state"] = "restored".into();
        if author == Author::You {
            self.dismiss();
        }
        self.message("Source active · Audio print kept muted");
        Ok(())
    }
}

fn install(
    project: &Project,
    track: u64,
    next: u64,
    print: cadence_audio::PrintedTrack,
    span: PrintSpan,
) -> Result<Project> {
    let mut result = project.clone();
    let index = project
        .tracks
        .iter()
        .position(|t| t.id == track)
        .context("No print source")?;
    let mut target = result.tracks[index].clone();
    let sample = print.sample;
    target.id = next;
    target.print_source = Some(track);
    target.print_latency = print.latency;
    target.name = sample.name.clone();
    target.plugins.clear();
    target.sample_source = None;
    target.patch = Patch {
        fx_graph: target.patch.fx_graph,
        fx_wet: target.patch.fx_wet,
        tone: target.patch.tone,
        resonance: target.patch.resonance,
        width: target.patch.width,
        morph: target.patch.morph,
        motion: target.patch.motion,
        ..Patch::default()
    };
    let end = match span {
        PrintSpan::Track => project.sample_at(project.length, sample.sample_rate) as u32,
        PrintSpan::Plugins => sample.frame_count() as u32,
    };
    target.clips = vec![Clip {
        id: next + 1,
        length: project.length,
        name: target.name.clone(),
        audio: Some(AudioRegion {
            source: next + 2,
            print_end: Some(end),
            ..Default::default()
        }),
        ..Default::default()
    }];
    result.media.push(Media {
        id: next + 2,
        sample,
    });
    result.tracks.insert(index + 1, target);
    result.transfer_part(track, next)?;
    result.validate()?;
    Ok(result)
}
