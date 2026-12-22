use crate::{
    dsp::*,
    fx::{Guard, Rack, Returns},
    voice::{Color, Trigger, Voice},
};
use cadence_core::{Instrument, MAX_TRACKS, Param, Project, Track};
use std::sync::Arc;

const POLYPHONY: usize = 96;
const CONTROL_PERIOD: u64 = 32;

#[derive(Clone, Copy)]
struct Event {
    start: f64,
    hit: Trigger,
    last_off: f64,
}

struct Score {
    events: Vec<Event>,
    by_id: Vec<(u64, usize)>,
}

impl Score {
    fn new(project: &Project) -> Self {
        let mut events = Vec::with_capacity(project.note_count());
        for (i, track) in project.tracks.iter().take(MAX_TRACKS).enumerate() {
            for clip in track.clips.iter().filter(|clip| !clip.muted) {
                for note in &clip.notes {
                    if note.velocity <= 0. {
                        continue;
                    }
                    let mut start = clip.start + note.start;
                    let grid = (4. * start).round();
                    if grid as i64 & 1 == 1 && (grid - 4. * start).abs() < 0.25 {
                        start += f64::from(project.swing) * 0.15;
                    }
                    let off = (start + note.length).min(clip.start + clip.length);
                    if off <= start {
                        continue;
                    }
                    let seed = note.id.wrapping_mul(0x9e3779b97f4a7c15) >> 32;
                    let hit = Trigger {
                        track: i, note: Some(note.id), pitch: note.pitch, velocity: note.velocity,
                        off, seed: seed as u32, elapsed: 0.,
                    };
                    events.push(Event { start, hit, last_off: 0. });
                }
            }
        }
        events.sort_unstable_by(|a, b| a.start.total_cmp(&b.start).then(a.hit.note.cmp(&b.hit.note)));
        let mut last_off: f64 = 0.;
        let mut by_id = Vec::with_capacity(events.len());
        for (i, event) in events.iter_mut().enumerate() {
            last_off = last_off.max(event.hit.off);
            event.last_off = last_off;
            by_id.push((event.hit.note.unwrap_or_default(), i));
        }
        by_id.sort_unstable();
        Self { events, by_id }
    }

    fn find(&self, note_id: u64) -> Option<Event> {
        let i = self.by_id.binary_search_by_key(&note_id, |pair| pair.0).ok()?;
        Some(self.events[self.by_id[i].1])
    }

    fn cursor(&self, beat: f64) -> usize {
        self.events.partition_point(|e| e.start < beat)
    }
}

#[derive(Clone, Copy)]
struct Controls {
    level: Frame,
    delay: f32,
    reverb: f32,
    color: Color,
}

impl Controls {
    fn from_track(track: &Track, beat: f64, audible: bool) -> Self {
        let value = |param| track.value_at(param, beat);
        let pan = value(Param::Pan).clamp(-1., 1.);
        let gain = if audible { value(Param::Gain) } else { 0. };
        Self {
            level: [gain * (1. - pan).sqrt(), gain * (1. + pan).sqrt()],
            delay: value(Param::Delay),
            reverb: value(Param::Reverb),
            color: Color {
                tone: value(Param::Tone),
                resonance: value(Param::Resonance),
                morph: value(Param::Morph),
                motion: value(Param::Motion),
                width: value(Param::Width),
            },
        }
    }
}

struct Strip {
    rack: Rack,
    params: Controls,
    target: Controls,
    audible: bool,
    meter: Frame,
}

impl Strip {
    fn new(track: &Track, sr: f32, bpm: f32, solo: bool) -> Self {
        let audible = !track.muted && (!solo || track.solo);
        let params = Controls::from_track(track, 0., audible);
        Self {
            rack: Rack::new(&track.inserts, sr, bpm), params, target: params, audible, meter: SILENCE,
        }
    }

    fn process(&mut self, input: Frame, smooth: f32, decay: f32) -> Frame {
        let p = &mut self.params;
        p.level = blend(p.level, self.target.level, smooth);
        p.delay = mix(p.delay, self.target.delay, smooth);
        p.reverb = mix(p.reverb, self.target.reverb, smooth);
        let mut out = self.rack.process(input);
        for i in 0..2 {
            out[i] = clean(out[i] * p.level[i]);
            self.meter[i] = clean(out[i].abs().max(self.meter[i] * decay));
        }
        out
    }
}

pub struct Plan {
    project: Arc<Project>,
    score: Score,
    strips: Vec<Strip>,
    master: Rack,
}

impl Plan {
    pub fn new(project: Arc<Project>, sr: f32) -> Self {
        let bpm = project.bpm as f32;
        let solo = project.tracks.iter().any(|track| track.solo);
        let strips = project.tracks.iter().take(MAX_TRACKS).map(|t| Strip::new(t, sr, bpm, solo)).collect();
        Self {
            score: Score::new(&project),
            master: Rack::new(&project.inserts, sr, bpm),
            strips, project,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Meters {
    pub playing: bool,
    pub beat: f64,
    pub master: Frame,
    pub len: usize,
    pub tracks: [Frame; MAX_TRACKS],
}

#[derive(Default)]
struct Click {
    next: f64,
    step: f32,
    age: f32,
    active: bool,
}

impl Click {
    fn tick(&mut self, beat: f64, sr: f32) -> f32 {
        if beat >= self.next {
            let strong = (self.next as i64) % 4 == 0;
            self.next = beat.floor() + 1.;
            self.step = if strong { 1720. } else { 1150. };
            self.age = 0.;
            self.active = true;
        }
        if !self.active {
            return 0.;
        }
        let t = self.age;
        self.age += sr.recip();
        self.active = self.age < 0.056;
        0.145 * sine(t * self.step) * (-98.0 * t).exp() * (1400. * t).min(1.)
    }
}

pub struct Renderer {
    plan: Plan,
    sr: f32,
    offline: bool,
    voices: Vec<Voice>,
    returns: Returns,
    guard: Guard,
    click: Click,
    pub playing: bool,
    pub beat: f64,
    step: f64,
    next: usize,
    tick: u64,
    fade: f32,
    edge: Frame,
    last: Frame,
    gain: f32,
    meter: Frame,
    meter_decay: f32,
    smooth: f32,
    quiet: u64,
    live_seed: u32,
}

impl Renderer {
    pub fn new(plan: Plan, sr: f32, offline: bool) -> Self {
        let bpm = plan.project.bpm;
        let gain = plan.project.master;
        Self {
            sr, plan, offline, voices: Vec::with_capacity(POLYPHONY),
            returns: Returns::new(sr, bpm as f32), guard: Guard::new(sr), click: Click::default(),
            playing: false, beat: 0., step: bpm / (60. * sr as f64),
            next: 0, tick: 0, fade: 1., edge: SILENCE, last: SILENCE,
            gain, meter: SILENCE, meter_decay: 1. - coefficient(0.31, sr),
            smooth: coefficient(0.003, sr), quiet: u64::MAX, live_seed: 0x51cab0ba,
        }
    }

    pub fn meters(&self) -> Meters {
        let mut tracks = [SILENCE; MAX_TRACKS];
        for (meter, strip) in tracks.iter_mut().zip(&self.plan.strips) {
            *meter = strip.meter;
        }
        Meters { playing: self.playing, beat: self.beat, master: self.meter, len: self.plan.strips.len(), tracks }
    }

    fn declick(&mut self) {
        self.edge = self.last;
        self.fade = 0.;
    }

    fn controls(&mut self, snap: bool) {
        for (strip, track) in self.plan.strips.iter_mut().zip(&self.plan.project.tracks) {
            let c = Controls::from_track(track, self.beat, strip.audible);
            strip.target = c;
            if snap {
                strip.params = c;
            } else {
                strip.params.color = c.color;
            }
        }
    }

    pub fn replace(&mut self, incoming: &mut Plan) {
        let old = &mut self.plan;
        let mut moved = [None; MAX_TRACKS];
        let mut edge = old.strips.len() != incoming.strips.len() || old.project.inserts.len() != incoming.project.inserts.len();
        for (i, track) in old.project.tracks.iter().take(MAX_TRACKS).enumerate() {
            let Some(j) = incoming.project.tracks.iter().take(MAX_TRACKS).position(|t| t.id == track.id) else {
                edge = true;
                continue;
            };
            let new_track = &incoming.project.tracks[j];
            let a = &mut old.strips[i];
            let b = &mut incoming.strips[j];
            b.rack.inherit(&mut a.rack);
            b.params = a.params;
            b.meter = a.meter;
            if track.patch.instrument == new_track.patch.instrument
                && track.patch.layer == new_track.patch.layer
                && track.patch.layer_semitones == new_track.patch.layer_semitones
            {
                moved[i] = Some(j);
            } else {
                edge = true;
            }
            edge |= track.inserts.len() != new_track.inserts.len();
        }
        incoming.master.inherit(&mut old.master);
        std::mem::swap(old, incoming);
        self.voices.retain_mut(|voice| {
            let Some(track) = moved[voice.hit.track] else { return false };
            voice.hit.track = track;
            if let Some(note) = voice.hit.note.filter(|_| !voice.released()) {
                if let Some(e) = self.plan.score.find(note)
                    && e.hit.track == track && e.hit.pitch == voice.hit.pitch
                    && e.start < self.beat && self.beat < e.hit.off
                {
                    voice.hit.off = e.hit.off;
                } else {
                    voice.release();
                }
            }
            true
        });
        if edge {
            self.declick();
        }
        self.step = self.plan.project.bpm / (60. * self.sr as f64);
        self.returns.tempo(self.plan.project.bpm as f32);
        self.beat = self.beat.min(self.plan.project.length);
        self.controls(false);
        self.reposition(self.beat - 0.5 * self.step, self.playing);
    }

    pub fn panic(&mut self) {
        self.declick();
        self.voices.clear();
        self.returns.reset();
        self.plan.master.reset();
        for strip in &mut self.plan.strips {
            strip.rack.reset();
        }
        self.guard = Guard::new(self.sr);
        self.click.active = false;
    }

    pub fn seek(&mut self, beat: f64) {
        self.panic();
        self.beat = if beat.is_finite() { beat.clamp(0., self.plan.project.length) } else { 0. };
        self.controls(true);
        self.reposition(self.beat, self.playing);
    }

    pub fn play(&mut self) {
        if self.playing {
            return;
        }
        if self.beat >= self.plan.project.length {
            self.seek(0.);
        }
        self.playing = true;
        self.quiet = 0;
        self.reposition(self.beat, true);
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.panic();
    }

    fn reposition(&mut self, from: f64, chase: bool) {
        self.next = self.plan.score.cursor(from);
        self.click.next = from.ceil();
        if !chase {
            return;
        }
        for i in (0..self.next).rev() {
            let e = self.plan.score.events[i];
            if e.last_off <= from || self.voices.len() == POLYPHONY {
                break;
            }
            if e.hit.off <= from || self.plan.project.tracks[e.hit.track].patch.instrument == Instrument::Kit {
                continue;
            }
            if self.voices.iter().any(|v| v.hit.note == e.hit.note && !v.released()) {
                continue;
            }
            let mut hit = e.hit;
            hit.elapsed = (from - e.start) * 60. / self.plan.project.bpm;
            self.strike(hit);
        }
    }

    fn strike(&mut self, hit: Trigger) {
        let patch = &self.plan.project.tracks[hit.track].patch;
        if patch.instrument == Instrument::Kit && matches!(hit.pitch, 42 | 44 | 46) {
            for voice in &mut self.voices {
                if voice.hit.track == hit.track && matches!(voice.hit.pitch, 42 | 44 | 46) {
                    voice.choke();
                }
            }
        }
        let voice = Voice::new(hit, patch, self.plan.strips[hit.track].params.color, self.sr);
        if self.voices.len() < POLYPHONY {
            self.voices.push(voice);
        } else {
            let priority = |v: &Voice| v.level + if v.released() || v.is_kit() { 0. } else { 0.5 };
            let mut i = 0;
            for j in 1..self.voices.len() {
                if priority(&self.voices[j]) < priority(&self.voices[i]) {
                    i = j;
                }
            }
            self.voices[i] = voice;
            self.declick();
        }
        self.quiet = 0;
    }

    pub fn note_on(&mut self, id: u64, pitch: u8, velocity: f32) {
        self.note_off(id, pitch);
        if !velocity.is_finite() || velocity <= 0. {
            return;
        }
        let Some(track) = self.plan.project.tracks.iter().take(MAX_TRACKS).position(|t| t.id == id) else { return };
        self.live_seed = self.live_seed.wrapping_add(0x9e3779b9);
        self.strike(Trigger {
            track, note: None, pitch: pitch.min(127), velocity: velocity.min(1.),
            off: f64::INFINITY, seed: self.live_seed, elapsed: 0.,
        });
    }

    pub fn note_off(&mut self, id: u64, pitch: u8) {
        for voice in &mut self.voices {
            if voice.hit.note.is_none() && voice.hit.pitch == pitch && self.plan.project.tracks[voice.hit.track].id == id {
                voice.release();
            }
        }
    }

    fn schedule(&mut self) {
        let project = &self.plan.project;
        let looping = project.looping && !self.offline;
        let end = if looping { project.loop_end } else { project.length };
        if self.beat + 0.5 * self.step >= end {
            for voice in &mut self.voices {
                if voice.hit.note.is_some() {
                    voice.release();
                }
            }
            if !looping {
                self.playing = false;
                self.beat = end;
                return;
            }
            let start = project.loop_start;
            self.beat = start + (self.beat - end).min(self.step);
            self.reposition(start, true);
        }
        let until = self.beat + self.step * 0.5;
        let mut fired = 0;
        while let Some(event) = self.plan.score.events.get(self.next) {
            if event.start > until || event.start >= end {
                break;
            }
            if fired >= POLYPHONY {
                self.next = self.plan.score.events.partition_point(|e| e.start <= until);
                break;
            }
            self.strike(event.hit);
            fired += 1;
            self.next += 1;
        }
    }

    pub fn frame(&mut self) -> Frame {
        if !self.playing && self.voices.is_empty() && self.quiet > self.sr as u64 * 3 {
            return SILENCE;
        }
        if self.playing {
            self.schedule();
        }
        if self.tick % CONTROL_PERIOD == 0 {
            self.controls(false);
        }
        let mut buses = [SILENCE; MAX_TRACKS];
        let project = &self.plan.project;
        let now = self.beat + self.step * 0.5;
        self.voices.retain_mut(|voice| {
            if now >= voice.hit.off {
                voice.release();
            }
            let i = voice.hit.track;
            let v = voice.tick(&project.tracks[i].patch, self.plan.strips[i].params.color, self.sr);
            add(&mut buses[i], v, 1.);
            !voice.done()
        });
        let (mut main, mut delay, mut reverb) = (SILENCE, SILENCE, SILENCE);
        for (strip, dry) in self.plan.strips.iter_mut().zip(buses) {
            let out = strip.process(dry, self.smooth, self.meter_decay);
            add(&mut main, out, 1.);
            add(&mut delay, out, strip.params.delay);
            add(&mut reverb, out, strip.params.reverb);
        }
        self.returns.mix(&mut main, delay, reverb);
        main = self.plan.master.process(main);
        if !self.offline && project.metronome && self.playing {
            let click = self.click.tick(now, self.sr);
            add(&mut main, [click; 2], 1.);
        }
        self.gain = mix(self.gain, project.master, self.smooth);
        let mut out = self.guard.process(main.map(|x| x * self.gain));
        if self.fade < 1. {
            self.fade = (self.fade + 1. / (0.003 * self.sr)).min(1.);
            out = blend(self.edge, out, self.fade);
        }
        self.last = out;
        for (peak, x) in self.meter.iter_mut().zip(out) {
            *peak = clean(x.abs().max(*peak * self.meter_decay));
        }
        if self.playing {
            self.beat += self.step;
        }
        self.tick = self.tick.wrapping_add(1);
        self.quiet = if peak(out) > 1e-6 { 0 } else { self.quiet.saturating_add(1) };
        out
    }
}
