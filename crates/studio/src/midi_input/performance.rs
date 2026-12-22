use super::{Message, MidiInput};
use crate::{
    studio::{Recording, Studio},
    ui::{Modal, controls::Control},
};
use anyhow::{Context, Result};
use cadence_core::{Clip, Edit, Expression, MidiMapping, PerformancePoint};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Controls {
    positions: HashMap<MidiMapping, u8>,
    pending: HashMap<MidiMapping, u8>,
    revision: Option<u64>,
    last: Option<Instant>,
}

impl MidiInput {
    pub fn performing(&self) -> bool {
        self.controls_pending()
            || self
                .controls
                .last
                .is_some_and(|at| at.elapsed() < Duration::from_millis(480))
    }

    pub fn owns(&self, track: u64, pitch: u8, down: Instant) -> bool {
        self.voices
            .iter()
            .any(|v| (v.track, v.pitch, v.down) == (track, pitch, down))
    }

    pub fn controls_pending(&self) -> bool {
        !self.controls.pending.is_empty()
    }
}

impl Recording {
    pub fn edits(&self) -> Vec<Edit> {
        let mut edits = vec![Edit::AddNotes {
            clip: self.clip,
            notes: self.notes.clone(),
        }];
        if !self.performance.is_empty() {
            edits.push(Edit::Performance {
                clip: self.clip,
                points: self.performance.clone(),
            });
        }
        edits
    }

    fn capture(&mut self, at: Instant, polled: Instant, playhead: f64, state: Expression) {
        if at < self.started {
            return;
        }
        let project = &self.backing;
        let start = project.loop_start;
        let duration = project.seconds_between(start, project.loop_end);
        let lag = polled.saturating_duration_since(at).as_secs_f64();
        let seconds = project.seconds_between(start, playhead) - lag;
        let seconds = if seconds < 0. && at.duration_since(self.started).as_secs_f64() < duration {
            0.
        } else {
            seconds.rem_euclid(duration)
        };
        let beat = project
            .beat_span(start, seconds)
            .clamp(0., project.loop_end - start - cadence_core::MIN_BEAT);
        let index = self.performance.partition_point(|p| p.beat < beat);
        let point = PerformancePoint { beat, state };
        if let Some(next) = self.performance.get_mut(index)
            && next.beat == beat
        {
            next.state = state;
        } else if index == 0 || self.performance[index - 1].state != state {
            self.performance.insert(index, point);
        }
        self.new_expression = true;
    }
}

impl Studio {
    pub fn midi_notes(&self) -> impl Iterator<Item = (u64, u8, f32, bool)> + '_ {
        self.midi_input.voices.iter().filter_map(|v| {
            let current = self.held.get(&(v.track, v.pitch))?;
            (current.down == v.down).then_some((v.track, v.pitch, current.velocity, v.pressed == 0))
        })
    }

    pub fn midi_target(&self) -> Option<u64> {
        self.recording
            .as_ref()
            .map(|take| take.track)
            .or(self.session.project().midi.track)
            .or(self.selection.track)
    }

    pub fn midi_record_target(&self) -> Result<(u64, &Clip)> {
        let p = self.session.project();
        if let Some(take) = &self.recording {
            return Ok((
                take.track,
                p.clip(take.clip).context("Missing take clip")?.1,
            ));
        }
        if let Some(id) = p.midi.track {
            let track = p.track(id).context("Missing MIDI track")?;
            let clip = p.midi.clip.or_else(|| {
                (self.selection.track == Some(id))
                    .then_some(self.selection.clip)
                    .flatten()
            });
            let clip = track
                .clips
                .iter()
                .find(|c| Some(c.id) == clip)
                .context("Select a MIDI clip on the pinned track or update MIDI routing")?;
            Ok((id, clip))
        } else {
            Ok((
                self.selection.track.context("Select a track")?,
                self.clip()
                    .context("Select or draw a clip to record into")?,
            ))
        }
    }

    pub fn midi_status(&self) -> Value {
        let m = &self.midi_input;
        let setup = &self.session.project().midi;
        json!({
            "input":m.connected(), "busy":m.busy(), "error":m.error(), "setup":setup,
            "output":m.output.status(),
            "monitor_track":self.midi_target(),
            "record_clip":self.midi_record_target().ok().filter(|(_,c)|c.audio.is_none()).map(|(_,c)|c.id),
            "learn":m.learn, "activity":m.activity,
            "keys":self.midi_notes().map(|(track,pitch,velocity,sustained)|json!({
                "track":track,"pitch":pitch,"velocity":velocity,"sustained":sustained
            })).collect::<Vec<_>>(),
            "expression":m.expression.iter().enumerate().filter(|(_,state)|**state!=Expression::default())
                .map(|(i,state)|json!({"channel":i+1,"state":state})).collect::<Vec<_>>(),
            "sustain_channels":(1..=16).filter(|ch|m.pedals & (1 << (ch-1)) != 0).collect::<Vec<_>>(),
        })
    }

    pub(super) fn performance_message(&mut self, message: Message, at: Instant) -> Option<Message> {
        let mask = match message {
            Message::Down(m, ..)
            | Message::Up(m, _)
            | Message::Cc(m, ..)
            | Message::Pedal(m, _)
            | Message::Silence(m)
            | Message::Bend(m, _)
            | Message::Pressure(m, _) => m,
        };
        let ch = mask.trailing_zeros() as u8 + 1;
        if let Message::Cc(_, cc @ 0..=119, raw) = message
            && self.move_controller(ch, cc, raw)
        {
            return None;
        }
        let accepted = self
            .session
            .project()
            .midi
            .channel
            .is_none_or(|want| mask & (1 << (want - 1)) != 0);
        if !accepted
            && !matches!(
                message,
                Message::Up(..)
                    | Message::Pedal(_, false)
                    | Message::Silence(_)
                    | Message::Cc(_, 121, _)
            )
        {
            self.midi_input.activity = format!("Ch {ch} · Filtered");
            return None;
        }
        let state = &mut self.midi_input.expression[(ch - 1) as usize];
        let response = match message {
            Message::Cc(_, cc, value) => {
                self.midi_input.activity = format!("Ch {ch} · CC {cc} · {value}");
                if !state.controller(cc, value) {
                    return None;
                }
                (cc == 121).then_some(Message::Pedal(mask, false))
            }
            Message::Bend(_, value) => {
                self.midi_input.activity =
                    format!("Ch {ch} · Pitch {:+.2} st", value as f32 / 4096.);
                state.bend = value;
                None
            }
            Message::Pressure(_, value) => {
                self.midi_input.activity = format!("Ch {ch} · Pressure {value}");
                state.pressure = value;
                None
            }
            Message::Silence(_) => {
                let mut reset = false;
                for (i, state) in self.midi_input.expression.iter_mut().enumerate() {
                    if mask & (1 << i) != 0 && *state != Expression::default() {
                        reset = true;
                        *state = Default::default();
                    }
                }
                if accepted
                    && reset
                    && let Some(id) = self.midi_target()
                {
                    self.midi_input.output.expression(id, Expression::default());
                }
                return Some(message);
            }
            Message::Down(_, key, velocity) => {
                self.midi_input.activity = format!("Ch {ch} · Note {key} · Velocity {velocity}");
                return Some(message);
            }
            Message::Pedal(_, down) => {
                self.midi_input.activity =
                    format!("Ch {ch} · Sustain {}", if down { "on" } else { "off" });
                return Some(message);
            }
            Message::Up(..) => return Some(message),
        };
        self.midi_input.changed_channels |= mask;
        if !accepted {
            return response;
        }
        if let Some(id) = self.midi_target() {
            self.midi_input
                .output
                .expression(id, self.midi_input.expression[(ch - 1) as usize]);
        }
        if let Some(take) = &mut self.recording {
            take.capture(
                at,
                self.midi_input.polled.unwrap_or(at),
                self.status.beat,
                self.midi_input.expression[(ch - 1) as usize],
            );
        }
        response
    }

    pub(super) fn apply_expression(&mut self) {
        let channels = std::mem::take(&mut self.midi_input.changed_channels);
        if channels == 0 {
            return;
        }
        let mut targets = HashMap::new();
        for v in &self.midi_input.voices {
            let mask = (v.pressed | v.sustained) & channels;
            if mask != 0
                && self
                    .held
                    .get(&(v.track, v.pitch))
                    .is_some_and(|h| h.down == v.down)
            {
                let channel = mask.trailing_zeros() as usize;
                *targets.entry((v.track, channel)).or_insert(0u128) |= 1 << v.pitch;
            }
        }
        if let Some(engine) = &mut self.engine {
            for ((track, ch), pitches) in targets {
                engine.express(track, pitches, self.midi_input.expression[ch]);
            }
        }
    }

    fn can_control(&self) -> bool {
        !self.launcher.active()
            && self.input.take.is_none()
            && !self.hand_editing()
            && self.recording.is_none()
            && self.session.variation().is_none()
            && (self.ui.modal == Some(Modal::Midi) || !self.ui.editing_dialog())
    }

    fn move_controller(&mut self, channel: u8, cc: u8, raw: u8) -> bool {
        if let Some((track, param)) = self.midi_input.learn.take()
            && self.ui.modal == Some(Modal::Midi)
            && self.can_control()
        {
            self.edit(
                format!("Learn CC {cc} · {}", param.name()),
                vec![Edit::MidiLearn {
                    channel,
                    cc,
                    track: Some(track),
                    param: Some(param),
                }],
            );
            let controls = &mut self.midi_input.controls;
            *controls = Default::default();
            controls.revision = Some(self.session.revision());
            controls.positions.insert(
                MidiMapping {
                    channel,
                    cc,
                    track,
                    param,
                },
                raw,
            );
            self.midi_input.activity = format!("Ch {channel} · CC {cc} → {}", param.name());
            return true;
        }
        let project = self.session.project();
        let Some(&mapping) = project
            .midi
            .mappings
            .iter()
            .find(|m| (m.channel, m.cc) == (channel, cc))
        else {
            return false;
        };
        let control = Control::Track(mapping.track, mapping.param);
        if !self.can_control() || control.automated(project) {
            let cause = if control.automated(project) {
                "Automation"
            } else {
                "Editing or recording"
            };
            self.midi_input.activity = format!("CC {cc} · {cause} has priority");
            return true;
        }
        let controls = &mut self.midi_input.controls;
        if controls
            .revision
            .is_some_and(|rev| rev != self.session.revision())
        {
            *controls = Default::default();
        }
        controls.revision = Some(self.session.revision());
        let old = controls.positions.insert(mapping, raw);
        let target = (control.position(control.read(project)) * 127.).round() as u8;
        if controls.pending.contains_key(&mapping)
            || raw.abs_diff(target) <= 1
            || old.is_some_and(|old| (old.min(raw)..=old.max(raw)).contains(&target))
        {
            controls.pending.insert(mapping, raw);
            self.midi_input.activity = format!(
                "CC {cc} · {} {}",
                control.name(),
                control.format(control.value(raw as f32 / 127.))
            );
        } else {
            self.midi_input.activity = format!(
                "CC {cc} · Pick up {} at {target} (now {raw})",
                control.name()
            );
        }
        true
    }

    pub(super) fn commit_controls(&mut self) -> bool {
        if !self.midi_input.controls_pending() {
            return false;
        }
        if !self.can_control() || self.midi_input.controls.revision != Some(self.session.revision())
        {
            self.midi_input.controls = Default::default();
            return false;
        }
        let now = Instant::now();
        let controls = &mut self.midi_input.controls;
        let since = controls.last.map(|at| now.duration_since(at));
        if since.is_some_and(|dt| dt < Duration::from_millis(16)) {
            return false;
        }
        let edits: Vec<_> = controls
            .pending
            .drain()
            .filter_map(|(m, value)| {
                let control = Control::Track(m.track, m.param);
                control.edit(self.session.project(), control.value(value as f32 / 127.))
            })
            .collect();
        let previous = since
            .filter(|dt| *dt < Duration::from_millis(480))
            .and(controls.revision);
        match self.session.move_controller(&edits, previous) {
            Ok(true) => {
                controls.revision = Some(self.session.revision());
                controls.last = Some(now);
                self.changed();
            }
            Ok(false) => return false,
            Err(e) => self.error(format!("MIDI control: {e:#}")),
        }
        true
    }
}
