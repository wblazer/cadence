use super::*;
use cadence_audio::RecordingStatus;
use std::time::Instant;

#[cfg(test)]
mod tests;

pub(super) struct Run {
    cue: f64,
    preroll: f64,
    seconds: f64,
    count: bool,
    pub offset: Option<f64>,
    pub remaining: u32,
    output_failed: bool,
    issues: Option<(u64, (u64, u64))>,
}

impl Run {
    fn plan(e: &Editor) -> Result<(Self, Project)> {
        let [a, b] = e.range;
        let mut p = (*e.doc).clone();
        let c = e.lead();
        ensure!(!c.muted, "Unmute this lead before punching in");
        p.require_audio()?;
        let seconds = p.seconds_between(a, b);
        ensure!(seconds >= 0.1, "Punch at least 100 ms");
        let bar = p.measure(a);
        let count = e.roll == Roll::Count || e.roll == Roll::Backing && bar.index == 0;
        let cue = if e.roll == Roll::Backing && !count {
            p.bar_start(bar.index - 1)
        } else {
            a
        };
        let preroll = p.seconds_between(cue, a);
        let start = c.start;
        let lead = p.clip_mut(c.id)?;
        let left = a - start;
        if left < MIN_BEAT || cue >= a {
            lead.muted = true;
        } else {
            let duration = e.doc.duration(start, left);
            let mut audio = c
                .audio
                .unwrap()
                .slice(0., duration, e.doc.duration(c.start, c.length));
            if duration * audio.speed * e.doc.sample(audio.source).unwrap().sample_rate as f64 >= 1.
            {
                if audio.fade_out == 0. {
                    audio.fade_out = duration.min(0.004);
                }
                lead.length = left;
                lead.audio = Some(audio);
            } else {
                lead.muted = true;
            }
        }
        p.loop_start = a;
        p.loop_end = b;
        p.looping = e.cycle;
        p.metronome = e.click || e.roll == Roll::Backing;
        p.validate()?;
        Ok((
            Run {
                cue,
                preroll,
                seconds,
                count,
                offset: None,
                remaining: 0,
                output_failed: false,
                issues: None,
            },
            p,
        ))
    }

    fn align(&mut self, input: Option<Instant>, output: Option<Instant>) {
        if let (Some(input), Some(output)) = (input, output) {
            let time = output.saturating_duration_since(input).as_secs_f64()
                - input.saturating_duration_since(output).as_secs_f64();
            self.offset = Some(time + self.preroll);
        }
    }
}

impl Editor {
    pub fn count_left(&self) -> u32 {
        self.run.as_ref().map_or(0, |r| r.remaining)
    }
    pub fn progress(&self, seconds: f64) -> Option<f64> {
        let run = self.run.as_ref()?;
        Some((seconds - run.offset?) / run.seconds)
    }

    fn collect(&mut self, run: &Run, sample: Arc<Sample>, next: u64) -> Result<usize> {
        let mut at = run.offset.context("Stopped before playback started")?;
        let mut doc = (*self.doc).clone();
        let axis = self.axis();
        let id = next.max(doc.next_id());
        let total = sample.seconds();
        let rate = sample.sample_rate as f64;
        let mut n = self.count();
        ensure!(
            !self.cycle
                || (total - at) / run.seconds * size_of::<TakeLane>() as f64
                    <= (32 * 1024 * 1024) as f64,
            "Too many short loops for the 32 MiB score"
        );
        let initial = n;
        doc.media.push(Media { id, sample });
        let mut first = n + 1;
        while at < total {
            let skipped = (-at).max(0.);
            let begin = at.max(0.);
            let duration = (total - begin).min(run.seconds - skipped);
            if duration >= 0.04 && duration * rate >= 1. {
                let start = doc.beat_after(self.range[0], skipped);
                let partial = duration + 1. / rate < run.seconds;
                let name = format!(
                    "Pass {:02}{}",
                    n + 1,
                    if partial { " · partial" } else { "" }
                );
                let lane = axis.lane(
                    &doc,
                    start,
                    duration,
                    name,
                    AudioRegion {
                        source: id,
                        offset: begin,
                        ..Default::default()
                    },
                );
                n = doc.push_take(self.clip, lane)?;
                if !partial {
                    first = n;
                }
            }
            if !self.cycle {
                break;
            }
            at += run.seconds;
        }
        ensure!(n > initial, "Stopped before a usable phrase was recorded");
        doc.validate()?;
        self.doc = Arc::new(doc);
        self.history.clear();
        self.selected = first;
        self.scroll = first.saturating_sub(1);
        Ok(n - initial)
    }
}

impl Studio {
    pub fn start_punch(&mut self) {
        if let Err(e) = self.arm_punch() {
            self.error(format!("{e:#}"));
        }
    }

    fn arm_punch(&mut self) -> Result<()> {
        self.ensure_audio_ready()?;
        ensure!(
            self.input
                .take
                .as_ref()
                .is_none_or(|t| t.phase == Phase::Review),
            "Finish recording first"
        );
        let editor = self.input.editor.as_ref().context("Open the comp editor")?;
        ensure!(
            editor.run.is_none() && self.busy == 0,
            "Wait until the previous operation finishes"
        );
        ensure!(
            self.engine.is_some() && !self.missing_output(),
            "Connect an output to record against the song"
        );
        let (run, p) = Run::plan(editor)?;
        self.stop_review();
        self.seek(run.cue);
        self.engine.as_mut().unwrap().update(Arc::new(p));
        self.input.take = None;
        self.input.editor.as_mut().unwrap().run = Some(run);
        if let Err(e) = self.begin_capture() {
            self.input.editor.as_mut().unwrap().run = None;
            self.update_engine();
            return Err(e);
        }
        Ok(())
    }

    pub(crate) fn punch_levels(&mut self, levels: RecordingStatus, opening: bool) {
        let missing = self.missing_output();
        let Some(e) = &mut self.input.editor else {
            return;
        };
        let Some(run) = &mut e.run else {
            return;
        };
        let Some(engine) = &mut self.engine else {
            return;
        };
        if opening {
            engine.play_punch(run.cue, run.count);
            run.issues = Some((engine.xruns(), engine.media_status()));
            self.status.playing = true;
        }
        let (anchor, remaining) = engine.punch_clock();
        run.remaining = remaining;
        run.align(levels.started, anchor);
        run.output_failed |= missing
            || run
                .issues
                .is_some_and(|i| i != (engine.xruns(), engine.media_status()));
        if missing
            || (!e.cycle
                && run
                    .offset
                    .is_some_and(|x| levels.seconds >= x + run.seconds))
        {
            self.stop_capture();
        }
    }

    pub(crate) fn finish_punch(&mut self) {
        self.update_engine();
        let Some(e) = self.input.editor.as_mut() else {
            return;
        };
        let Some(run) = e.run.take() else {
            return;
        };
        e.setup = false;
        let Some(t) = self.input.take.as_ref() else {
            return;
        };
        let Some(sample) = &t.audio else {
            return;
        };
        match e.collect(&run, sample.clone(), self.session.next_id()) {
            Ok(n) => {
                let warning = if run.output_failed
                    || t.levels.is_some_and(|l| l.failed || l.dropped_frames > 0)
                {
                    "Interrupted · "
                } else if t.peak >= 0.995 {
                    "Check clipping · "
                } else if t.peak < 0.001 {
                    "Very quiet · "
                } else {
                    ""
                };
                e.note = format!("{warning}{n} new · WAV in Imports · Paint to use");
            }
            Err(err) => {
                self.input.take = None;
                self.error(format!("{err:#} · WAV in Imports"));
            }
        }
    }
}
