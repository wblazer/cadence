use crate::{
    dsp::*,
    kit::Kit,
    stream::{Primed, Reader},
};
use cadence_core::{Expression, Instrument, Patch, Source, Target, Track, Wave};
use cadence_grid::{Controls, Performance, Program, VoiceState};

pub struct VoiceTime {
    pub expression: f64,
    pub half_step: f64,
    pub song: f64,
    pub bar: f64,
}

#[derive(Clone, Copy)]
pub struct Color {
    pub tone: f32,
    pub resonance: f32,
    pub morph: f32,
    pub motion: f32,
    pub width: f32,
}

#[derive(Clone, Copy)]
pub struct Trigger {
    pub track: usize,
    pub note: Option<u64>,
    pub clip: Option<usize>,
    pub pitch: u8,
    pub velocity: f32,
    pub off: f64,
    pub seed: u32,
    pub elapsed: f64,
}

#[derive(Clone, Copy)]
struct Envelope {
    level: f32,
    attack: f32,
    decay: f32,
    release: f32,
    sustain: f32,
    rising: bool,
    released: bool,
}

impl Envelope {
    fn new(p: &Patch, sr: f32, elapsed: f64) -> Self {
        let t = elapsed as f32;
        let attack_time = p.attack.max(0.0008);
        let decay_time = p.decay.max(0.003);
        let rising = t < attack_time;
        let level = if rising {
            t / attack_time
        } else {
            mix(
                p.sustain,
                1.0,
                (-4.5 * (t - attack_time) / decay_time).exp(),
            )
        };
        Self {
            level,
            rising,
            sustain: p.sustain,
            released: false,
            attack: 1.0 / (attack_time * sr),
            decay: coefficient(decay_time / 4.5, sr),
            release: coefficient(p.release.max(0.008) / 7.0, sr),
        }
    }

    fn tick(&mut self) -> f32 {
        if self.released {
            self.level = clean(self.level * (1.0 - self.release));
        } else if self.rising {
            self.level = (self.level + self.attack).min(1.0);
            self.rising = self.level < 1.0;
        } else {
            self.level = clean(mix(self.level, self.sustain, self.decay));
        }
        self.level
    }
}

#[derive(Clone, Copy)]
struct Mod {
    color: Color,
    velocity: f32,
    pitch: f32,
    lfo: f32,
    pan: Frame,
}

#[derive(Clone, Copy)]
struct Part {
    kind: Instrument,
    step: f32,
    phase: [f32; 6],
    filter: [Filter; 2],
    coeffs: Coeffs,
    position: f64,
    ratio: f64,
    kit: Option<Kit>,
    done: bool,
}

fn osc(wave: Wave, phase: f32, step: f32, noise: f32, duty: f32) -> f32 {
    match wave {
        Wave::Sine => sine(phase),
        Wave::Triangle => triangle(phase),
        Wave::Saw => saw(phase, step),
        Wave::Pulse => pulse(phase, step, duty) * 0.76,
        Wave::Noise => noise,
    }
}

fn sample(patch: &Patch, position: f64, stride: f64, reader: &mut Reader) -> Option<Frame> {
    let source = patch.sample.as_ref()?;
    let start = (patch.sample_start as f64 * source.frame_count() as f64).floor() as usize;
    let end = (patch.sample_end as f64 * source.frame_count() as f64).ceil() as usize;
    let len = end.checked_sub(start)? as f64;
    let fade_frames = (48. * stride).min(len * 0.125).max(1.);
    let fade = ((len - position) / fade_frames).min(1.) as f32;
    if source.disk.is_some() && position < len {
        reader.prime(source, start + position as usize, false);
    }
    reader.interpolate(source, start..end, position, stride, fade)
}

#[inline(always)]
pub fn interpolate(data: &[Frame], position: f64, stride: f64, fade: f32) -> Option<Frame> {
    let i = position as usize;
    let b = data.get(i)?;
    if stride > 1.04 {
        return Some(downsample(data, i, position, stride, fade));
    }
    let c = data.get(i + 1).unwrap_or(&SILENCE);
    let a = data.get(i.wrapping_sub(1)).unwrap_or(b);
    let d = data.get(i + 2).unwrap_or(c);
    let u = (position - i as f64) as f32;
    let frame: Frame = std::array::from_fn(|i| {
        let q = -a[i] + 3.0 * b[i] - 3.0 * c[i] + d[i];
        let r = 2.0 * a[i] - 5.0 * b[i] + 4.0 * c[i] - d[i];
        b[i] + 0.5 * u * (c[i] - a[i] + u * (r + u * q))
    });
    Some(frame.map(|y| finite(y).clamp(-2., 2.) * fade))
}

fn downsample(data: &[Frame], i: usize, position: f64, stride: f64, fade: f32) -> Frame {
    let radius = (stride * 5.).ceil().clamp(8., 24.) as usize;
    let cutoff = 0.45 / stride as f32;
    let mut sum = SILENCE;
    let mut weight = 0.;
    let phase = position.fract() as f32;
    let first = i.saturating_sub(radius - 1);
    for (j, frame) in data.iter().enumerate().take(i + radius + 1).skip(first) {
        let x = (j as isize - i as isize) as f32 - phase;
        let window = 0.5 + 0.5 * sine(0.25 + x / (2. * radius as f32));
        let sinc = if x.abs() < 0.001 {
            2. * std::f32::consts::PI * cutoff
        } else {
            sine(x * cutoff) / x
        };
        let gain = window * sinc;
        add(&mut sum, *frame, gain);
        weight += gain;
    }
    sum.map(|v| finite(v / weight.max(1e-6)).clamp(-2., 2.) * fade)
}

pub(crate) fn sample_ratio(rate: f32, sr: f32, key: i16) -> f64 {
    rate as f64 / sr as f64 * ((key as f64 - 60.) / 12.).exp2()
}

impl Part {
    fn new(kind: Instrument, key: i16, patch: &Patch, hit: Trigger, c: Color, sr: f32) -> Self {
        let freq = note_hz(key as f32);
        let sample_rate = patch.sample.as_ref().map_or(sr, |s| s.sample_rate as f32);
        let ratio = sample_ratio(sample_rate, sr, key);
        let phase = (hit.elapsed * freq as f64).fract() as f32;
        let kit = (kind == Instrument::Kit).then(|| {
            Kit::new(
                key.clamp(0, 127) as u8,
                hit.velocity,
                c.tone,
                c.morph,
                c.motion,
                sr,
            )
        });
        Self {
            kind,
            step: freq / sr,
            phase: [
                phase,
                phase,
                phase + 0.22,
                phase + 0.41,
                phase,
                phase + 0.33,
            ]
            .map(wrap),
            filter: [Filter::default(); 2],
            coeffs: Coeffs::default(),
            position: hit.elapsed * sr as f64 * ratio,
            ratio,
            kit,
            done: kind == Instrument::Kit && hit.elapsed > 0.005,
        }
    }

    fn tune_filter(&mut self, c: Color, velocity: f32, env: f32, pluck: f32, sr: f32) {
        let freq = self.step * sr;
        let t = c.tone;
        let bright = 0.6 + 0.48 * velocity;
        let base = match self.kind {
            Instrument::Kit => return,
            Instrument::Bass => freq * 0.93 + 64.0 * (t * 5.9).exp2() * (0.35 + 1.9 * pluck),
            Instrument::Sub => freq * 1.4 + t * 500.0,
            Instrument::Pluck => freq * 1.25 + 105.0 * (t * 6.4).exp2() * (0.3 + 2.8 * pluck),
            Instrument::Pad => freq * 0.7 + 160.0 * (t * 6.2).exp2() * (0.52 + 0.6 * env),
            Instrument::Keys | Instrument::Bell => freq * 1.4 + 375.0 * (t * 5.65).exp2(),
            Instrument::Lead | Instrument::Synth => {
                freq * 0.72 + 135.0 * (t * 6.9).exp2() * (0.65 + env * 0.9)
            }
            Instrument::Sampler => 140.0 * (t * 7.5).exp2(),
        };
        self.coeffs = Coeffs::new(base * bright, 1.46 - 1.22 * c.resonance, sr);
    }

    fn tick(
        &mut self,
        p: &Patch,
        m: Mod,
        env: f32,
        fall: [f32; 3],
        noise: f32,
        reader: &mut Reader,
    ) -> Frame {
        if self.done {
            return SILENCE;
        }
        if let Some(kit) = &mut self.kit {
            let out = kit.tick(noise, m.color.tone, m.color.morph, m.pitch);
            self.done = kit.done();
            return out;
        }
        let [decay, pluck, transient] = fall;
        let v = m.velocity;
        let step = (self.step * m.pitch).min(0.44);
        let morph = m.color.morph;
        let motion = m.color.motion;
        let fm = p.fm;
        let lfo = m.lfo;
        let ph = &mut self.phase;
        let mut side = 0.;
        let mono = match self.kind {
            Instrument::Keys => {
                ph[0] = wrap(ph[0] + step);
                ph[1] = wrap(ph[1] + (2.0 + 0.003 * motion) * step);
                ph[2] = wrap(ph[2] + 7.013 * step);
                let tine = sine(ph[2]) * (0.09 + 0.58 * morph) * (0.44 * pluck + transient) * v;
                let index = (0.08 + 0.47 * morph + fm) * v * (0.14 + decay + 0.6 * pluck);
                let reed = sine(ph[0] + index * 0.29 * sine(ph[1]));
                side = 0.048 * sine(ph[1] + lfo * 0.07) * decay;
                0.239 * (reed * (0.57 + 0.43 * decay) + tine + noise * transient * 0.065)
            }
            Instrument::Sub => {
                ph[0] = wrap(ph[0] + step);
                let fundamental = sine(ph[0] + fm * 0.15 * sine(ph[0] * 2.));
                0.36 * saturate(
                    (1.4 + 1.8 * morph) * (fundamental + morph * 0.31 * sine(ph[0] * 2.)),
                )
            }
            Instrument::Bass => {
                ph[0] = wrap(ph[0] + step);
                ph[1] = wrap(ph[1] + 2.0 * step * (1.0 + 0.004 * motion));
                let body = sine(ph[0] + fm * 0.25 * sine(ph[1]));
                let edge = mix(
                    saw(ph[0], step),
                    pulse(ph[1], step * 2., 0.41 + lfo * 0.18 * motion),
                    morph,
                );
                0.36 * saturate(body * 1.18 - (0.31 + 0.57 * morph) * edge)
            }
            Instrument::Pluck => {
                let mut string = 0.;
                for (i, phase) in ph.iter_mut().enumerate() {
                    let n = (i + 1) as f32;
                    let increment = step * n * (1.0 + 0.00015 * morph * (n * n - 1.));
                    *phase = wrap(*phase + increment);
                    if increment < 0.46 {
                        let weight = if i == 0 {
                            1.
                        } else {
                            let pick = sine(n * (0.185 - morph * 0.124));
                            pick * (0.72 * pluck + 0.48 * decay) * (1.0 + fm) / n
                        };
                        string += weight * sine(*phase);
                    }
                }
                side = sine(ph[1]) * 0.012 * pluck;
                0.26 * (string * (0.25 * decay + 0.75 * pluck)
                    + noise * (0.15 + 0.18 * v) * transient)
            }
            Instrument::Pad => {
                let drift = 0.0015 + 0.0065 * morph;
                let mut cloud = [0.; 2];
                for (i, phase) in ph.iter_mut().enumerate() {
                    let detune = [-1., 0.77, 0.41, -0.31, 0., 0.][i];
                    let detuned = step * (1.0 + drift * detune + motion * 0.0019 * lfo);
                    *phase = wrap(*phase + detuned);
                    let saw = saw(*phase, detuned);
                    let wave = if i < 4 {
                        mix(saw, triangle(*phase), morph * 0.72)
                    } else {
                        sine(*phase + fm * 0.14 * sine(*phase * 2.0))
                    };
                    cloud[i & 1] += wave;
                }
                side = (cloud[0] - cloud[1]) * 0.071;
                (cloud[0] + cloud[1]) * 0.065
            }
            Instrument::Lead => {
                let vibrato = 1.0 + lfo * motion * (1.0 - pluck) * 0.021;
                ph[0] = wrap(ph[0] + step * vibrato);
                ph[1] = wrap(ph[1] + step * vibrato * 1.0047);
                let duty = 0.28 + 0.2 * morph + motion * lfo * 0.19;
                let a = pulse(ph[0], step, duty);
                let b = saw(ph[1], step);
                side = 0.051 * (a - b);
                let edge = mix(a, b, morph);
                0.29 * saturate(
                    1.2 * edge + (0.41 + fm) * sine(ph[0] + 0.17 * fm * sine(ph[1] * 2.)),
                )
            }
            Instrument::Bell => {
                ph[0] = wrap(ph[0] + step);
                ph[1] = wrap(ph[1] + step * (2.0 + 0.712 * morph));
                ph[2] = wrap(ph[2] + step * 4.166);
                let ring = sine(ph[1]) * (0.15 + morph * 0.33 + fm) * v * decay;
                let chime = sine(ph[0] + ring + 0.075 * pluck * sine(ph[2]));
                side = 0.037 * sine(ph[2]) * decay;
                0.237 * (chime + 0.28 * sine(ph[1]) * pluck) * (0.16 + 0.84 * decay)
            }
            Instrument::Synth => {
                let b_step = (step * pitch_ratio(p.interval as f32 + p.detune * 0.01)).min(0.46);
                ph[0] = wrap(ph[0] + step);
                ph[1] = wrap(ph[1] + b_step);
                let duty = 0.47 + lfo * 0.31 * motion;
                let b = osc(p.wave_b, ph[1], b_step, noise, duty);
                let pm = fm * fm * b * (0.42 + 0.55 * pluck);
                let a = osc(p.wave_a, wrap(ph[0] + pm), step, noise, duty);
                side = 0.18 * (b - a) * morph * (1.0 - morph);
                0.304 * mix(a, b, morph)
            }
            Instrument::Sampler => {
                let stride = self.ratio * m.pitch as f64;
                let Some(frame) = sample(p, self.position, stride, reader) else {
                    self.done = true;
                    return SILENCE;
                };
                self.position += stride;
                side = (frame[1] - frame[0]) * 0.32;
                (frame[0] + frame[1]) * 0.32
            }
            Instrument::Kit => return SILENCE,
        };
        self.filtered([mono - side, mono + side], env)
    }

    fn filtered(&mut self, input: Frame, env: f32) -> Frame {
        let left = self.filter[0].process(input[0], self.coeffs)[0];
        let right = self.filter[1].process(input[1], self.coeffs)[0];
        [left * env, right * env]
    }
}

#[derive(Clone, Copy)]
pub struct Voice {
    pub hit: Trigger,
    pub origin: f64,
    pub expression: Expression,
    a: Part,
    b: Option<Part>,
    env: Envelope,
    random: Noise,
    held_random: f32,
    lfo: f32,
    fall: [f32; 3],
    rates: [f32; 3],
    tick: u32,
    modulation: Mod,
    current_pan: Frame,
    current_pitch: f32,
    gain: f32,
    desired_gain: f32,
    layer_mix: f32,
    smooth: f32,
    cut: f32,
    choke: bool,
    pub level: f32,
    grid: Option<VoiceState>,
}

impl Voice {
    #[cfg(test)]
    pub fn grid_signal(&self, program: &Program, id: cadence_grid::Id) -> f32 {
        self.grid
            .as_ref()
            .unwrap()
            .signals(program)
            .find(|s| s.0 == id)
            .unwrap()
            .1
    }

    pub fn prime(&self, patch: &Patch, reader: &mut Reader) -> Primed {
        let Some(source) = patch.sample.as_ref().filter(|s| s.disk.is_some()) else {
            return Primed::READY;
        };
        let start = (patch.sample_start as f64 * source.frame_count() as f64) as usize;
        let mut ready = Primed::READY;
        for part in std::iter::once(&self.a).chain(self.b.as_ref()) {
            if part.kind == Instrument::Sampler && !part.done {
                ready &= reader.prime(source, start.saturating_add(part.position as usize), false);
            }
        }
        ready
    }

    pub fn new(
        hit: Trigger,
        origin: f64,
        patch: &Patch,
        color: Color,
        sr: f32,
        program: Option<&Program>,
    ) -> Self {
        let mut random = Noise(hit.seed.max(1));
        let held_random = random.sample();
        let key = hit.pitch as i16;
        let grid = program.map(|p| VoiceState::new(p, key as f32, hit.velocity, hit.seed));
        let kind = if grid.is_some() {
            Instrument::Synth
        } else {
            patch.instrument
        };
        let a = Part::new(kind, key, patch, hit, color, sr);
        let b = patch.layer.map(|inst| {
            Part::new(
                inst,
                key + patch.layer_semitones as i16,
                patch,
                hit,
                color,
                sr,
            )
        });
        let time = [0.97, 0.125 + 0.36 * patch.decay, 0.009];
        let gain = hit.velocity * (0.57 + 0.43 * hit.velocity);
        Self {
            hit,
            origin,
            expression: Expression::default(),
            a,
            b,
            random,
            held_random,
            grid,
            env: Envelope::new(patch, sr, hit.elapsed),
            gain: if hit.elapsed > 0. { 0. } else { gain },
            desired_gain: gain,
            layer_mix: patch.layer_mix,
            smooth: coefficient(0.002, sr),
            current_pan: [1.; 2],
            current_pitch: 1.,
            cut: 1.,
            choke: false,
            tick: 0,
            level: 0.,
            lfo: wrap(
                0.22 * color.motion * held_random
                    + (hit.elapsed * patch.lfo_rate as f64).fract() as f32,
            ),
            fall: time.map(|t| (-(hit.elapsed as f32) / t).exp()),
            rates: time.map(|t| (-1.0 / (sr * t)).exp()),
            modulation: Mod {
                color,
                velocity: hit.velocity,
                pitch: 1.,
                lfo: 0.,
                pan: [1.; 2],
            },
        }
    }

    pub fn release(&mut self) {
        self.env.released = true;
    }

    pub fn refresh(&mut self, patch: &Patch, sr: f32) {
        let env = Envelope::new(patch, sr, 0.);
        self.env.attack = env.attack;
        self.env.sustain = env.sustain;
        self.env.decay = env.decay;
        self.env.release = env.release;
        let v = self.hit.velocity;
        self.modulation.velocity = v;
        self.desired_gain = v * (0.57 + 0.43 * v);
    }

    pub fn choke(&mut self) {
        self.env.released = true;
        self.choke = true;
    }

    pub fn is_kit(&self) -> bool {
        self.a.kind == Instrument::Kit
    }

    pub fn released(&self) -> bool {
        self.env.released
    }

    pub fn done(&self) -> bool {
        let silent = self.env.released && self.env.level < 0.0001;
        let finished = |part: &Part| part.done || (silent && part.kit.is_none());
        self.cut <= 0. || (finished(&self.a) && self.b.as_ref().is_none_or(finished))
    }

    fn control(&mut self, patch: &Patch, mut c: Color, sr: f32) {
        let v = self.hit.velocity;
        let env = self.env.level;
        let lfo = sine(self.lfo);
        let mut amp = 1.;
        let mut pan: f32 = 0.;
        let mut tune: f32 = 0.;
        let expression = self.expression;
        if expression != Expression::default() {
            tune = expression.bend as f32 / 4096.;
            tune +=
                expression.modulation as f32 * (0.37 / 127.) * sine(self.tick as f32 * (5.5 / sr));
            c.tone += (expression.brightness as f32 - 64.) / 128.
                + expression.pressure as f32 * (0.4 / 127.);
        }
        c.tone += lfo * c.motion * 0.13;
        for route in &patch.mods {
            let signal = match route.source {
                Source::Lfo => lfo,
                Source::Envelope => env,
                Source::Velocity => v,
                Source::Key => (self.hit.pitch as f32 - 60.) / 60.,
                Source::Random => self.held_random,
            } * route.amount;
            match route.target {
                Target::Tone => c.tone += signal,
                Target::Morph => c.morph += signal,
                Target::Tune => tune += signal * 12.,
                Target::Pan => pan += signal,
                Target::Amplitude => amp += signal,
            }
        }
        c.tone = c.tone.clamp(0., 1.);
        c.morph = c.morph.clamp(0., 1.);
        pan = pan.clamp(-1., 1.);
        amp = amp.clamp(0., 2.) * (expression.expression as f32 / 127.);
        self.modulation = Mod {
            color: c,
            velocity: v,
            lfo,
            pitch: pitch_ratio(tune.clamp(-24., 24.)),
            pan: [(1.0 - pan).sqrt() * amp, (1.0 + pan).sqrt() * amp],
        };
        self.a.tune_filter(c, v, env, self.fall[1], sr);
        if let Some(b) = &mut self.b {
            b.tune_filter(c, v, env, self.fall[1], sr);
        }
    }

    pub fn tick(
        &mut self,
        track: &Track,
        time: VoiceTime,
        color: Color,
        sr: f32,
        program: Option<&Program>,
        reader: &mut Reader,
    ) -> Frame {
        let patch = &track.patch;
        if let Some(index) = self.hit.clip
            && !self.released()
            && let Some(clip) = track.clips.get(index)
        {
            let exact = program.is_some_and(Program::uses_gestures);
            if exact || self.tick & 15 == 0 {
                let at = time.expression + if exact { time.half_step } else { 0. };
                self.expression = clip.expression_at(at - clip.start);
            }
        }
        if self.tick & 15 == 0 {
            self.control(patch, color, sr);
        }
        let env = self.env.tick();
        let mut m = self.modulation;
        if self.tick == 0 {
            self.current_pan = m.pan;
            self.current_pitch = m.pitch;
        } else {
            self.current_pan = blend(self.current_pan, m.pan, 0.135);
            self.current_pitch = mix(self.current_pitch, m.pitch, 0.135);
        }
        m.pan = self.current_pan;
        m.pitch = self.current_pitch;
        self.gain = mix(self.gain, self.desired_gain, self.smooth);
        let mut frame = if let (Some(grid), Some(program)) = (&mut self.grid, program) {
            let c = m.color;
            let controls = Controls {
                tone: c.tone,
                resonance: c.resonance,
                motion: c.motion,
                morph: c.morph,
                width: c.width,
            };
            let e = self.expression;
            let signal = grid.tick_at(
                program,
                !self.env.released,
                m.pitch,
                controls,
                &Performance {
                    song: time.song,
                    bar: time.bar,
                    note: (time.song - self.origin).max(0.),
                    bend: e.bend,
                    wheel: e.modulation,
                    pressure: e.pressure,
                    expression: e.expression,
                    brightness: e.brightness,
                },
            );
            self.a.filtered(signal, env * 0.32)
        } else {
            self.a
                .tick(patch, m, env, self.fall, self.random.sample(), reader)
        };
        if let Some(b) = &mut self.b {
            let layer = b.tick(patch, m, env, self.fall, self.random.sample(), reader);
            self.layer_mix = mix(self.layer_mix, patch.layer_mix, self.smooth);
            frame = blend(frame, layer, self.layer_mix);
        }
        for (v, rate) in self.fall.iter_mut().zip(self.rates) {
            *v = clean(*v * rate);
        }
        self.lfo = wrap(self.lfo + patch.lfo_rate / sr);
        self.tick = self.tick.wrapping_add(1);
        if self.choke {
            self.cut = (self.cut - 1.0 / (0.004 * sr)).max(0.);
        }
        let mid = (frame[0] + frame[1]) * 0.5;
        let side = (frame[1] - frame[0]) * m.color.width * 0.5;
        let level = self.gain * self.cut;
        frame = [
            (mid - side) * m.pan[0] * level,
            (mid + side) * m.pan[1] * level,
        ];
        self.level = peak(frame).max(self.level * 0.997);
        frame
    }
}
