use crate::{
    dsp::*,
    fx::{Guard, Rack, Returns},
    stream::{Cache, Primed, Reader},
    voice::{Color, Trigger, Voice, VoiceTime},
};
use cadence_core::{Instrument, Param, Project, Track};
use cadence_grid::{Effect as GridEffect, Program};
use std::sync::Arc;

#[cfg(test)]
mod grid_tests;
pub(crate) mod launcher;
mod mix;
pub(crate) mod plugins;
pub(crate) mod print;
mod regions;
mod time;
use mix::Mix;
pub(crate) use mix::Peaks;
use regions::Regions;
use time::Time;

const BASE_VOICES: usize = 96;
const VOICE_BYTES: usize = 2 * 1024 * 1024;
const VOICE_LIMIT: usize = VOICE_BYTES / size_of::<Voice>();
const CONTROL_PERIOD: u64 = 32;

#[derive(Clone, Copy)]
struct Event {
    start: f64,
    hit: Trigger,
    last_off: f64,
}

impl Event {
    fn elapsed(self, project: &Project, beat: f64) -> f64 {
        project.seconds_between(self.start, beat)
    }
}

struct Score {
    events: Vec<Event>,
    by_id: Vec<(u64, usize)>,
    polyphony: usize,
}

impl Score {
    fn new(project: &Project, mix: &Mix) -> Self {
        let mut events = Vec::with_capacity(project.note_count());
        for (i, track) in project.tracks.iter().enumerate() {
            if mix.parked(i) {
                continue;
            }
            for (index, clip) in track.clips.iter().enumerate().filter(|(_, c)| !c.muted) {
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
                        track: i,
                        note: Some(note.id),
                        clip: (!clip.performance.is_empty()).then_some(index),
                        pitch: note.pitch,
                        velocity: note.velocity,
                        off,
                        seed: seed as u32,
                        elapsed: 0.,
                    };
                    events.push(Event {
                        start,
                        hit,
                        last_off: 0.,
                    });
                }
            }
        }
        events.sort_unstable_by(|a, b| {
            a.start
                .total_cmp(&b.start)
                .then(a.hit.note.cmp(&b.hit.note))
        });
        let mut polyphony = Self::peak_voices(&events);
        if polyphony > VOICE_LIMIT {
            let solo = project.tracks.iter().any(|t| t.solo);
            events.retain(|e| {
                let t = &project.tracks[e.hit.track];
                mix.local(e.hit.track, t, solo)
            });
            polyphony = Self::peak_voices(&events);
        }
        let mut last_off: f64 = 0.;
        let mut by_id = Vec::with_capacity(events.len());
        for (i, event) in events.iter_mut().enumerate() {
            last_off = last_off.max(event.hit.off);
            event.last_off = last_off;
            by_id.push((event.hit.note.unwrap_or_default(), i));
        }
        by_id.sort_unstable();
        Self {
            events,
            by_id,
            polyphony,
        }
    }

    fn find(&self, note_id: u64) -> Option<Event> {
        let i = self
            .by_id
            .binary_search_by_key(&note_id, |pair| pair.0)
            .ok()?;
        Some(self.events[self.by_id[i].1])
    }

    fn cursor(&self, beat: f64) -> usize {
        self.events.partition_point(|e| e.start < beat)
    }

    fn peak_voices(events: &[Event]) -> usize {
        let mut peak = BASE_VOICES;
        if events.len() > peak {
            let mut ends: Vec<_> = events.iter().map(|e| e.hit.off).collect();
            ends.sort_unstable_by(f64::total_cmp);
            let mut retired = 0;
            for (i, event) in events.iter().enumerate() {
                while ends[retired] <= event.start {
                    retired += 1;
                }
                peak = peak.max(i + 1 - retired);
            }
        }
        peak
    }

    fn voice_pool(&self) -> Vec<Voice> {
        let reserve = if self.polyphony > BASE_VOICES {
            BASE_VOICES
        } else {
            0
        };
        Vec::with_capacity((self.polyphony + reserve).min(VOICE_LIMIT))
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

struct GridFx {
    effect: GridEffect,
    wet: f32,
    target: f32,
}

impl GridFx {
    fn process(&mut self, input: Frame, beat: f64, smooth: f32, color: Color) -> Frame {
        if self.wet == 0. && self.target == 0. {
            return input;
        }
        self.wet = if (self.wet - self.target).abs() < 0.00001 {
            self.target
        } else {
            mix(self.wet, self.target, smooth)
        };
        if self.wet == 0. {
            self.effect.reset();
            return input;
        }
        let signal = self.effect.tick(
            input,
            beat,
            cadence_grid::Controls {
                tone: color.tone,
                resonance: color.resonance,
                morph: color.morph,
                motion: color.motion,
                width: color.width,
            },
        );
        if self.wet == 1. {
            signal
        } else {
            blend(input, signal, self.wet)
        }
    }
}

struct Strip {
    program: Option<Program>,
    fx: Option<Box<GridFx>>,
    rack: Rack,
    params: Controls,
    target: Controls,
    audible: bool,
    meter: Frame,
    last: Frame,
    moved: Option<(usize, bool)>,
}

impl Strip {
    fn new(track: &Track, sr: f32, bpm: f32, audible: bool) -> Self {
        let params = Controls::from_track(track, 0., audible);
        Self {
            program: track
                .patch
                .graph
                .as_ref()
                .and_then(|graph| Program::compile(graph, sr).ok()),
            fx: track.patch.fx_graph.as_deref().and_then(|graph| {
                let effect = GridEffect::compile(graph, sr).ok()?;
                let wet = track.patch.fx_wet;
                Some(Box::new(GridFx {
                    effect,
                    wet,
                    target: wet,
                }))
            }),
            rack: Rack::new(&track.inserts, sr, bpm),
            params,
            target: params,
            audible,
            meter: SILENCE,
            last: SILENCE,
            moved: None,
        }
    }

    fn process(&mut self, input: Frame, beat: f64, smooth: f32) -> Frame {
        let p = &mut self.params;
        p.level = blend(p.level, self.target.level, smooth);
        p.delay = mix(p.delay, self.target.delay, smooth);
        p.reverb = mix(p.reverb, self.target.reverb, smooth);
        let signal = match &mut self.fx {
            Some(fx) => fx.process(input, beat, smooth, p.color),
            None => input,
        };
        self.rack.process(signal, beat)
    }

    fn post(&mut self, mut out: Frame, decay: f32) -> Frame {
        for (i, v) in out.iter_mut().enumerate() {
            *v = clean(*v * self.params.level[i]);
            self.meter[i] = clean(v.abs().max(self.meter[i] * decay));
        }
        self.last = out;
        out
    }
}

pub struct Plan {
    deck: Option<Box<launcher::Deck>>,
    project: Arc<Project>,
    plugins: Option<Box<plugins::Board>>,
    score: Score,
    regions: Regions,
    cache: Cache,
    ahead_seconds: f64,
    strips: Vec<Strip>,
    mix: Mix,
    by_id: Vec<(u64, usize)>,
    voice_pool: Vec<Voice>,
    master: Rack,
}

impl Plan {
    pub fn new(mut project: Arc<Project>, sr: f32) -> Self {
        if !project.media.is_empty() {
            for i in 0..project.tracks.len() {
                let t = &project.tracks[i];
                if t.patch.sample.is_none()
                    && t.plays_samples()
                    && let Some(sample) = project.sampler(t).cloned()
                {
                    Arc::make_mut(&mut project).tracks[i].patch.sample = Some(sample);
                }
            }
        }
        let bpm = project.bpm as f32;
        let solo = project.tracks.iter().any(|track| track.solo);
        let mix = Mix::new(&project, sr);
        let strips = project
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if mix.parked(i) {
                    Strip::new(&Track::default(), sr, bpm, false)
                } else {
                    Strip::new(t, sr, bpm, mix.enabled(i, t, solo))
                }
            })
            .collect();
        let mut by_id: Vec<_> = project
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id, i))
            .collect();
        by_id.sort_unstable();
        let score = Score::new(&project, &mix);
        let demand = project.stream_demand();
        let regions = Regions::new(&project, sr, &score, &mix, demand.ahead_seconds);
        let plugins = plugins::Board::new(&project, sr, &mix);
        let keys = disk_keys(&project, &mix);
        Self {
            deck: None,
            voice_pool: score.voice_pool(),
            mix,
            by_id,
            plugins,
            regions,
            cache: Cache::prepare(demand.pages, keys),
            ahead_seconds: demand.ahead_seconds,
            score,
            master: Rack::new(&project.inserts, sr, bpm),
            strips,
            project,
        }
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.by_id
            .binary_search_by_key(&id, |pair| pair.0)
            .ok()
            .map(|i| self.by_id[i].1)
    }

    pub fn peaks(&self) -> Peaks {
        self.mix.peaks.clone()
    }

    pub fn voice_warning(&self) -> Option<&'static str> {
        if self.mix.invalid {
            return Some("Invalid mixer routing. Check outputs, sends and sidechains.");
        }
        if self
            .plugins
            .as_ref()
            .is_some_and(|board| board.excess_alignment())
        {
            return Some(
                "Printed rack timing exceeds the mix alignment budget. Lower the sample rate or mute the print.",
            );
        }
        (self.score.polyphony > VOICE_LIMIT).then_some(
            "Too many notes at once for the synth voice pool. Thin the chord or solo fewer parts.",
        )
    }

    pub fn check_bounce(&self) -> anyhow::Result<()> {
        if let Some(warning) = self.voice_warning() {
            anyhow::bail!(warning);
        }
        Ok(())
    }
}

fn disk_keys(project: &Project, mix: &Mix) -> bool {
    project
        .tracks
        .iter()
        .enumerate()
        .any(|(i, t)| !mix.parked(i) && t.patch.sample.as_ref().is_some_and(|s| s.disk.is_some()))
}

#[derive(Clone, Copy, Default)]
pub struct Meters {
    pub media: (u64, u64),
    pub playing: bool,
    pub beat: f64,
    pub master: Frame,
}

#[derive(Default)]
struct Click {
    next: f64,
    step: f32,
    age: f32,
    active: bool,
}

impl Click {
    fn tick(&mut self, beat: f64, sr: f32, project: &Project) -> f32 {
        if beat >= self.next {
            let bar = project.measure(self.next);
            let strong = self.next == bar.start;
            self.next = (self.next + bar.pulse()).min(bar.end);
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
    reader: Reader,
    prime_frames: u32,
    cue: bool,
    sr: f32,
    offline: bool,
    bounce_end: Option<(u64, f64)>,
    voices: Vec<Voice>,
    returns: Returns,
    guard: Guard,
    pub guard_input_peak: f32,
    click: Click,
    pub playing: bool,
    pub beat: f64,
    beat_error: f64,
    time: Option<Time>,
    after_loop: bool,
    fx_beat: f64,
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
    pub fn new(mut plan: Plan, sr: f32, offline: bool) -> Self {
        let bpm = plan.project.bpm;
        let gain = plan.project.master;
        let time = Time::new(&plan.project, 0., sr);
        let step = time.map_or(bpm / (60. * sr as f64), |t| t.step(&plan.project, 0.));
        let mut renderer = Self {
            sr,
            voices: std::mem::take(&mut plan.voice_pool),
            time,
            reader: Reader::new(offline, std::mem::take(&mut plan.cache)),
            plan,
            prime_frames: 0,
            cue: false,
            offline,
            bounce_end: None,
            returns: Returns::new(sr, bpm as f32),
            guard: Guard::new(sr),
            guard_input_peak: 0.,
            click: Click::default(),
            playing: false,
            beat: 0.,
            beat_error: 0.,
            after_loop: false,
            fx_beat: 0.,
            step,
            next: 0,
            tick: 0,
            fade: 1.,
            edge: SILENCE,
            last: SILENCE,
            gain,
            meter: SILENCE,
            meter_decay: 1. - coefficient(0.31, sr),
            smooth: coefficient(0.003, sr),
            quiet: u64::MAX,
            live_seed: 0x51cab0ba,
        };
        renderer.preload(true);
        renderer
    }

    pub fn check_media(&self) -> anyhow::Result<()> {
        self.reader.check()
    }

    pub fn media_status(&self) -> (u64, u64) {
        (self.reader.underruns, self.reader.errors)
    }

    fn preload(&mut self, cue: bool) {
        if self.offline {
            return;
        }
        self.reader.pump();
        self.cue = cue || (self.cue && self.prime_frames > 0);
        self.prime_frames = if self.prime_start() {
            0
        } else {
            self.sr as u32 / 2
        };
    }

    fn prime_regions(&mut self) -> Primed {
        if let Some(deck) = self.plan.deck.as_ref() {
            return deck.prime(&self.plan.project, self.beat, &mut self.reader);
        }
        let seconds = self.plan.ahead_seconds;
        let (position, ahead) = self
            .time
            .as_ref()
            .map_or((self.beat, self.step * self.sr as f64 * seconds), |t| {
                (t.seconds, seconds)
            });
        self.plan
            .regions
            .prime(&self.plan.project, position, ahead, &mut self.reader)
    }

    fn prime_start(&mut self) -> bool {
        let mut ready = self.prime_regions();
        let project = &self.plan.project;
        for voice in &self.voices {
            ready &= voice.prime(&project.tracks[voice.hit.track].patch, &mut self.reader);
        }
        ready &= self.plan.regions.preload_keys(project, &mut self.reader);
        if self.cue { ready.all() } else { ready.now }
    }

    fn count_hold(&mut self) {
        self.reader.underruns += u64::from(!self.cue);
    }

    #[cfg(test)]
    pub(crate) fn finish_reads(&mut self, limit: std::time::Duration) {
        let start = std::time::Instant::now();
        while !self.reader.pump() {
            assert!(start.elapsed() < limit, "Disk worker did not respond");
            std::thread::yield_now();
        }
    }

    pub(crate) fn priming(&self) -> bool {
        self.prime_frames > 0
    }

    pub fn meters(&self) -> Meters {
        self.plan.mix.publish(&self.plan.strips);
        let beat = if self.playing
            && let Some(board) = &self.plan.plugins
        {
            board.delayed(self.beat)
        } else {
            self.beat
        };
        Meters {
            media: self.media_status(),
            playing: self.playing,
            beat,
            master: self.meter,
        }
    }

    pub fn peaks(&self) -> Peaks {
        self.plan.peaks()
    }

    pub fn track_frame(&self, index: usize) -> Frame {
        self.plan.strips[index].last
    }

    pub fn duck_gain(&self, index: usize) -> f32 {
        self.plan.mix.duck_gain(index).unwrap_or(1.)
    }

    pub fn active_frames(&self) -> impl Iterator<Item = (usize, Frame)> + '_ {
        self.plan
            .mix
            .active
            .iter()
            .map(|&i| (i, self.track_frame(i)))
    }

    fn declick(&mut self) {
        self.edge = self.last;
        self.fade = if self.voices.is_empty() && peak(self.last) < 1e-6 {
            1.
        } else {
            0.
        };
    }

    fn controls(&mut self, snap: bool) {
        if snap {
            self.gain = self.plan.project.master;
        }
        let delayed = self
            .plan
            .plugins
            .as_ref()
            .map_or(self.beat, |b| b.delayed(self.beat));
        let p = &self.plan.project;
        if self.time.is_some() {
            self.returns.sync(p, delayed, snap);
            self.plan.master.sync(p, delayed, snap);
        }
        for &i in &self.plan.mix.active {
            let strip = &mut self.plan.strips[i];
            let track = &p.tracks[i];
            if self.time.is_some() {
                strip.rack.sync(p, delayed, snap);
            }
            let mut c = Controls::from_track(track, delayed, strip.audible);
            if delayed != self.beat {
                c.color = Controls::from_track(track, self.beat, strip.audible).color;
            }
            strip.target = c;
            if snap {
                strip.params = c;
            } else {
                strip.params.color = c.color;
            }
        }
    }

    fn asleep(&self) -> bool {
        !self.playing
            && !self.plan.regions.ringing()
            && self.voices.is_empty()
            && self.quiet > self.sr as u64 * 3
            && self.plan.plugins.as_ref().is_none_or(|b| !b.held())
    }

    pub fn replace(&mut self, incoming: &mut Plan) {
        self.reader.grow(&mut incoming.cache);
        if incoming.deck.is_some() || self.plan.deck.is_some() {
            self.pause();
            self.quiet = u64::MAX;
            self.beat = 0.;
        }
        if (self.voices.is_empty() && incoming.voice_pool.capacity() >= BASE_VOICES)
            || incoming.voice_pool.capacity() > self.voices.capacity()
        {
            incoming.voice_pool.append(&mut self.voices);
            std::mem::swap(&mut self.voices, &mut incoming.voice_pool);
        }
        self.step = incoming.project.bpm / (60. * self.sr as f64);
        self.returns.tempo(incoming.project.bpm as f32);
        if self.asleep() && self.plan.plugins.is_none() {
            std::mem::swap(&mut self.plan, incoming);
            self.seek(self.beat);
            return;
        }
        let old = &mut self.plan;
        if old.project.loop_end != incoming.project.loop_end {
            self.after_loop = self.beat >= incoming.project.loop_end;
        }
        let mut edge = old.strips.len() != incoming.strips.len();
        if let (Some(prev), Some(next)) = (&mut old.plugins, &mut incoming.plugins) {
            next.inherit(prev);
        } else {
            edge |= old.plugins.is_some() != incoming.plugins.is_some();
        }
        for &i in &old.mix.active {
            let track = &old.project.tracks[i];
            old.strips[i].moved = None;
            let Some(j) = incoming.index(track.id) else {
                edge = true;
                continue;
            };
            if incoming.mix.parked(j) {
                edge = true;
                continue;
            }
            incoming.mix.activate(j);
            edge |= incoming.mix.inherit(j, &old.mix, i);
            let new_track = &incoming.project.tracks[j];
            if let (Some(prev), Some(next)) = (&mut old.plugins, &mut incoming.plugins) {
                edge |= next.inherit_track(prev, i, j, &incoming.score, self.beat);
            }
            let a = &mut old.strips[i];
            let b = &mut incoming.strips[j];
            match (&a.fx, &mut b.fx) {
                (Some(prev), Some(next)) => {
                    next.wet = prev.wet;
                    next.effect.inherit(&prev.effect);
                    edge |= prev.effect.fingerprint() != next.effect.fingerprint();
                }
                (None, None) => {}
                _ => edge = true,
            }
            edge |= b.rack.inherit(&mut a.rack);
            b.params = a.params;
            b.meter = a.meter;
            let rebuild = track.patch.instrument != new_track.patch.instrument
                || track.patch.layer != new_track.patch.layer
                || track.patch.layer_semitones != new_track.patch.layer_semitones
                || track.patch.sample.as_ref().map(Arc::as_ptr)
                    != new_track.patch.sample.as_ref().map(Arc::as_ptr)
                || a.program.as_ref().map(Program::fingerprint)
                    != b.program.as_ref().map(Program::fingerprint);
            a.moved = Some((j, rebuild));
            edge |= rebuild
                || track.patch.wave_a != new_track.patch.wave_a
                || track.patch.wave_b != new_track.patch.wave_b
                || track.patch.sample_start != new_track.patch.sample_start
                || track.patch.sample_end != new_track.patch.sample_end;
        }
        edge |= incoming.master.inherit(&mut old.master);
        edge |= incoming.regions.changed(&old.regions);
        std::mem::swap(old, incoming);
        self.beat = self.beat.min(self.plan.project.length);
        self.sync_time();
        self.controls(false);
        self.voices.retain_mut(|voice| {
            let Some((track, rebuild)) = incoming.strips[voice.hit.track].moved else {
                return false;
            };
            voice.hit.track = track;
            if self
                .plan
                .plugins
                .as_ref()
                .is_some_and(|b| b.instrument(track))
            {
                return false;
            }
            let patch = &self.plan.project.tracks[track].patch;
            if let Some(note) = voice.hit.note {
                let Some(e) = self.plan.score.find(note) else {
                    voice.choke();
                    return !rebuild && self.plan.strips[track].audible;
                };
                if e.hit.track != track
                    || e.hit.pitch != voice.hit.pitch
                    || (!voice.released() && e.start >= self.beat)
                {
                    voice.choke();
                    return !rebuild;
                }
                voice.hit.off = e.hit.off;
                voice.origin = e.start;
                if voice.hit.clip.is_some() && e.hit.clip.is_none() {
                    voice.expression = Default::default();
                }
                voice.hit.clip = e.hit.clip;
                voice.hit.velocity = e.hit.velocity;
            }
            if rebuild {
                if voice.released() {
                    return false;
                }
                let strip = &self.plan.strips[track];
                let expression = voice.expression;
                *voice = Voice::new(
                    voice.hit,
                    voice.origin,
                    patch,
                    strip.params.color,
                    self.sr,
                    strip.program.as_ref(),
                );
                voice.expression = expression;
            } else {
                voice.refresh(patch, self.sr);
            }
            true
        });
        if edge {
            self.declick();
        }
        self.reposition(self.beat - 0.5 * self.step, self.playing, false);
    }

    fn sync_time(&mut self) {
        self.time = Time::new(&self.plan.project, self.beat, self.sr);
        if let Some(time) = &self.time {
            self.step = time.step(&self.plan.project, self.beat);
        }
    }

    pub fn panic(&mut self) {
        self.declick();
        self.plan.regions.stop_tail();
        self.voices.clear();
        if let Some(board) = &mut self.plan.plugins {
            board.reset();
        }
        self.returns.reset();
        self.plan.master.reset();
        self.plan.mix.reset();
        for &i in &self.plan.mix.active {
            let strip = &mut self.plan.strips[i];
            if let Some(fx) = &mut strip.fx {
                fx.effect.reset();
                fx.wet = fx.target;
            }
            strip.rack.reset();
        }
        self.guard = Guard::new(self.sr);
        self.click.active = false;
    }

    pub fn seek(&mut self, beat: f64) {
        self.panic();
        self.beat_error = 0.;
        self.beat = if beat.is_finite() {
            beat.clamp(0., self.plan.project.length)
        } else {
            0.
        };
        self.after_loop = self.beat >= self.plan.project.loop_end;
        self.fx_beat = self.beat;
        self.sync_time();
        self.controls(true);
        self.reposition(self.beat, self.playing, true);
    }

    pub fn play(&mut self) {
        if self.playing {
            return;
        }
        if self.beat >= self.plan.project.length {
            self.seek(0.);
        }
        self.playing = true;
        self.shift_live_origins(self.beat - self.fx_beat);
        self.quiet = 0;
        self.reposition(self.beat, true, true);
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.fx_beat = self.beat;
        self.panic();
    }

    fn reposition(&mut self, from: f64, chase: bool, cue: bool) {
        self.next = self.plan.score.cursor(from);
        self.plan.regions.seek(if self.time.is_some() {
            self.plan.project.seconds_at(from)
        } else {
            from
        });
        self.click.next = self.plan.project.measure(from).click_at_or_after(from);
        if !chase {
            self.preload(true);
            return;
        }
        for i in (0..self.next).rev() {
            let e = self.plan.score.events[i];
            if e.last_off <= from || self.voices.len() == self.voices.capacity() {
                break;
            }
            if e.hit.off <= from
                || (self.plan.project.tracks[e.hit.track].patch.instrument == Instrument::Kit
                    && !self
                        .plan
                        .plugins
                        .as_ref()
                        .is_some_and(|b| b.instrument(e.hit.track))
                    && self.plan.strips[e.hit.track].program.is_none())
            {
                continue;
            }
            if self
                .voices
                .iter()
                .any(|v| v.hit.note == e.hit.note && !v.released())
            {
                continue;
            }
            let mut hit = e.hit;
            hit.elapsed = e.elapsed(&self.plan.project, from);
            self.strike_at(hit, e.start);
        }
        self.preload(cue);
    }

    fn strike(&mut self, hit: Trigger) {
        self.strike_at(
            hit,
            if self.playing {
                self.beat
            } else {
                self.fx_beat
            },
        );
    }

    fn shift_live_origins(&mut self, delta: f64) {
        for voice in &mut self.voices {
            if voice.hit.note.is_none() {
                voice.origin += delta;
            }
        }
    }

    fn strike_at(&mut self, hit: Trigger, origin: f64) {
        if self.plan.mix.parked(hit.track) {
            return;
        }
        self.plan.mix.activate(hit.track);
        if self.plan.plugins.as_mut().is_some_and(|b| b.strike(hit)) {
            self.quiet = 0;
            return;
        }
        let patch = &self.plan.project.tracks[hit.track].patch;
        let strip = &self.plan.strips[hit.track];
        if strip.program.is_none()
            && patch.instrument == Instrument::Kit
            && matches!(hit.pitch, 42 | 44 | 46)
        {
            for voice in &mut self.voices {
                if voice.hit.track == hit.track && matches!(voice.hit.pitch, 42 | 44 | 46) {
                    voice.choke();
                }
            }
        }
        let voice = Voice::new(
            hit,
            origin,
            patch,
            strip.params.color,
            self.sr,
            strip.program.as_ref(),
        );
        if self.voices.len() < self.voices.capacity() {
            self.voices.push(voice);
        } else {
            let priority = |v: &Voice| {
                if !self.plan.strips[v.hit.track].audible {
                    -1.
                } else {
                    v.level + if v.released() || v.is_kit() { 0. } else { 0.5 }
                }
            };
            let mut i = 0;
            for j in 1..self.voices.len() {
                if priority(&self.voices[j]) < priority(&self.voices[i]) {
                    i = j;
                }
            }
            if !strip.audible && self.plan.strips[self.voices[i].hit.track].audible {
                return;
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
        let Some(track) = self.plan.index(id) else {
            return;
        };
        self.live_seed = self.live_seed.wrapping_add(0x9e3779b9);
        self.strike(Trigger {
            track,
            note: None,
            clip: None,
            pitch: pitch.min(127),
            velocity: velocity.min(1.),
            off: f64::INFINITY,
            seed: self.live_seed,
            elapsed: 0.,
        });
    }

    pub fn note_off(&mut self, id: u64, pitch: u8) {
        if let Some(i) = self.plan.index(id)
            && let Some(board) = &mut self.plan.plugins
        {
            board.note_off(i, pitch);
        }
        for voice in &mut self.voices {
            if voice.hit.note.is_none()
                && voice.hit.pitch == pitch
                && self.plan.project.tracks[voice.hit.track].id == id
            {
                voice.release();
            }
        }
    }

    pub(crate) fn express(&mut self, id: u64, pitches: u128, state: cadence_core::Expression) {
        for voice in &mut self.voices {
            if voice.hit.note.is_none()
                && !voice.released()
                && pitches & (1 << voice.hit.pitch) != 0
                && self.plan.project.tracks[voice.hit.track].id == id
            {
                voice.expression = state;
            }
        }
    }

    pub(crate) fn release_at(&mut self, frame: u64, beat: f64) {
        debug_assert!(self.offline);
        self.bounce_end = Some((frame, beat));
    }

    fn schedule(&mut self) {
        if self.plan.deck.is_some() {
            self.launch_frame();
            return;
        }
        let project = &self.plan.project;
        let looping = project.looping && !self.offline && !self.after_loop;
        let end = if looping {
            project.loop_end
        } else {
            project.length
        };
        let (end, finished) = match self.bounce_end {
            Some((frame, at)) => (at, self.tick >= frame),
            None => (end, self.beat + 0.5 * self.step >= end),
        };
        if finished {
            if let Some(board) = &mut self.plan.plugins {
                board.release_score();
            }
            for voice in &mut self.voices {
                if voice.hit.note.is_some() {
                    voice.release();
                }
            }
            if !looping {
                if end == project.length {
                    let position = self.time.as_ref().map_or(self.beat, |time| time.seconds);
                    self.plan.regions.start_tail(position);
                }
                self.playing = false;
                self.beat = end;
                return;
            }
            let start = project.loop_start;
            if let Some(time) = &mut self.time {
                self.beat = time.wrap(project);
                self.step = time.step(project, self.beat);
            } else {
                let carry = self.beat - end;
                self.beat = start + if carry.abs() <= self.step { carry } else { 0. };
            }
            self.shift_live_origins(start - end);
            self.reposition(start, true, false);
            self.controls(false);
        }
        let until = self.beat + self.step * 0.5;
        if let Some(board) = &mut self.plan.plugins {
            board.release_due(until);
        }
        let mut fired = 0;
        while let Some(event) = self.plan.score.events.get(self.next) {
            if event.start > until || event.start >= end {
                break;
            }
            if fired >= self.voices.capacity() {
                self.next = self.plan.score.events.partition_point(|e| e.start <= until);
                break;
            }
            self.strike_at(event.hit, event.start);
            fired += 1;
            self.next += 1;
        }
    }

    pub fn frame(&mut self) -> Frame {
        self.frame_with_mix(|_, _| {})
    }

    pub fn frame_with_mix(&mut self, tap: impl FnOnce([Frame; 2], Frame)) -> Frame {
        self.render_frame::<false>(tap)
    }

    fn render_frame<const PRINT: bool>(&mut self, tap: impl FnOnce([Frame; 2], Frame)) -> Frame {
        if self.plan.mix.invalid || self.asleep() {
            return SILENCE;
        }
        if !self.offline && (self.prime_frames > 0 || self.tick.is_multiple_of(64)) {
            let idle = self.reader.pump();
            if self.prime_frames > 0 && self.playing {
                self.prime_frames -= 1;
                if self.prime_frames > 0 && ((self.cue && !idle) || !self.prime_start()) {
                    self.count_hold();
                    return SILENCE;
                }
                self.prime_frames = 0;
            } else if self.playing {
                self.prime_regions();
            } else {
                self.prime_frames = 0;
            }
        }
        if self.playing {
            self.schedule();
            if self.prime_frames > 0 {
                self.count_hold();
                return SILENCE;
            }
            self.fx_beat = self.beat;
        }
        if self.tick.is_multiple_of(CONTROL_PERIOD) {
            self.controls(false);
        }
        let buses = &mut self.plan.mix;
        let project = &self.plan.project;
        let now = self.beat + self.step * 0.5;
        if self.playing {
            let (position, until) = self
                .time
                .as_ref()
                .map_or((self.beat, now), |t| (t.seconds, t.seconds + t.half_sample));
            let until = if let Some((frame, end)) = self.bounce_end
                && self.tick + 1 == frame
            {
                let edge = if self.time.is_some() {
                    project.seconds_at(end)
                } else {
                    end
                };
                until.min(edge.next_down())
            } else {
                until
            };
            self.plan
                .regions
                .mix(project, position, until, &mut self.reader, buses);
        } else {
            self.plan.regions.mix_tail(project, &mut self.reader, buses);
        }
        let song = self.fx_beat + self.step * 0.5;
        let mut bar = None;
        self.voices.retain_mut(|voice| {
            if now >= voice.hit.off {
                voice.release();
            }
            let i = voice.hit.track;
            let strip = &self.plan.strips[i];
            let voice_beat = match (&self.plan.deck, voice.hit.clip) {
                (Some(deck), Some(index)) => {
                    deck.expression_beat(i, self.beat, &project.tracks[i].clips[index])
                }
                _ => self.beat,
            };
            let position = VoiceTime {
                expression: voice_beat,
                half_step: self.step * 0.5,
                song,
                bar: if strip.program.as_ref().is_some_and(Program::uses_meter) {
                    *bar.get_or_insert_with(|| {
                        let m = project.measure(song);
                        m.index as f64 + (song - m.start) / (m.end - m.start)
                    })
                } else {
                    0.
                },
            };
            let v = voice.tick(
                &project.tracks[i],
                position,
                strip.params.color,
                self.sr,
                strip.program.as_ref(),
                &mut self.reader,
            );
            buses.add(i, v);
            !voice.done()
        });
        let click = if !self.offline && project.metronome && self.playing {
            self.click.tick(now, self.sr, project)
        } else {
            0.
        };
        let (mix_beat, click) = match &mut self.plan.plugins {
            Some(board) => board.process(buses, project, self.fx_beat, self.playing, click),
            None => (self.fx_beat, click),
        };
        let out = if PRINT {
            buses.take_print()
        } else {
            let (mut main, delay, reverb) = buses.process(
                &mut self.plan.strips,
                mix_beat,
                self.smooth,
                self.meter_decay,
            );
            let returns = self.returns.process(delay, reverb);
            add(&mut main, returns[0], 1.);
            add(&mut main, returns[1], 1.);
            tap(returns, main);
            main = self.plan.master.process(main, mix_beat);
            if click != 0. {
                add(&mut main, [click; 2], 1.);
            }
            self.gain = mix(self.gain, project.master, self.smooth);
            main = main.map(|x| x * self.gain);
            self.guard_input_peak = peak(main);
            let mut out = self.guard.process(main);
            if self.fade < 1. {
                self.fade = (self.fade + 1. / (0.003 * self.sr)).min(1.);
                out = blend(self.edge, out, self.fade);
            }
            self.last = out;
            for (peak, x) in self.meter.iter_mut().zip(out) {
                *peak = clean(x.abs().max(*peak * self.meter_decay));
            }
            out
        };
        if self.playing {
            if let Some(time) = &mut self.time {
                self.beat = time.advance(project);
                self.step = time.step(project, self.beat);
            } else {
                let delta = self.step - self.beat_error;
                let next = self.beat + delta;
                self.beat_error = (next - self.beat) - delta;
                self.beat = next;
            }
        } else {
            self.fx_beat += self.step;
        }
        self.tick = self.tick.wrapping_add(1);
        self.quiet = if peak(out) > 1e-6 {
            0
        } else {
            self.quiet.saturating_add(1)
        };
        out
    }
}
