use crate::dsp::*;
use cadence_core::{Effect, EffectKind, Project};
use mixers::{Bell, LowCut, Motion, Phaser, Tape};
use std::f32::consts::TAU;

mod mixers;

#[cfg(test)]
mod tests;

struct Line {
    data: Box<[f32]>,
    index: usize,
    valid: usize,
}

impl Line {
    fn new(n: usize) -> Self {
        Self {
            data: vec![0.; n + 2].into_boxed_slice(),
            index: 0,
            valid: 0,
        }
    }

    fn reset(&mut self) {
        self.index = 0;
        self.valid = 0;
    }

    fn write(&mut self, value: f32) {
        self.data[self.index] = clean(value);
        self.index += 1;
        if self.index == self.data.len() {
            self.index = 0;
        }
        self.valid = (self.valid + 1).min(self.data.len());
    }

    fn tap(&self, n: usize) -> f32 {
        if n > self.valid {
            return 0.;
        }
        let i = if n <= self.index {
            self.index - n
        } else {
            self.index + self.data.len() - n
        };
        self.data[i]
    }

    fn read(&self, delay: f32) -> f32 {
        let n = delay.max(1.) as usize;
        mix(self.tap(n), self.tap(n + 1), delay - n as f32)
    }
}

struct Space {
    lines: [Line; 8],
    lengths: [usize; 8],
    damped: [f32; 8],
    diffuse: [Line; 4],
}

impl Space {
    fn new(sr: f32) -> Self {
        let lengths = [1399., 1601., 1867., 1999., 2311., 2539., 2851., 3191.]
            .map(|n| (n * sr / 48000.).round() as usize | 1);
        Self {
            lines: lengths.map(Line::new),
            lengths,
            damped: [0.; 8],
            diffuse: [173., 317., 109., 269.].map(|n| Line::new((n * sr / 48000.) as usize)),
        }
    }

    fn reset(&mut self) {
        for line in self.lines.iter_mut().chain(&mut self.diffuse) {
            line.reset();
        }
        self.damped = [0.; 8];
    }

    fn process(&mut self, mut x: Frame, p: Params) -> Frame {
        for (i, line) in self.diffuse.iter_mut().enumerate() {
            let z = &mut x[i / 2];
            let v = line.tap(line.data.len() - 2);
            let g = 0.38 + 0.33 * p.amount;
            line.write(*z + g * v);
            *z = v * (1.0 - g * g) - g * *z;
        }
        let mut y = [0.; 8];
        let mut sum = 0.;
        for (i, v) in y.iter_mut().enumerate() {
            let t = self.lines[i].tap(self.lengths[i]);
            self.damped[i] = clean(mix(self.damped[i], t, p.low));
            *v = self.damped[i];
            sum += *v;
        }
        let feedback = 0.43 + 0.519 * p.time;
        let left = x[0] * 0.44;
        let right = x[1] * 0.44;
        let send = [left, right, -right, -left, right, -left, left, -right];
        for i in 0..8 {
            self.lines[i].write(send[i] + feedback * (sum * 0.25 - y[(i + 3) & 7]));
        }
        let level = 0.29 + 0.21 * p.amount;
        [
            (y[0] + y[2] - y[4] + y[5]) * level,
            (y[1] + y[3] - y[6] + y[7]) * level,
        ]
    }
}

#[derive(Clone, Copy, Default)]
struct Params {
    mix: f32,
    amount: f32,
    time: f32,
    tone: f32,
    low: f32,
    delay: f32,
    attack: f32,
    release: f32,
}

impl Params {
    fn delay_beats(time: f32) -> f32 {
        let eighths = [0.125, 1.0 / 6.0, 0.25, 1.0 / 3.0, 0.5, 0.75, 1.0, 1.5, 2.0];
        eighths[(time.clamp(0., 1.) * 8.0).round() as usize]
    }

    fn new(effect: &Effect, sr: f32, bpm: f32) -> Self {
        let tone = effect.tone;
        let time = effect.time;
        let beats = Self::delay_beats(time);
        let hz = 540. * (tone * 4.66).exp2();
        Self {
            mix: if effect.bypass { 0. } else { effect.mix },
            amount: effect.amount,
            time,
            tone,
            low: 1. - (-TAU * hz / sr).exp(),
            delay: sr * (beats * 60.0 / bpm).min(2.0),
            attack: coefficient(0.0007 + 0.038 * tone * tone, sr),
            release: coefficient(0.033 + 0.58 * time * time, sr),
        }
    }

    fn glide(&mut self, to: Self, k: f32) {
        self.mix = mix(self.mix, to.mix, k);
        self.amount = mix(self.amount, to.amount, k);
        self.time = mix(self.time, to.time, k);
        self.tone = mix(self.tone, to.tone, k);
        self.low = mix(self.low, to.low, k);
        self.delay = mix(self.delay, to.delay, k);
        self.attack = mix(self.attack, to.attack, k);
        self.release = mix(self.release, to.release, k);
    }
}

enum Processor {
    Drive(Frame),
    Filter([Filter; 2], Coeffs),
    Compressor(f32),
    Chorus([Line; 2], f32),
    Delay([Line; 2], Frame, Frame),
    Reverb(Box<Space>),
    BellEq(Bell),
    LowCut(LowCut),
    Tape(Box<Tape>),
    Pump(Motion),
    AutoPan(Motion),
    Phaser(Phaser),
}

struct Insert {
    kind: EffectKind,
    processor: Processor,
    params: Params,
    goal: Params,
    smooth: f32,
    sr: f32,
    phase: u32,
}

impl Insert {
    fn sync(&mut self, project: &Project, beat: f64, snap: bool) {
        if self.kind == EffectKind::Delay {
            let start = beat - f64::from(Params::delay_beats(self.goal.time));
            self.goal.delay = self.sr * project.seconds_between(start, beat).min(2.) as f32;
            if snap {
                self.params.delay = self.goal.delay;
            }
        }
    }

    fn new(effect: &Effect, sr: f32, bpm: f32) -> Self {
        let processor = match effect.kind {
            EffectKind::Drive => Processor::Drive(SILENCE),
            EffectKind::Filter => Processor::Filter([Filter::default(); 2], Coeffs::default()),
            EffectKind::Compressor => Processor::Compressor(0.),
            EffectKind::Chorus => {
                Processor::Chorus(std::array::from_fn(|_| Line::new((sr * 0.05) as usize)), 0.)
            }
            EffectKind::Delay => Processor::Delay(
                std::array::from_fn(|_| Line::new((sr * 2.) as usize)),
                SILENCE,
                SILENCE,
            ),
            EffectKind::Reverb => Processor::Reverb(Box::new(Space::new(sr))),
            EffectKind::BellEq => Processor::BellEq(Bell::default()),
            EffectKind::LowCut => Processor::LowCut(LowCut::default()),
            EffectKind::Tape => Processor::Tape(Box::new(Tape::new(sr))),
            EffectKind::Pump => Processor::Pump(Motion::new(sr)),
            EffectKind::AutoPan => Processor::AutoPan(Motion::new(sr)),
            EffectKind::Phaser => Processor::Phaser(Phaser::default()),
        };
        let params = Params::new(effect, sr, bpm);
        Self {
            kind: effect.kind,
            processor,
            params,
            goal: params,
            smooth: coefficient(0.009, sr),
            sr,
            phase: 0,
        }
    }

    fn reset(&mut self) {
        self.phase = 0;
        self.params = self.goal;
        match &mut self.processor {
            Processor::Drive(state) => *state = SILENCE,
            Processor::Filter(filter, _) => *filter = [Filter::default(); 2],
            Processor::Compressor(env) => *env = 0.,
            Processor::Chorus(lines, phase) => {
                lines.iter_mut().for_each(Line::reset);
                *phase = 0.;
            }
            Processor::Delay(lines, low, high) => {
                lines.iter_mut().for_each(Line::reset);
                *low = SILENCE;
                *high = SILENCE;
            }
            Processor::Reverb(reverb) => reverb.reset(),
            Processor::BellEq(eq) => *eq = Bell::default(),
            Processor::LowCut(filter) => *filter = LowCut::default(),
            Processor::Tape(tape) => tape.reset(),
            Processor::Pump(motion) | Processor::AutoPan(motion) => motion.reset(),
            Processor::Phaser(phaser) => *phaser = Phaser::default(),
        }
    }

    fn inherit(&mut self, old: &mut Self) {
        std::mem::swap(&mut self.processor, &mut old.processor);
        self.params = old.params;
        self.phase = old.phase;
    }

    fn process(&mut self, x: Frame, beat: f64) -> Frame {
        if self.goal.mix == 0. && self.params.mix == 0. {
            return x;
        }
        self.params.glide(self.goal, self.smooth);
        let p = self.params;
        let a = p.amount;
        if self.goal.mix == 0. && p.mix < 0.00001 {
            self.reset();
            return x;
        }
        let sr = self.sr;
        let update = self.phase & 15 == 0;
        let wet = match &mut self.processor {
            Processor::Drive(state) => {
                let bias = (p.time - 0.5) * 0.78;
                let gain = 1.0 + 32.0 * a * a;
                let offset = saturate(bias);
                let trim = 1.0 / (1.0 + 2.0 * a);
                std::array::from_fn(|i| {
                    let v = (saturate(gain * x[i] + bias) - offset) * trim;
                    state[i] = clean(mix(state[i], v, p.low));
                    state[i]
                })
            }
            Processor::Filter(filters, coeffs) => {
                if update {
                    *coeffs = Coeffs::new(35. * (p.tone * 9.0).exp2(), 1.6 - 1.38 * a, sr);
                }
                std::array::from_fn(|i| {
                    let [lp, bp, hp] = filters[i].process(x[i], *coeffs);
                    if p.time < 0.5 {
                        mix(lp, bp, p.time * 2.)
                    } else {
                        mix(bp, hp, p.time * 2. - 1.)
                    }
                })
            }
            Processor::Compressor(env) => {
                let level = peak(x);
                *env = clean(mix(
                    *env,
                    level,
                    if level > *env { p.attack } else { p.release },
                ));
                let threshold = 0.048 + 0.78 * (1. - a).powi(3);
                let reduction = threshold / env.max(threshold);
                let gain = mix(1.0, reduction, 0.55 + 0.4 * a) * (1.0 + 0.9 * a);
                x.map(|v| v * gain)
            }
            Processor::Chorus(lines, phase) => {
                *phase = wrap(*phase + (0.075 + 2.2 * p.time * p.time) / sr);
                std::array::from_fn(|i| {
                    let wave = sine(*phase + i as f32 * 0.29);
                    let delay = (0.016 + (p.tone - 0.5) * 0.014 + wave * (0.0008 + a * 0.006)) * sr;
                    let y = lines[i].read(delay);
                    lines[i].write(x[i] + y * 0.17 * a);
                    y
                })
            }
            Processor::Delay(lines, low, high) => {
                for i in 0..2 {
                    let y = lines[i].read(p.delay);
                    low[i] = clean(mix(low[i], y, p.low));
                    high[i] = clean(mix(high[i], low[i], 520. / sr));
                }
                let repeats = [low[0] - high[0], low[1] - high[1]];
                lines[0].write(0.08 * x[0] + 0.26 * x[1] + repeats[1] * 0.87 * a);
                lines[1].write(0.37 * x[0] + 0.68 * x[1] + repeats[0] * 0.87 * a);
                repeats
            }
            Processor::Reverb(reverb) => reverb.process(x, p),
            Processor::BellEq(eq) => eq.process(x, p, sr, update),
            Processor::LowCut(filter) => filter.process(x, p, sr, update),
            Processor::Tape(tape) => tape.process(x, p, sr, update),
            Processor::Pump(motion) => motion.pump(
                x,
                Params {
                    time: self.goal.time,
                    ..p
                },
                beat,
                update,
            ),
            Processor::AutoPan(motion) => motion.pan(
                x,
                Params {
                    time: self.goal.time,
                    ..p
                },
                beat,
                update,
            ),
            Processor::Phaser(phaser) => phaser.process(x, p, sr, update),
        };
        self.phase = self.phase.wrapping_add(1);
        blend(x, wet, p.mix).map(|v| finite(v).clamp(-16., 16.))
    }
}

pub struct Rack(Vec<Insert>);

impl Rack {
    pub fn sync(&mut self, project: &Project, beat: f64, snap: bool) {
        for insert in &mut self.0 {
            insert.sync(project, beat, snap);
        }
    }

    pub fn new(effects: &[Effect], sr: f32, bpm: f32) -> Self {
        Self(
            effects
                .iter()
                .take(cadence_core::MAX_INSERTS)
                .map(|fx| Insert::new(fx, sr, bpm))
                .collect(),
        )
    }

    pub fn reset(&mut self) {
        self.0.iter_mut().for_each(Insert::reset);
    }

    pub fn inherit(&mut self, old: &mut Self) -> bool {
        let mut changed = self.0.len() != old.0.len();
        for (current, old) in self.0.iter_mut().zip(&mut old.0) {
            if current.kind == old.kind {
                current.inherit(old);
            } else {
                changed = true;
            }
        }
        changed
    }

    pub fn process(&mut self, mut x: Frame, beat: f64) -> Frame {
        for effect in &mut self.0 {
            x = effect.process(x, beat);
        }
        x
    }
}

pub struct Returns {
    delay: Insert,
    reverb: Insert,
}

impl Returns {
    pub fn sync(&mut self, project: &Project, beat: f64, snap: bool) {
        self.delay.sync(project, beat, snap);
    }

    pub fn new(sr: f32, bpm: f32) -> Self {
        let delay = Effect {
            kind: EffectKind::Delay,
            mix: 1.,
            amount: 0.55,
            tone: 0.63,
            time: 0.625,
            bypass: false,
        };
        let reverb = Effect {
            kind: EffectKind::Reverb,
            mix: 1.,
            amount: 0.83,
            tone: 0.61,
            time: 0.74,
            bypass: false,
        };
        Self {
            delay: Insert::new(&delay, sr, bpm),
            reverb: Insert::new(&reverb, sr, bpm),
        }
    }

    pub fn tempo(&mut self, bpm: f32) {
        self.delay.goal.delay = self.delay.sr * (45. / bpm).min(2.);
    }

    pub fn reset(&mut self) {
        self.delay.reset();
        self.reverb.reset();
    }

    pub fn process(&mut self, delay: Frame, mut reverb: Frame) -> [Frame; 2] {
        let echo = self.delay.process(delay, 0.);
        add(&mut reverb, echo, 0.24);
        [
            echo.map(|x| x * 0.58),
            self.reverb.process(reverb, 0.).map(|x| x * 0.67),
        ]
    }
}

pub struct Guard {
    dc: Frame,
    dc_cut: f32,
    release: f32,
    level: f32,
}

impl Guard {
    pub fn new(sr: f32) -> Self {
        Self {
            dc: SILENCE,
            level: 0.,
            dc_cut: coefficient(1.0 / (TAU * 11.0), sr),
            release: coefficient(0.13, sr),
        }
    }

    pub fn process(&mut self, mut x: Frame) -> Frame {
        for (v, dc) in x.iter_mut().zip(&mut self.dc) {
            *v = finite(*v).clamp(-16., 16.);
            *dc = clean(mix(*dc, *v, self.dc_cut));
            *v -= *dc;
        }
        let level = peak(x);
        let speed = if level > self.level {
            0.022
        } else {
            self.release
        };
        self.level = clean(mix(self.level, level, speed));
        let gain = 0.76 / self.level.max(0.76);
        x.map(|v| {
            let z = v * gain;
            if z.abs() <= 0.76 {
                z
            } else {
                z.signum() * (0.76 + 0.21 * saturate((z.abs() - 0.76) / 0.21))
            }
        })
    }
}
