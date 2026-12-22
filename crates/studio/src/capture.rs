use crate::{Studio, storage};
use anyhow::{Context, Result, bail, ensure};
use cadence_audio::{Recorder, RecordingStatus};
use cadence_core::*;
use rune::Waker;
use serde::Serialize;
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Opening,
    Recording,
    Finishing,
    Cancelling,
    Review,
}

enum Report {
    Levels(RecordingStatus, f64),
    Finished(Result<Option<Arc<Sample>>>),
}

pub struct Take {
    pub beat: f64,
    pub phase: Phase,
    pub levels: Option<RecordingStatus>,
    pub peak: f32,
    pub limit: f64,
    pub audio: Option<Arc<Sample>>,
    pub audition: bool,
    reports: mpsc::Receiver<Report>,
    finish: mpsc::Sender<bool>,
}

#[derive(Default)]
pub struct Input {
    pub editor: Option<crate::takes::Editor>,
    pub fixture: Option<String>,
    pub backing: bool,
    pub take: Option<Take>,
}

fn record(
    source: crate::audio_setup::Source,
    name: String,
    (seconds, frames): (f64, usize),
    embed: usize,
    finish: mpsc::Receiver<bool>,
    reports: &mpsc::SyncSender<Report>,
    wake: &Waker,
) -> Result<Option<Arc<Sample>>> {
    let mut recorder = if let Some(fixture) = source.fixture {
        let sample = storage::input_fixture(&fixture)?;
        ensure!(
            sample.frame_count() <= frames && sample.seconds() <= seconds,
            "Test input exceeds the remaining recording time"
        );
        Recorder::from_fixture(sample)?
    } else {
        Recorder::prepare_input(seconds, frames, &source.input, source.profile)
            .map_err(|e| anyhow::anyhow!(cadence_audio::devices::explain(&e)))?
    };
    if !matches!(finish.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        return Ok(None);
    }
    let mut writer = storage::take_writer(&name, recorder.sample_rate())?;
    recorder.begin()?;
    let mut last_input = std::time::Instant::now();
    let mut last_seconds = 0.;
    let mut stalled = false;
    loop {
        recorder
            .drain(&mut writer)
            .context("Write interrupted · Check Imports for the last complete audio")?;
        let status = recorder.status();
        if status.seconds > last_seconds {
            last_input = std::time::Instant::now();
            last_seconds = status.seconds;
        } else if last_input.elapsed() > Duration::from_secs(4) {
            stalled = true;
            break;
        }
        if matches!(
            reports.try_send(Report::Levels(status, recorder.limit_seconds())),
            Err(mpsc::TrySendError::Disconnected(_))
        ) {
            break;
        }
        wake();
        if status.failed || status.full {
            break;
        }
        match finish.recv_timeout(Duration::from_millis(42)) {
            Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
    }
    let duration = recorder.limit_seconds();
    let mut status = recorder
        .stop_into(&mut writer)
        .context("Check Imports for the last complete audio")?;
    status.failed |= stalled;
    ensure!(
        !stalled || status.seconds > 0.,
        "Input stalled · Check the selected device"
    );
    let audio = writer
        .finish(name, embed)
        .context("Check Imports for the last complete audio")?;
    let _ = reports.send(Report::Levels(status, duration));
    Ok(Some(audio))
}

impl Studio {
    pub fn song_beat(&self) -> f64 {
        self.input
            .take
            .as_ref()
            .filter(|take| take.audition)
            .map_or(self.status.beat, |take| take.beat)
    }

    pub fn capture_limits(&self) -> Result<(f64, usize)> {
        ensure!(
            !self.silent || self.input.fixture.is_some(),
            "Audio input is disabled in silent mode"
        );
        ensure!(self.recording.is_none(), "Finish recording notes first");
        ensure!(
            self.session.variation().is_none(),
            "Keep or discard the pending variation first"
        );
        ensure!(self.preview.is_none(), "Finish your current edit first");
        let project = self
            .input
            .editor
            .as_ref()
            .map_or(self.session.project(), |e| &e.doc);
        ensure!(
            self.input.editor.is_some() || project.clip_count() < MAX_CLIPS,
            "Make room for one more clip first"
        );
        ensure!(
            project.media.len() < MAX_CLIPS,
            "Make room for another recording first"
        );
        let reserve = if self.input.editor.is_some() { 0 } else { 2 };
        ensure!(
            self.session.next_id().max(project.next_id()) <= MAX_ID - reserve,
            "The song has run out of object IDs"
        );
        let frames = WAV_FRAMES;
        let seconds = if self.input.editor.is_some() {
            WAV_FRAMES as f64 / 8000.
        } else {
            project.seconds_between(self.status.beat, MAX_BEATS)
        };
        ensure!(
            seconds >= 0.1 && frames >= 800,
            "Not enough room for a recording at this position"
        );
        Ok((seconds, frames))
    }

    pub fn start_capture(&mut self) {
        if let Err(error) = self.begin_capture() {
            self.error(format!("{error:#}"));
        }
    }

    pub(crate) fn begin_capture(&mut self) -> Result<()> {
        ensure!(
            self.input.take.is_none(),
            "An audio take is already in progress"
        );
        ensure!(self.busy == 0, "Wait for file operations to finish");
        let (seconds, frames) = self.capture_limits()?;
        self.ensure_audio_ready()?;
        let draft = self
            .input
            .editor
            .as_ref()
            .map_or(self.session.project(), |e| &e.doc);
        let embed = MAX_SAMPLE_FRAMES.saturating_sub(draft.sample_frames());
        let wake = self
            .services
            .as_ref()
            .context("Studio is still starting")?
            .wake
            .clone();
        let source = self.capture_source();
        let (finish, commands) = mpsc::channel();
        let (send, reports) = mpsc::sync_channel(3);
        let number = self
            .session
            .project()
            .tracks
            .iter()
            .filter_map(|t| t.name.strip_prefix("Take ")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let name = if self.input.editor.is_some() {
            format!("Punch {number:02}")
        } else {
            format!("Take {number:02}")
        };
        self.stop(false);
        self.notice = None;
        std::thread::Builder::new()
            .name("cadence-capture".into())
            .spawn(move || {
                let result = record(
                    source,
                    name,
                    (seconds, frames),
                    embed,
                    commands,
                    &send,
                    &wake,
                );
                let _ = send.send(Report::Finished(result));
                wake();
            })?;
        self.input.take = Some(Take {
            beat: self.status.beat,
            phase: Phase::Opening,
            levels: None,
            peak: 0.,
            limit: seconds,
            audio: None,
            audition: false,
            reports,
            finish,
        });
        Ok(())
    }

    pub fn stop_capture(&mut self) {
        let Some(take) = &mut self.input.take else {
            return;
        };
        match take.phase {
            Phase::Opening | Phase::Recording => {
                let accept = take.phase == Phase::Recording;
                let _ = take.finish.send(accept);
                take.phase = if accept {
                    Phase::Finishing
                } else {
                    Phase::Cancelling
                };
                self.stop(false);
            }
            Phase::Review => {
                self.end_audition();
                self.error("Add this take to the song or set it aside before closing.");
            }
            _ => (),
        }
    }

    pub fn discard_capture(&mut self) {
        let Some(take) = &mut self.input.take else {
            return;
        };
        if take.phase == Phase::Review {
            self.end_audition();
            self.input.take = None;
            self.notice = None;
        } else {
            let _ = take.finish.send(false);
            take.phase = Phase::Cancelling;
            self.stop(false);
        }
    }

    pub fn pump_capture(&mut self) -> bool {
        let mut changed = false;
        while let Some(take) = self.input.take.as_mut() {
            if take.phase == Phase::Review {
                if take.audition && !self.status.playing {
                    self.end_audition();
                    changed = true;
                }
                break;
            }
            let report = match take.reports.try_recv() {
                Ok(report) => report,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Report::Finished(Err(anyhow::anyhow!("Audio worker stopped")))
                }
            };
            changed = true;
            match report {
                Report::Levels(levels, limit) => {
                    take.peak = take.peak.max(levels.peak[0]).max(levels.peak[1]);
                    take.levels = Some(levels);
                    take.limit = limit;
                    let opening = take.phase == Phase::Opening;
                    if opening && self.input.editor.is_some() && levels.started.is_none() {
                        continue;
                    }
                    if opening {
                        take.phase = Phase::Recording;
                    }
                    if self.input.editor.is_some() {
                        self.punch_levels(levels, opening);
                    } else if opening && self.input.backing {
                        self.play();
                    }
                }
                Report::Finished(result) => {
                    let at = take.beat;
                    let cancelled = take.phase == Phase::Cancelling;
                    self.stop(false);
                    self.seek(at);
                    if !cancelled && let Ok(Some(audio)) = result {
                        let take = self.input.take.as_mut().unwrap();
                        take.phase = Phase::Review;
                        take.audio = Some(audio);
                    } else {
                        self.input.take = None;
                        if let Err(e) = result {
                            self.error(format!("Recording stopped · {e:#}"));
                        } else if matches!(result, Ok(Some(_))) {
                            self.message("Take set aside · Find its WAV in Imports");
                        }
                    }
                    if self.input.editor.is_some() {
                        self.finish_punch();
                    }
                    break;
                }
            }
        }
        changed
    }

    fn end_audition(&mut self) {
        if let Some(take) = &mut self.input.take
            && take.audition
        {
            take.audition = false;
            let beat = take.beat;
            self.stop(false);
            self.update_engine();
            self.seek(beat);
        }
    }

    pub fn audition_capture(&mut self) {
        let Some(take) = self.input.take.as_ref() else {
            return;
        };
        if take.audition {
            self.end_audition();
            return;
        }
        let Some(sample) = &take.audio else {
            return;
        };
        let empty = Project {
            bpm: self.session.project().bpm,
            looping: false,
            ..Project::default()
        };
        match storage::add_sample(&empty, sample.clone(), None, 0., 1) {
            Ok((mut project, _)) => {
                project.length = project.tracks[0].clips[0].length.max(0.25);
                project.loop_end = project.length;
                project.loop_start = 0.;
                if let Some(engine) = &mut self.engine {
                    self.input.take.as_mut().unwrap().audition = true;
                    engine.update(Arc::new(project));
                    engine.seek(0.);
                    engine.play();
                    self.status.playing = true;
                }
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    pub fn use_capture(&mut self) {
        self.end_audition();
        if let Err(e) = self.add_capture() {
            self.error(format!("{e:#}"));
        }
    }

    fn add_capture(&mut self) -> Result<()> {
        let take = self.input.take.as_ref().context("No audio take to use")?;
        let Some(sample) = &take.audio else {
            bail!("Finish recording before adding the take");
        };
        let (song, track) = storage::add_sample(
            self.session.project(),
            sample.clone(),
            None,
            take.beat,
            self.session.next_id(),
        )?;
        let label = format!("Record {}", sample.name);
        self.session.commit(&label, Author::You, Arc::new(song))?;
        self.input.take = None;
        self.changed();
        self.select(Some(track), None, None, Some(Panel::Notes))?;
        self.ui.modal = None;
        self.message(label);
        Ok(())
    }
}
