use crate::studio::{Held, Recording, Studio, presets};
use anyhow::{Context, Result, bail, ensure};
use cadence_core::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

impl Studio {
    pub(crate) fn conductor_info(&self, command: Command) -> Result<Value> {
        let Command::Conductor {
            beat,
            seconds,
            sample,
            bar,
            sample_rate,
            offset,
            limit,
        } = command
        else {
            unreachable!()
        };
        let p = self.session.project();
        let rate = sample_rate.unwrap_or(if self.status.sample_rate == 0 {
            48000
        } else {
            self.status.sample_rate
        });
        ensure!(
            (8000..=192000).contains(&rate),
            "Use a sample rate of 8000–192000 Hz"
        );
        let at = match (beat, seconds, sample, bar) {
            (None, None, None, None) => self.song_beat(),
            (Some(at), None, None, None) => at,
            (None, Some(t), None, None) => p.beat_at(t),
            (None, None, Some(frame), None) => p.beat_at_sample(frame, rate),
            (None, None, None, Some(n)) => {
                p.bar_start(n.checked_sub(1).context("Bar numbers start at 1")?)
            }
            _ => bail!("Specify only one of beat, seconds, sample or bar"),
        };
        ensure!(
            (0. ..=MAX_BEATS).contains(&at),
            "Position must be within project bounds"
        );
        let offset = offset.unwrap_or(0);
        let limit = limit.unwrap_or(64);
        ensure!((1..=256).contains(&limit), "Use a limit of 1–256");
        let tempos = p.conductor.tempos();
        let meters = p.conductor.meters();
        let end = offset.saturating_add(limit);
        let measure = p.measure(at);
        Ok(json!({
            "beat":at,"bpm":p.bpm_at(at),"seconds":p.seconds_at(at),"sample":p.sample_at(at,rate),
            "sample_rate":rate,"bar":measure.index+1,"measure":measure,"position":p.stamp(at),
            "opening_bpm":p.bpm,"duration":p.seconds_at(p.length),"bars":p.bars_until(p.length),
            "tempos":&tempos[offset.min(tempos.len())..end.min(tempos.len())],
            "meters":&meters[offset.min(meters.len())..end.min(meters.len())],
            "next_offset":(end < tempos.len().max(meters.len())).then_some(end)
        }))
    }

    pub fn transport_state(&self) -> Value {
        let status = &self.status;
        let p = self.timeline();
        let beat = self.song_beat();
        let (late, errors) = self.engine.as_ref().map_or((0, 0), |e| e.media_status());
        let note_take = self.recording.as_ref().map(|t| {
            let mut info = json!({
                "clip":t.clip,"track":t.track,"notes":t.notes.len(),"grid":t.grid,
                "start":t.backing.loop_start,"beats":t.backing.loop_end-t.backing.loop_start,
            });
            if !t.performance.is_empty() {
                info["performance_points"] = t.performance.len().into();
            }
            info
        });
        json!({
            "playing":status.playing,"beat":self.song_beat(),"sample_rate":status.sample_rate,
            "launcher":self.launcher.summary(),
            "seconds":p.seconds_at(beat),"bpm":p.bpm_at(beat),"measure":p.measure(beat),
            "position":p.stamp(beat),"sample":p.sample_at(beat,status.sample_rate),
            "device":status.device,"silent":self.silent,"master_peak":status.master,
            "audio_io":self.audio_state(),
            "track_peaks":status.tracks,"xruns":self.engine.as_ref().map(|e|e.xruns()),
            "media_late_frames":late,"media_read_errors":errors,
            "recording":self.recording.is_some(),"held":self.held.len(),
            "midi":self.midi_status(),
            "note_take":note_take,
            "comparison":self.cue.as_ref().map(|c|c.state()),
            "audio_take":self.input.take.as_ref().map(|take|json!({
                "phase":take.phase,"beat":take.beat,"audition":take.audition,
                "interrupted":take.levels.is_some_and(|s|s.failed),
                "dropped_frames":take.levels.map_or(0,|s|s.dropped_frames),
                "seconds":take.audio.as_ref().map_or_else(||take.levels.map_or(0.,|s|s.seconds),|s|s.seconds())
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
                    (0. ..=self.timeline().length).contains(&beat),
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
                self.midi_input.output.panic();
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
        if self.status.beat >= self.timeline().length {
            self.seek(0.);
        }
        if let Some(engine) = &mut self.engine {
            engine.play();
        }
        self.status.playing = true;
        self.sync_output();
    }

    pub fn stop(&mut self, reset: bool) {
        self.release_all();
        self.midi_input.output.stop();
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
        self.midi_input.output.stop();
        let beat = beat.clamp(0., self.timeline().length);
        if let Some(engine) = &mut self.engine {
            engine.seek(beat);
        }
        self.status.beat = beat;
        self.sync_output();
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
        if let Some(track) = self
            .recording
            .as_ref()
            .map(|t| t.track)
            .or(self.selection.track)
        {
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
            .filter(|((t, p), v)| {
                *p == pitch && v.release.is_none() && !self.midi_input.owns(*t, *p, v.down)
            })
            .map(|((t, _), _)| *t)
            .collect();
        for track in tracks {
            self.release(track, pitch);
        }
    }

    pub(crate) fn press(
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
        self.midi_input
            .output
            .key(track, pitch, (velocity * 127.).round().max(1.) as u8);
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
        self.midi_input.output.key(track, pitch, 0);
        if let Some(take) = &mut self.recording
            && take.track == track
            && key.release.is_none()
            && let Some((_, clip)) = self.session.project().clip(take.clip)
        {
            let at = (key.start_beat - clip.start).rem_euclid(clip.length);
            let elapsed = released_at
                .saturating_duration_since(key.down)
                .as_secs_f64();
            let played = self.session.project().beat_span(clip.start + at, elapsed);
            let (start, length) = if let Some(grid) = take.grid {
                let start = (at / grid).round() * grid;
                (
                    if start >= clip.length { 0. } else { start },
                    (played / grid).round().max(1.) * grid * 0.95,
                )
            } else {
                (at.min(clip.length - MIN_BEAT), played.max(MIN_BEAT))
            };
            let length = length.min(clip.length - start);
            if length >= MIN_BEAT && take.notes.len() < take.capacity {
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
        self.ensure_audio_ready()?;
        ensure!(
            self.session.variation().is_none(),
            "Keep or discard the take first"
        );
        ensure!(self.recording.is_none(), "Already recording");
        ensure!(
            self.preview.is_none(),
            "Finish the current edit before recording"
        );
        let (track, clip) = self.midi_record_target()?;
        ensure!(
            clip.audio.is_none(),
            "Choose a MIDI clip to record keys, or use Audio input to record a new take"
        );
        ensure!(
            clip.length >= 1. / 16.,
            "Lengthen this clip before recording keys"
        );
        let (clip, beat, length) = (clip.id, clip.start, clip.length);
        let project = self.session.project();
        let ids = (MAX_ID + 1).saturating_sub(self.session.next_id());
        let capacity = MAX_NOTES
            .saturating_sub(project.note_count())
            .min(usize::try_from(ids).unwrap_or(usize::MAX));
        ensure!(capacity > 0, "Make room for more notes before recording");
        let mut backing = project.clone();
        let monitor = Arc::make_mut(&mut backing);
        monitor.loop_start = beat;
        monitor.loop_end = (beat + length).min(monitor.length);
        monitor.looping = true;
        let grid = self.ui.record_snap.then(|| self.ui.grid.min(length));
        self.release_all();
        self.recording = Some(Recording {
            author,
            track,
            clip,
            notes: vec![],
            performance: vec![],
            new_expression: false,
            monitored: None,
            started: Instant::now(),
            backing,
            grid,
            capacity,
            published: 0,
            last_beat: beat,
        });
        self.update_engine();
        self.seek(beat);
        self.play();
        self.message(if grid.is_some() {
            "Recording keys · Snap on · R to finish"
        } else {
            "Recording keys · Natural timing · R to finish"
        });
        Ok(())
    }

    pub fn monitor_recording(&mut self) -> bool {
        let Some(take) = &mut self.recording else {
            return false;
        };
        if take.notes.len() >= take.capacity {
            match self.finish_recording() {
                Ok(()) => self.message("Take added · Song note limit reached"),
                Err(e) => self.error(format!("{e:#}")),
            }
            return true;
        }
        let beat = self.status.beat;
        let wrapped = beat < take.last_beat;
        take.last_beat = beat;
        let pending = &take.notes[take.published..];
        if (pending.is_empty() && !(wrapped && take.new_expression)) || self.engine.is_none() {
            return false;
        }
        if !wrapped
            && pending
                .iter()
                .any(|n| take.backing.loop_start + n.start + n.length >= beat)
        {
            return false;
        }
        take.published = take.notes.len();
        take.new_expression = false;
        let added = take.edits();
        match take
            .backing
            .apply(&added, self.session.next_id(), presets())
        {
            Ok(change) => {
                take.monitored = Some(change.project.clone());
                if let Some(engine) = &mut self.engine {
                    engine.update(change.project);
                }
            }
            Err(e) => self.error(format!("Could not monitor this pass: {e:#}")),
        }
        true
    }

    pub fn finish_recording(&mut self) -> Result<()> {
        if self.recording.is_none() {
            return Ok(());
        }
        self.release_all();
        let take = self.recording.as_ref().unwrap();
        if take.notes.is_empty() && take.performance.is_empty() {
            self.recording = None;
            self.update_engine();
            self.message("No notes recorded");
            return Ok(());
        }
        let change = self.session.stage(&take.edits(), presets())?;
        let label = format!(
            "Record {} note{}",
            take.notes.len(),
            if take.notes.len() == 1 { "" } else { "s" }
        );
        let label = if take.performance.is_empty() {
            label
        } else if take.notes.is_empty() {
            "Record MIDI expression".into()
        } else {
            format!("{label} + expression")
        };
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
