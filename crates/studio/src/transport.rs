use crate::studio::{Held, Recording, Studio, presets};
use anyhow::{Context, Result, bail, ensure};
use cadence_core::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

impl Studio {
    pub fn transport_state(&self) -> Value {
        let status = &self.status;
        json!({
            "playing":status.playing,"beat":self.song_beat(),"sample_rate":status.sample_rate,
            "device":status.device,"silent":self.silent,"master_peak":status.master,
            "track_peaks":status.tracks,"xruns":self.engine.as_ref().map(|e|e.xruns()),
            "recording":self.recording.is_some(),"held":self.held.len(),
            "comparison":self.cue.as_ref().map(|c|c.state()),
            "audio_take":self.input.take.as_ref().map(|take|json!({
                "phase":take.phase,"beat":take.beat,"audition":take.audition,
                "seconds":take.audio.as_ref().map_or_else(||take.levels.map_or(0.,|s|s.seconds),|s|s.frames.len() as f64/s.sample_rate as f64)
            })),
        })
    }

    pub fn transport(&mut self, command: Command, author: Author) -> Result<Value> {
        if self.input.take.is_some() {
            return Ok(self.transport_state());
        }
        match command {
            Command::Play => self.play(),
            Command::Cue { enabled } => self.cue_change(enabled)?,
            Command::Pause | Command::Stop => {
                self.finish_recording()?;
                if matches!(command, Command::Stop) {
                    self.leave_cue();
                }
                self.stop(matches!(command, Command::Stop));
            }
            Command::Seek { beat } => {
                ensure!(self.recording.is_none(), "Stop recording before seeking");
                ensure!(
                    (0. ..=self.project().length).contains(&beat),
                    "Seek inside the song"
                );
                if self
                    .cue
                    .as_ref()
                    .is_some_and(|c| c.active() && !(c.start..c.end).contains(&beat))
                {
                    self.leave_cue();
                }
                self.seek(beat);
            }
            Command::Preview {
                track,
                pitch,
                velocity,
                seconds,
            } => {
                let seconds = seconds.unwrap_or(0.32);
                ensure!(
                    (0.01..=12.).contains(&seconds),
                    "Preview length must be 0.01–12 seconds"
                );
                self.press(
                    track,
                    pitch,
                    velocity.unwrap_or(0.82),
                    Some(Duration::from_secs_f32(seconds)),
                )?;
            }
            Command::NoteOn {
                track,
                pitch,
                velocity,
            } => self.press(track, pitch, velocity.unwrap_or(0.82), None)?,
            Command::NoteOff { track, pitch } => self.release(track, pitch),
            Command::Panic => {
                self.release_all();
                if let Some(engine) = &mut self.engine {
                    engine.panic();
                }
            }
            Command::Record { enabled } => {
                if enabled {
                    self.start_recording(author)?;
                } else {
                    self.finish_recording()?;
                }
            }
            _ => bail!("Not a transport command"),
        }
        Ok(self.transport_state())
    }

    pub fn toggle_play(&mut self) {
        self.act(if self.status.playing {
            Command::Pause
        } else {
            Command::Play
        });
    }

    pub fn play(&mut self) {
        if self.status.beat >= self.project().length {
            self.seek(0.);
        }
        if let Some(engine) = &mut self.engine {
            engine.play();
        }
        self.status.playing = true;
    }

    pub fn stop(&mut self, reset: bool) {
        self.release_all();
        if let Some(engine) = &mut self.engine {
            engine.pause();
        }
        self.status.playing = false;
        if reset {
            self.seek(0.);
        }
    }

    pub fn seek(&mut self, beat: f64) {
        self.release_all();
        let beat = beat.clamp(0., self.project().length);
        if let Some(engine) = &mut self.engine {
            engine.seek(beat);
        }
        self.status.beat = beat;
    }

    pub fn audition(&mut self, pitch: u8) {
        if let Some(track) = self.selection.track {
            self.act(Command::Preview {
                track,
                pitch,
                velocity: None,
                seconds: None,
            });
        }
    }

    pub fn key_down(&mut self, pitch: u8, velocity: f32) {
        if let Some(track) = self.selection.track {
            self.act(Command::NoteOn {
                track,
                pitch,
                velocity: Some(velocity),
            });
        }
    }

    pub fn key_up(&mut self, pitch: u8) {
        let tracks: Vec<_> = self
            .held
            .iter()
            .filter(|((_, p), v)| *p == pitch && v.release.is_none())
            .map(|((t, _), _)| *t)
            .collect();
        for track in tracks {
            self.release(track, pitch);
        }
    }

    fn press(
        &mut self,
        track: u64,
        pitch: u8,
        velocity: f32,
        duration: Option<Duration>,
    ) -> Result<()> {
        ensure!(
            pitch <= 127 && velocity > 0. && velocity <= 1.,
            "Use pitch 0–127 and velocity above 0 up to 1"
        );
        self.project().track(track).context("No such track")?;
        ensure!(self.held.len() < 128, "Too many held keys");
        if self.held.contains_key(&(track, pitch)) {
            self.release(track, pitch);
        }
        let now = Instant::now();
        let start_beat = self
            .engine
            .as_ref()
            .map(|e| e.status().beat)
            .unwrap_or(self.status.beat);
        self.held.insert(
            (track, pitch),
            Held {
                start_beat,
                down: now,
                velocity,
                release: duration.map(|d| now + d),
            },
        );
        if let Some(engine) = &mut self.engine {
            engine.note_on(track, pitch, velocity);
        }
        Ok(())
    }

    pub fn release(&mut self, track: u64, pitch: u8) {
        self.release_at(track, pitch, Instant::now());
    }

    pub(crate) fn release_at(&mut self, track: u64, pitch: u8, released_at: Instant) {
        let Some(key) = self.held.remove(&(track, pitch)) else {
            return;
        };
        if let Some(engine) = &mut self.engine {
            engine.note_off(track, pitch);
        }
        if let Some(take) = &mut self.recording
            && take.track == track
            && key.release.is_none()
            && let Some((_, clip)) = self.session.project().clip(take.clip)
        {
            let grid = self.ui.grid.min(clip.length);
            let at = (key.start_beat - clip.start).rem_euclid(clip.length);
            let start = ((at / grid).round() * grid).rem_euclid(clip.length);
            let played = released_at
                .saturating_duration_since(key.down)
                .as_secs_f64()
                * self.session.project().bpm
                / 60.;
            let length = ((played / grid).round().max(1.) * grid * 0.95).min(clip.length - start);
            if length >= MIN_BEAT && take.notes.len() < MAX_NOTES {
                take.notes.push(NoteInput {
                    id: 0,
                    start,
                    length,
                    pitch,
                    velocity: key.velocity,
                });
            }
        }
    }

    pub fn release_all(&mut self) {
        self.midi_input.reset();
        for (track, pitch) in self.held.keys().copied().collect::<Vec<_>>() {
            self.release(track, pitch);
        }
    }

    fn start_recording(&mut self, author: Author) -> Result<()> {
        ensure!(
            self.session.variation().is_none(),
            "Keep or discard the take first"
        );
        ensure!(self.recording.is_none(), "Already recording");
        let track = self.selection.track.context("Select a track")?;
        let clip = self
            .clip()
            .context("Select or draw a clip to record into")?;
        ensure!(
            clip.audio.is_none(),
            "Choose a MIDI clip to record keys, or use Audio input to record a new take"
        );
        let (clip, beat) = (clip.id, clip.start);
        self.seek(beat);
        self.recording = Some(Recording {
            author,
            track,
            clip,
            notes: vec![],
        });
        self.play();
        self.message("Recording keys · A S D F G H J K");
        Ok(())
    }

    pub fn finish_recording(&mut self) -> Result<()> {
        if self.recording.is_none() {
            return Ok(());
        }
        self.release_all();
        let take = self.recording.as_ref().unwrap();
        if take.notes.is_empty() {
            self.recording = None;
            self.message("No notes recorded");
            return Ok(());
        }
        let change = self.session.stage(
            &[Edit::AddNotes {
                clip: take.clip,
                notes: take.notes.clone(),
            }],
            presets(),
        )?;
        let label = format!("Record {} notes", take.notes.len());
        self.session.commit(&label, take.author, change.project)?;
        let clip = take.clip;
        self.recording = None;
        self.select(
            None,
            Some(clip),
            Some(change.created.notes),
            Some(Panel::Notes),
        )?;
        self.changed();
        self.message(label);
        Ok(())
    }
}
