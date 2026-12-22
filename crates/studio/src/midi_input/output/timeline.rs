use crate::midi;
use cadence_core::{Expression, Project};
use midly::{MidiMessage, live::LiveEvent};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
enum Event {
    Up(u8),
    Change(Expression),
    Down(u8, u8),
}

impl Event {
    fn priority(self) -> u8 {
        match self {
            Self::Up(_) => 0,
            Self::Change(_) => 1,
            Self::Down(..) => 2,
        }
    }
}

fn score(p: &Project, id: u64) -> Vec<(f64, Event)> {
    let Some(track) = p.track(id) else {
        return vec![];
    };
    if track.muted || (!track.solo && p.tracks.iter().any(|t| t.solo)) {
        return vec![];
    }
    let mut events = vec![];
    for clip in track.clips.iter().filter(|c| !c.muted) {
        for n in clip.notes.iter().filter(|n| n.velocity > 0.) {
            let mut start = clip.start + n.start;
            let grid = (start * 4.).round();
            if grid as i64 & 1 == 1 && (grid - 4. * start).abs() < 0.25 {
                start += f64::from(p.swing) * 0.15;
            }
            let end = (start + n.length).min(clip.start + clip.length);
            if end > start {
                events.push((
                    start,
                    Event::Down(n.pitch, (n.velocity * 127.).round().max(1.) as u8),
                ));
                events.push((end, Event::Up(n.pitch)));
            }
        }
    }
    events.extend(
        midi::performance(track)
            .into_iter()
            .map(|(beat, state)| (beat, Event::Change(state))),
    );
    events.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.priority().cmp(&b.1.priority()))
    });
    events
}

#[derive(Clone)]
pub(super) struct Clock {
    pub project: Arc<Project>,
    pub beat: f64,
    pub playing: bool,
    pub at: Instant,
}

pub(super) enum Command {
    Sync(Clock),
    Key(u8, u8),
    Wheel(Expression),
    Panic,
    Stop,
    Close,
}

pub(super) struct Player {
    track: u64,
    channel: u8,
    events: Vec<(f64, Event)>,
    cursor: usize,
    clock: Clock,
    heartbeat: Instant,
    counts: [usize; 128],
    live: [bool; 128],
    state: Expression,
    pending: Vec<MidiMessage>,
}

impl Player {
    pub(super) fn new(track: u64, channel: u8, clock: Clock) -> Self {
        let mut this = Self {
            track,
            channel: channel - 1,
            events: score(&clock.project, track),
            cursor: 0,
            heartbeat: clock.at,
            clock,
            counts: [0; 128],
            live: [false; 128],
            state: Expression::default(),
            pending: vec![],
        };
        if this.clock.playing {
            this.chase();
        }
        this
    }

    fn playing(&self, key: u8) -> bool {
        self.live[key as usize] || self.counts[key as usize] > 0
    }

    fn key(&mut self, key: u8, vel: u8, live: bool) {
        let i = key as usize;
        let was = self.playing(key);
        if live {
            self.live[i] = vel > 0;
        } else if vel > 0 {
            self.counts[i] += 1;
        } else {
            self.counts[i] = self.counts[i].saturating_sub(1);
        }
        if was && (vel > 0 || !self.playing(key)) {
            self.pending.push(MidiMessage::NoteOff {
                key: key.into(),
                vel: 0.into(),
            });
        }
        if vel > 0 {
            self.pending.push(MidiMessage::NoteOn {
                key: key.into(),
                vel: vel.into(),
            });
        }
    }

    fn express(&mut self, state: Expression) {
        midi::changes(self.state, state, |message| self.pending.push(message));
        self.state = state;
    }

    fn release_keys(&mut self, live: bool) {
        for key in 0..128u8 {
            let i = key as usize;
            if live && self.live[i] {
                self.key(key, 0, true);
            }
            if self.counts[i] > 0 {
                self.counts[i] = 1;
                self.key(key, 0, false);
            }
        }
    }

    fn release(&mut self, live: bool) {
        self.release_keys(live);
        self.express(Expression::default());
    }

    fn chase(&mut self) {
        self.release_keys(false);
        let mut velocities = [0u8; 128];
        let mut state = Expression::default();
        self.cursor = self
            .events
            .partition_point(|(beat, _)| *beat <= self.clock.beat);
        for &(_, event) in &self.events[..self.cursor] {
            match event {
                Event::Down(key, vel) => {
                    self.counts[key as usize] += 1;
                    velocities[key as usize] = vel;
                }
                Event::Up(key) => {
                    self.counts[key as usize] = self.counts[key as usize].saturating_sub(1)
                }
                Event::Change(value) => state = value,
            }
        }
        self.express(state);
        for (i, vel) in velocities.into_iter().enumerate() {
            if self.counts[i] > 0 && !self.live[i] {
                self.pending.push(MidiMessage::NoteOn {
                    key: (i as u8).into(),
                    vel: vel.into(),
                });
            }
        }
    }

    fn sync(&mut self, mut clock: Clock) {
        let old = &self.clock;
        let a = &old.project;
        let b = &clock.project;
        let changed = !Arc::ptr_eq(a, b)
            && (a.swing != b.swing
                || a.track(self.track).map(|t| (&t.clips, t.muted, t.solo))
                    != b.track(self.track).map(|t| (&t.clips, t.muted, t.solo))
                || a.tracks.iter().any(|t| t.solo) != b.tracks.iter().any(|t| t.solo));
        if changed {
            self.events = score(b, self.track);
        }
        if clock.playing
            && old.playing
            && b.looping
            && old.beat < b.loop_end
            && clock.beat < b.loop_end
        {
            let wrap = b.seconds_between(clock.beat, b.loop_end)
                + b.seconds_between(b.loop_start, old.beat);
            if old.beat < clock.beat
                && old.beat >= b.loop_start
                && wrap < 0.012
                && b.seconds_between(old.beat, clock.beat) > wrap
            {
                clock.beat = old.beat;
            }
        }
        let jump = b.seconds_between(old.beat, clock.beat);
        let chase = clock.playing && (changed || !old.playing || !(-0.012..=0.055).contains(&jump));
        if old.playing && !clock.playing {
            self.release(false);
        }
        self.heartbeat = clock.at;
        self.clock = clock;
        if chase {
            self.chase();
        }
    }

    pub(super) fn accept(&mut self, command: Command) {
        match command {
            Command::Sync(clock) => self.sync(clock),
            Command::Key(key, vel) => {
                self.heartbeat = Instant::now();
                self.key(key, vel, true);
            }
            Command::Wheel(value) => self.express(value),
            Command::Stop | Command::Close => {
                self.clock.playing = false;
                self.pending
                    .retain(|m| !matches!(m, MidiMessage::NoteOn { .. }));
                self.release(true);
            }
            Command::Panic => {
                self.pending.clear();
                self.release(true);
                for cc in [64, 123, 120] {
                    self.pending.push(MidiMessage::Controller {
                        controller: cc.into(),
                        value: 0.into(),
                    });
                }
            }
        }
    }

    pub(super) fn advance(&mut self, now: Instant) -> Duration {
        let idle = Duration::from_millis(100);
        if now.saturating_duration_since(self.heartbeat) > Duration::from_millis(350) {
            if self.clock.playing || self.live.iter().any(|&on| on) {
                self.accept(Command::Stop);
            }
            return idle;
        }
        if !self.clock.playing {
            return idle;
        }
        let p = &self.clock.project;
        let looping = p.looping && self.clock.beat < p.loop_end;
        let end = if looping { p.loop_end } else { p.length };
        let elapsed = now.saturating_duration_since(self.clock.at).as_secs_f64();
        let beat = p.beat_after(self.clock.beat, elapsed);
        self.clock.at = now;
        if beat >= end {
            if !looping {
                self.clock.playing = false;
                self.release(false);
                return idle;
            }
            let tail = p
                .seconds_between(end, beat)
                .rem_euclid(p.seconds_between(p.loop_start, end));
            self.clock.beat = p.beat_after(p.loop_start, tail);
            self.chase();
        } else {
            self.clock.beat = beat;
            while let Some(&(time, event)) = self.events.get(self.cursor) {
                if time > beat {
                    break;
                }
                self.cursor += 1;
                match event {
                    Event::Down(key, vel) => self.key(key, vel, false),
                    Event::Up(key) => self.key(key, 0, false),
                    Event::Change(value) => self.express(value),
                }
            }
        }
        let next = self
            .events
            .get(self.cursor)
            .map_or(end, |&(beat, _)| beat.min(end));
        Duration::from_secs_f64(
            self.clock
                .project
                .seconds_between(self.clock.beat, next)
                .max(0.),
        )
        .min(idle)
    }

    pub(super) fn flush(
        &mut self,
        mut send: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        for message in self.pending.drain(..) {
            let mut data = [0; 3];
            let mut free = &mut data[..];
            LiveEvent::Midi {
                channel: self.channel.into(),
                message,
            }
            .write_std(&mut free)
            .map_err(|e| e.to_string())?;
            let len = 3 - free.len();
            send(&data[..len])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
