mod device;
mod output;
mod performance;

use crate::studio::Studio;
use cadence_core::{Expression, Param};
use device::{Connection, Port, Updates};
use rune::Waker;
use std::{collections::HashMap, sync::mpsc::TryRecvError, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Message {
    Down(u16, u8, u8),
    Up(u16, u8),
    Pedal(u16, bool),
    Silence(u16),
    Cc(u16, u8, u8),
    Bend(u16, i16),
    Pressure(u16, u8),
}

impl Message {
    fn packet(bytes: &[u8]) -> Option<Self> {
        match *bytes {
            [s @ 0xb0..=0xbf, cc @ 0..=119, value @ 0..=127] if cc != 64 => {
                Some(Self::Cc(1 << (s & 15), cc, value))
            }
            [s @ 0xb0..=0xbf, 121, value @ 0..=127] => Some(Self::Cc(1 << (s & 15), 121, value)),
            [s @ 0xe0..=0xef, lo @ 0..=127, hi @ 0..=127] => Some(Self::Bend(
                1 << (s & 15),
                ((hi as i16) << 7 | lo as i16) - 8192,
            )),
            [s @ 0xd0..=0xdf, value @ 0..=127] => Some(Self::Pressure(1 << (s & 15), value)),
            _ => Self::parse(bytes),
        }
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes == [0xff] {
            return Some(Self::Silence(u16::MAX));
        }
        let &[status, key @ 0..=127, value @ 0..=127] = bytes else {
            return None;
        };
        let channel = 1 << (status & 15);
        match (status >> 4, key, value) {
            (8, _, _) | (9, _, 0) => Some(Self::Up(channel, key)),
            (9, _, _) => Some(Self::Down(channel, key, value)),
            (11, 64, _) => Some(Self::Pedal(channel, value >= 64)),
            (11, 120 | 123..=127, _) => Some(Self::Silence(channel)),
            _ => None,
        }
    }
}

struct Event {
    message: Message,
    at: Instant,
}

struct Voice {
    track: u64,
    pitch: u8,
    down: Instant,
    pressed: u16,
    sustained: u16,
}

#[derive(Default)]
pub(crate) struct MidiInput {
    scan: Option<Updates<Vec<Port>>>,
    ports: Vec<Port>,
    names: Vec<String>,
    scanned: bool,
    error: Option<String>,
    connection: Option<Connection>,
    pedals: u16,
    voices: Vec<Voice>,
    expression: [Expression; 16],
    changed_channels: u16,
    polled: Option<Instant>,
    controls: performance::Controls,
    pub learn: Option<(u64, Param)>,
    pub activity: String,
    pub output: output::Hardware,
}

impl MidiInput {
    pub fn ports(&self) -> &[String] {
        &self.names
    }

    pub fn connected(&self) -> Option<&str> {
        let port = &self.connection.as_ref().filter(|c| c.ready)?.port;
        Some(
            self.ports
                .iter()
                .position(|p| p == port)
                .map_or(port.label(), |i| &self.names[i]),
        )
    }

    pub fn busy(&self) -> bool {
        self.scan.is_some() || self.connection.as_ref().is_some_and(|c| !c.ready)
    }

    pub fn scanned(&self) -> bool {
        self.scanned
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn pedal_down(&self) -> bool {
        self.pedals != 0
    }

    pub fn reset(&mut self) {
        if self.expression.iter().any(|s| *s != Expression::default())
            && let Some(id) = self.output.track()
        {
            self.output.expression(id, Expression::default());
        }
        self.voices.clear();
        self.pedals = 0;
        self.learn = None;
        self.controls = Default::default();
        self.expression = Default::default();
        self.changed_channels = 0;
        if let Some(c) = &mut self.connection {
            c.reset();
        }
    }

    fn set_ports(&mut self, ports: Vec<Port>) {
        self.scanned = true;
        let mut counts = HashMap::new();
        for port in &ports {
            *counts.entry(port.label()).or_insert(0usize) += 1;
        }
        self.names = ports
            .iter()
            .enumerate()
            .map(|(i, port)| {
                if counts[port.label()] > 1 {
                    format!("{} · {}", port.label(), i + 1)
                } else {
                    port.label().into()
                }
            })
            .collect();
        self.ports = ports;
    }
}

impl Studio {
    fn midi_error(&mut self, error: String) {
        self.midi_input.error = Some(error.clone());
        self.error(error);
    }

    fn midi_waker(&self) -> Option<Waker> {
        self.services.as_ref().map(|s| s.wake.clone())
    }

    pub fn refresh_midi(&mut self) {
        if self.midi_input.busy() {
            return;
        }
        let Some(wake) = self.midi_waker() else {
            self.midi_error("Open the studio to use MIDI input.".into());
            return;
        };
        self.midi_input.error = None;
        match device::scan(wake) {
            Ok(rx) => self.midi_input.scan = Some(rx),
            Err(e) => self.midi_error(e),
        }
    }

    pub fn connect_midi(&mut self, index: usize) {
        if self.midi_input.busy() {
            return;
        }
        let Some(port) = self.midi_input.ports.get(index).cloned() else {
            self.midi_error("Refresh and choose a MIDI input.".into());
            return;
        };
        if self
            .midi_input
            .connection
            .as_ref()
            .is_some_and(|c| c.port == port)
        {
            return;
        }
        let Some(wake) = self.midi_waker() else {
            self.midi_error("Open the studio to use MIDI input.".into());
            return;
        };
        self.disconnect_midi();
        match Connection::open(port, wake) {
            Ok(c) => self.midi_input.connection = Some(c),
            Err(e) => self.midi_error(e),
        }
    }

    pub fn disconnect_midi(&mut self) {
        self.midi_input.connection = None;
        self.midi_input.error = None;
        self.midi_event(Message::Silence(u16::MAX), Instant::now());
        self.midi_input.reset();
        self.midi_input.activity.clear();
    }

    pub fn pump_midi(&mut self) -> bool {
        let mut changed = false;
        if let Some(scan) = &self.midi_input.scan {
            let result = match scan.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err("MIDI scan stopped. Refresh to retry.".into()))
                }
            };
            if let Some(result) = result {
                self.midi_input.scan = None;
                match result {
                    Ok(ports) => {
                        if self
                            .midi_input
                            .connection
                            .as_ref()
                            .is_some_and(|c| !ports.contains(&c.port))
                        {
                            self.disconnect_midi();
                            self.midi_error(device::DISCONNECTED.into());
                        }
                        self.midi_input.set_ports(ports);
                    }
                    Err(e) => {
                        self.midi_input.set_ports(vec![]);
                        self.midi_error(e);
                    }
                }
                changed = true;
            }
        }
        let Some(connection) = &mut self.midi_input.connection else {
            return changed;
        };
        let was_ready = connection.ready;
        let count = match connection.poll() {
            Ok(count) => count,
            Err(e) => {
                self.disconnect_midi();
                self.midi_error(e);
                return true;
            }
        };
        if connection.overflowed() {
            connection.reset();
            self.midi_event(Message::Silence(u16::MAX), Instant::now());
            self.midi_input.reset();
            self.error("MIDI input overloaded. Keys released; play again.");
            return true;
        }
        changed |= was_ready != connection.ready;
        self.midi_input.polled = Some(Instant::now());
        for _ in 0..count {
            if let Some(event) = self
                .midi_input
                .connection
                .as_mut()
                .and_then(Connection::pop)
            {
                self.midi_event(event.message, event.at);
                changed = true;
            }
        }
        self.apply_expression();
        changed | self.commit_controls()
    }

    fn midi_event(&mut self, message: Message, at: Instant) {
        if self.auditioning_source() || self.launcher.active() || self.input.editor.is_some() {
            return;
        }
        let target = self.midi_target();
        let Some(message) = self.performance_message(message, at) else {
            return;
        };
        match message {
            Message::Pedal(channel, true) => {
                self.midi_input.pedals |= channel;
                return;
            }
            Message::Pedal(channel, false) | Message::Silence(channel) => {
                self.midi_input.pedals &= !channel;
            }
            _ => {}
        }
        let mut pressed = 0;
        let mut sustained = 0;
        for i in (0..self.midi_input.voices.len()).rev() {
            let v = &mut self.midi_input.voices[i];
            if self
                .held
                .get(&(v.track, v.pitch))
                .is_none_or(|held| held.down != v.down || held.release.is_some())
            {
                self.midi_input.voices.swap_remove(i);
                continue;
            }
            match message {
                Message::Down(channel, pitch, _) if v.pitch == pitch => {
                    v.pressed &= !channel;
                    v.sustained &= !channel;
                    if Some(v.track) == target {
                        pressed = v.pressed;
                        sustained = v.sustained;
                        v.pressed = 0;
                        v.sustained = 0;
                    }
                }
                Message::Up(channel, pitch) if v.pitch == pitch => {
                    v.sustained |= v.pressed & channel & self.midi_input.pedals;
                    v.pressed &= !channel;
                }
                Message::Pedal(channel, false) => v.sustained &= !channel,
                Message::Silence(channel) => {
                    v.pressed &= !channel;
                    v.sustained &= !channel;
                }
                _ => continue,
            }
            if v.pressed | v.sustained == 0 {
                let v = self.midi_input.voices.swap_remove(i);
                self.release_at(v.track, v.pitch, at);
            }
        }
        if let Message::Down(channel, pitch, velocity) = message
            && let Some(track) = target
        {
            let voice = Voice {
                track,
                pitch,
                down: at,
                pressed: pressed | channel,
                sustained,
            };
            self.press_midi(voice, channel, velocity);
        }
    }

    fn press_midi(&mut self, voice: Voice, channel: u16, velocity: u8) {
        if self.input.take.is_some() {
            return;
        }
        let state = self.midi_input.expression[channel.trailing_zeros() as usize];
        if self
            .midi_input
            .expression
            .iter()
            .any(|s| *s != Expression::default())
        {
            self.midi_input.output.expression(voice.track, state);
        }
        if let Err(e) = self.press(voice.track, voice.pitch, velocity as f32 / 127., None) {
            self.error(format!("{e:#}"));
            return;
        }
        if let Some(key) = self.held.get_mut(&(voice.track, voice.pitch)) {
            if self.recording.is_some() {
                let lag = key.down.saturating_duration_since(voice.down).as_secs_f64();
                key.start_beat = self.session.project().beat_after(key.start_beat, -lag);
            }
            key.down = voice.down;
            if state != Expression::default() {
                self.midi_input.changed_channels |= channel;
            }
            self.midi_input.voices.push(voice);
        }
    }
}

#[cfg(test)]
use cadence_core::{Author, Command};
#[cfg(test)]
mod tests;

#[cfg(test)]
mod performance_tests;
