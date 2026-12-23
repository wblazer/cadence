use crate::{Channel, FilterMode, Graph, Id, MAX_NODES, NoiseColor, ShapeMode, Source, Unit, Wave};
use crate::{LaneMode, Performance, PhaseSync, pulse_hit, rhythm};
use anyhow::{Result, ensure};
use std::f32::consts::{PI, TAU};
use std::hash::{DefaultHasher, Hasher};

#[cfg(feature = "blood-sound")]
mod blood;
#[cfg(feature = "blood-sound")]
use cadence_grid_blood::{Cell as Memory, Gate};

/// The code that runs Grid audio in this process: "blood" or "rust". Not for the audio thread.
pub fn dsp_engine() -> &'static str {
    #[cfg(feature = "blood-sound")]
    if blood::selected() {
        return "blood";
    }
    "rust"
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub morph: f32,
    pub motion: f32,
    pub tone: f32,
    pub resonance: f32,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    fingerprint: u64,
    ops: Box<[Op]>,
    ids: Box<[Id]>,
    outputs: [usize; 2],
    sample_rate: f32,
    dc: f32,
    meter: bool,
    gestures: bool,
    #[cfg(feature = "blood-sound")]
    kernel: Option<cadence_grid_blood::Kernel>,
}

#[derive(Clone, Debug, PartialEq)]
enum Op {
    Input(usize),
    Beat(Wave, f64, f32),
    Follower(usize, f32, f32),
    Osc(Wave, f32, usize, usize, f32, f32),
    Noise(NoiseColor, u32),
    Lfo(Wave, f64, f32),
    Control(Source),
    Envelope(f32, f32, f32, f32, usize),
    Steps(f64, [f32; 8]),
    Phase(PhaseSync, f64, f32),
    Lane(usize, usize, LaneMode, u8, [f32; 8]),
    Pulse(usize, usize, u8, u8, u8, f32),
    Constant(f32),
    Scale(usize, f32, f32),
    Add(usize, usize),
    Multiply(usize, usize),
    Mix(usize, usize, f32, usize, f32),
    Filter(usize, FilterMode, f32, f32, usize, f32, Coefficients),
    Shape(usize, ShapeMode, f32),
    Resonate(usize, f32, f32, f32),
    Hold(usize, usize),
    Slew(usize, f32),
}

impl Program {
    pub fn compile(graph: &Graph, sample_rate: f32) -> Result<Self> {
        Self::build(graph, sample_rate, false)
    }

    fn build(graph: &Graph, sample_rate: f32, effect: bool) -> Result<Self> {
        ensure!(
            (8000.0..=384000.0).contains(&sample_rate),
            "Grid sample rate must be 8000–384000 Hz"
        );
        let nodes = graph.schedule(effect)?;
        let mut hasher = DefaultHasher::new();
        hasher.write(&serde_json::to_vec(&(
            sample_rate,
            graph.left,
            graph.right,
            &nodes,
        ))?);
        let slot = |id| {
            nodes
                .iter()
                .position(|n| n.id == id)
                .expect("validated node")
                + 1
        };
        let cv = |id: Option<_>| id.map(slot).unwrap_or(0);
        let rate = |hz: f32| hz as f64 / sample_rate as f64;
        let fall = |seconds: f32| (-5. / (seconds * sample_rate).max(1.)).exp();
        let glide = |seconds: f32| 1. - (-1. / (seconds * sample_rate)).exp();
        let mut ops = Vec::with_capacity(nodes.len());
        for node in &nodes {
            let op = match node.unit {
                Unit::Input { channel } => Op::Input(usize::from(channel == Channel::Right)),
                Unit::Beat {
                    wave,
                    beats,
                    offset,
                } => Op::Beat(wave, 1. / beats as f64, offset),
                Unit::Follower {
                    input,
                    attack,
                    release,
                } => Op::Follower(slot(input), glide(attack), glide(release)),
                Unit::Osc {
                    wave,
                    ratio,
                    detune,
                    pitch,
                    phase,
                    index,
                    width,
                } => Op::Osc(
                    wave,
                    ratio * (detune / 1200.).exp2(),
                    cv(pitch),
                    cv(phase),
                    index,
                    width,
                ),
                Unit::Noise { color } => {
                    Op::Noise(color, (node.id as u32).wrapping_mul(0x9e3779b9))
                }
                Unit::Lfo { wave, hz, offset } => Op::Lfo(wave, rate(hz), offset),
                Unit::Control { source } => Op::Control(source),
                Unit::Envelope {
                    attack,
                    decay,
                    sustain,
                    release,
                    gate,
                } => Op::Envelope(
                    1. / (attack * sample_rate).max(1.),
                    fall(decay),
                    sustain,
                    fall(release),
                    cv(gate),
                ),
                Unit::Steps { hz, values } => Op::Steps(rate(hz), values),
                Unit::Phase {
                    sync,
                    cycles,
                    span,
                    offset,
                } => Op::Phase(sync, f64::from(cycles) / f64::from(span), offset),
                Unit::Lane {
                    phase,
                    shift,
                    mode,
                    length,
                    values,
                } => Op::Lane(slot(phase), cv(shift), mode, length, values),
                Unit::Pulse {
                    phase,
                    fill,
                    steps,
                    hits,
                    rotate,
                    width,
                } => Op::Pulse(slot(phase), cv(fill), steps, hits, rotate, width),
                Unit::Constant { value } => Op::Constant(value),
                Unit::Scale { input, gain, bias } => Op::Scale(slot(input), gain, bias),
                Unit::Add { a, b } => Op::Add(slot(a), slot(b)),
                Unit::Multiply { a, b } => Op::Multiply(slot(a), slot(b)),
                Unit::Mix {
                    a,
                    b,
                    balance,
                    modulation,
                    depth,
                } => Op::Mix(slot(a), slot(b), balance, cv(modulation), depth),
                Unit::Filter {
                    input,
                    mode,
                    hz,
                    resonance,
                    cutoff,
                    octaves,
                } => {
                    let damping = 1.6 - 1.48 * resonance;
                    let frequency = hz / sample_rate;
                    Op::Filter(
                        slot(input),
                        mode,
                        frequency,
                        damping,
                        cv(cutoff),
                        octaves,
                        Coefficients::new(frequency, damping),
                    )
                }
                Unit::Shape { input, mode, drive } => {
                    let amount = if mode == ShapeMode::Crush {
                        (10. - drive * 0.5625).exp2()
                    } else {
                        drive
                    };
                    Op::Shape(slot(input), mode, amount)
                }
                Unit::Resonate {
                    input,
                    ratio,
                    decay,
                } => {
                    let radius = (-1000_f32.ln() / (decay * sample_rate)).exp();
                    Op::Resonate(slot(input), ratio, radius, (1. - radius * radius).sqrt())
                }
                Unit::Hold { input, clock } => Op::Hold(slot(input), slot(clock)),
                Unit::Slew { input, seconds } => Op::Slew(slot(input), glide(seconds)),
            };
            ops.push(op);
        }
        Ok(Self {
            #[cfg(feature = "blood-sound")]
            kernel: blood::kernel(&ops),
            meter: ops
                .iter()
                .any(|op| matches!(op, Op::Phase(PhaseSync::Bar, ..))),
            gestures: ops.iter().any(|op| {
                matches!(
                    op,
                    Op::Control(
                        Source::Wheel
                            | Source::Pressure
                            | Source::Expression
                            | Source::Brightness
                            | Source::Bend
                    )
                )
            }),
            ops: ops.into_boxed_slice(),
            ids: nodes.iter().map(|n| n.id).collect(),
            outputs: [slot(graph.left), slot(graph.right.unwrap_or(graph.left))],
            sample_rate,
            dc: 1. - (-TAU * 9. / sample_rate).exp(),
            fingerprint: hasher.finish(),
        })
    }

    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    pub fn active_nodes(&self) -> usize {
        self.ops.len()
    }

    pub fn uses_meter(&self) -> bool {
        self.meter
    }

    pub fn uses_gestures(&self) -> bool {
        self.gestures
    }
}

#[cfg(not(feature = "blood-sound"))]
#[derive(Clone, Copy, Debug, Default)]
struct Memory {
    phase: f64,
    x: f32,
    y: f32,
    z: f32,
    rng: u32,
}

#[cfg(not(feature = "blood-sound"))]
#[derive(Clone, Copy, Debug, Default)]
struct Gate {
    high: bool,
    rising: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct VoiceState {
    cells: [Memory; MAX_NODES],
    gates: [Gate; MAX_NODES],
    bus: [f32; MAX_NODES + 1],
    dc: [f32; 2],
    step: f32,
    key: f32,
    velocity: f32,
    random: f32,
}

impl VoiceState {
    pub fn signals<'a>(&'a self, program: &'a Program) -> impl Iterator<Item = (Id, f32)> + 'a {
        program
            .ids
            .iter()
            .copied()
            .zip(self.bus[1..].iter().copied())
    }

    pub fn new(program: &Program, note: f32, velocity: f32, seed: u32) -> Self {
        let note = bounded(note, -48., 192.);
        let mut cells = [Memory::default(); MAX_NODES];
        let mut rng = seed.wrapping_add(0xa511e9b3).max(1);
        for (cell, op) in cells.iter_mut().zip(program.ops.iter()) {
            if let Op::Noise(_, salt) = op {
                cell.rng = (rng ^ salt).max(1);
            }
        }
        Self {
            cells,
            gates: [Gate::default(); MAX_NODES],
            bus: [0.; MAX_NODES + 1],
            dc: [0.; 2],
            step: 440. * ((note - 69.) / 12.).exp2() / program.sample_rate,
            key: (note - 60.) / 12.,
            velocity: bounded(velocity, 0., 1.),
            random: white(&mut rng),
        }
    }

    pub fn tick(
        &mut self,
        program: &Program,
        gate: bool,
        pitch_ratio: f32,
        controls: Controls,
    ) -> [f32; 2] {
        self.tick_at(
            program,
            gate,
            pitch_ratio,
            controls,
            &Performance::default(),
        )
    }

    pub fn tick_at(
        &mut self,
        program: &Program,
        gate: bool,
        pitch_ratio: f32,
        controls: Controls,
        at: &Performance,
    ) -> [f32; 2] {
        let step = self.step * bounded(pitch_ratio, 0., 64.);
        self.run(program, gate, step, controls, [0.; 2], at);
        std::array::from_fn(|i| {
            let x = self.bus[program.outputs[i]] - self.dc[i];
            self.dc[i] = clean(self.dc[i] + program.dc * x);
            let over = (x.abs() - 0.85).max(0.);
            (x.signum() * (x.abs().min(0.85) + 0.15 * over / (0.15 + over))).clamp(-1., 1.)
        })
    }

    fn run(
        &mut self,
        program: &Program,
        gate: bool,
        step: f32,
        controls: Controls,
        input: [f32; 2],
        at: &Performance,
    ) {
        #[cfg(feature = "blood-sound")]
        if self.run_blood(program, gate, step, controls, input, at) {
            return;
        }
        self.run_rust(program, gate, step, controls, input, at);
    }

    fn run_rust(
        &mut self,
        program: &Program,
        gate: bool,
        step: f32,
        controls: Controls,
        input: [f32; 2],
        at: &Performance,
    ) {
        let bus = &mut self.bus;
        for (i, (op, m)) in program.ops.iter().zip(&mut self.cells).enumerate() {
            let value = match *op {
                Op::Input(side) => input[side],
                Op::Beat(wave, rate, offset) => {
                    let phase = wrap((at.song * rate).fract() as f32 + offset);
                    oscillator(wave, phase, 0., 0.5)
                }
                Op::Follower(input, attack, release) => {
                    let level = bus[input].abs();
                    let amount = if level > m.x { attack } else { release };
                    m.x = clean(m.x + (level - m.x) * amount);
                    m.x
                }
                Op::Osc(wave, ratio, pitch, phase, index, width) => {
                    let bend = if pitch == 0 {
                        1.
                    } else {
                        (bus[pitch] / 12.).exp2()
                    };
                    let dt = (step * ratio * bend).min(0.49);
                    let t = wrap(m.phase as f32 + bus[phase] * index);
                    m.phase = (m.phase + dt as f64).fract();
                    let fade = ((0.49 - dt) * 20.).min(1.);
                    oscillator(wave, t, dt, width) * fade
                }
                Op::Noise(color, _) => m.noise(color),
                Op::Lfo(wave, dt, offset) => {
                    let t = wrap(m.phase as f32 + offset);
                    m.phase = (m.phase + dt).fract();
                    oscillator(wave, t, dt as f32, 0.5)
                }
                Op::Control(source) => match source {
                    Source::Gate => gate as u8 as f32,
                    Source::Velocity => self.velocity,
                    Source::Key => self.key,
                    Source::Random => self.random,
                    Source::Morph => bounded(controls.morph, 0., 1.),
                    Source::Motion => bounded(controls.motion, 0., 1.),
                    Source::Tone => bounded(controls.tone, 0., 1.),
                    Source::Resonance => bounded(controls.resonance, 0., 1.),
                    Source::Width => bounded(controls.width, 0., 1.),
                    Source::Wheel => at.wheel.min(127) as f32 / 127.,
                    Source::Pressure => at.pressure.min(127) as f32 / 127.,
                    Source::Brightness => at.brightness.min(127) as f32 / 127.,
                    Source::Expression => at.expression.min(127) as f32 / 127.,
                    Source::Bend => at.bend.clamp(-8192, 8191) as f32 / 8192.,
                },
                Op::Envelope(attack, decay, sustain, release, trigger) => {
                    let high = if trigger == 0 {
                        gate
                    } else {
                        bus[trigger] > 0.
                    };
                    m.envelope(&mut self.gates[i], high, attack, decay, sustain, release)
                }
                Op::Steps(dt, ref values) => {
                    let value = values[m.phase as usize & 7];
                    m.phase += dt;
                    if m.phase >= 8. {
                        m.phase -= 8.;
                    }
                    value
                }
                Op::Phase(sync, rate, offset) => at.phase(sync, rate, offset),
                Op::Lane(phase, shift, mode, length, ref values) => {
                    rhythm::lane(bus[phase], bus[shift], &values[..length as usize], mode)
                }
                Op::Pulse(phase, fill, steps, hits, rotate, width) => {
                    let pos = wrap(bus[phase]).min(1.0_f32.next_down()) * steps as f32;
                    let cell = pos as u8;
                    let entered =
                        m.y != f32::from(cell + 1) || (steps == 1 && (pos - m.x).abs() > 0.5);
                    if entered {
                        let amount = bus[fill].clamp(-1., 1.);
                        let reach = if amount < 0. { hits } else { steps - hits };
                        let count = (hits as f32 + reach as f32 * amount).round() as u8;
                        self.gates[i].high = pulse_hit(cell, steps, count, rotate);
                        m.y = f32::from(cell + 1);
                    }
                    m.x = pos;
                    (gate && self.gates[i].high && pos.fract() < width) as u8 as f32
                }
                Op::Constant(value) => value,
                Op::Scale(a, gain, bias) => bus[a] * gain + bias,
                Op::Add(a, b) => bus[a] + bus[b],
                Op::Multiply(a, b) => bus[a] * bus[b],
                Op::Mix(a, b, balance, modulation, depth) => {
                    let fraction = (balance + bus[modulation] * depth).clamp(0., 1.);
                    bus[a] + fraction * (bus[b] - bus[a])
                }
                Op::Filter(input, mode, frequency, damping, cutoff, octaves, coefficients) => {
                    let c = if cutoff == 0 {
                        coefficients
                    } else {
                        let shift = (bus[cutoff] * octaves).clamp(-16., 16.);
                        Coefficients::new(frequency * shift.exp2(), damping)
                    };
                    m.filter(bus[input], mode, damping, c)
                }
                Op::Shape(input, mode, amount) => {
                    let x = bus[input] * amount;
                    match mode {
                        ShapeMode::Soft => {
                            let y = x.clamp(-3., 3.);
                            y * (27. + y * y) / (27. + 9. * y * y)
                        }
                        ShapeMode::Fold => 1. - 4. * (wrap(0.25 * (x + 1.)) - 0.5).abs(),
                        ShapeMode::Clip => x.clamp(-1., 1.),
                        ShapeMode::Crush => x.round() / amount,
                    }
                }
                Op::Resonate(input, ratio, radius, injection) => {
                    let dt = (step * ratio).min(0.48);
                    let (s, c) = (TAU * dt).sin_cos();
                    let x = radius * (m.x * c - m.y * s) + bus[input] * injection;
                    m.y = clean(radius * (m.y * c + m.x * s));
                    m.x = clean(x);
                    m.y
                }
                Op::Hold(input, clock) => {
                    let high = bus[clock] > 0.;
                    if high && !self.gates[i].high {
                        m.x = bus[input];
                    }
                    self.gates[i].high = high;
                    m.x
                }
                Op::Slew(input, amount) => {
                    m.x = clean(m.x + (bus[input] - m.x) * amount);
                    m.x
                }
            };
            bus[i + 1] = bounded(value, -128., 128.);
        }
    }
}

#[derive(Debug)]
pub struct Effect {
    program: Program,
    state: VoiceState,
}

impl Effect {
    pub fn compile(graph: &Graph, sample_rate: f32) -> Result<Self> {
        let program = Program::build(graph, sample_rate, true)?;
        let state = VoiceState::new(&program, 60., 1., 0);
        Ok(Self { program, state })
    }

    pub fn fingerprint(&self) -> u64 {
        self.program.fingerprint()
    }

    pub fn inherit(&mut self, old: &Self) {
        if self.program.sample_rate == old.program.sample_rate
            && self.program.ids == old.program.ids
            && self
                .program
                .ops
                .iter()
                .zip(&old.program.ops)
                .all(|(new, old)| std::mem::discriminant(new) == std::mem::discriminant(old))
        {
            self.state = old.state;
        }
    }

    pub fn reset(&mut self) {
        self.state = VoiceState::new(&self.program, 60., 1., 0);
    }

    pub fn signals(&self) -> impl Iterator<Item = (Id, f32)> + '_ {
        self.state.signals(&self.program)
    }

    pub fn tick(&mut self, input: [f32; 2], beat: f64, controls: Controls) -> [f32; 2] {
        self.state.run(
            &self.program,
            true,
            self.state.step,
            controls,
            input,
            &Performance {
                song: beat,
                ..Default::default()
            },
        );
        self.program
            .outputs
            .map(|i| self.state.bus[i].clamp(-4., 4.))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Coefficients {
    a: f32,
    b: f32,
    c: f32,
}

impl Coefficients {
    fn new(frequency: f32, damping: f32) -> Self {
        let x = PI * frequency.clamp(0.000025, 0.455);
        let square = x * x;
        let g = x * (945. + square * (square - 105.)) / (945. + square * (15. * square - 420.));
        let a = 1. / (1. + g * (g + damping));
        Self {
            a,
            b: a * g,
            c: a * g * g,
        }
    }
}

trait Module {
    fn filter(&mut self, input: f32, mode: FilterMode, damping: f32, c: Coefficients) -> f32;
    fn noise(&mut self, color: NoiseColor) -> f32;
    fn envelope(
        &mut self,
        gate: &mut Gate,
        high: bool,
        attack: f32,
        decay: f32,
        sustain: f32,
        release: f32,
    ) -> f32;
}

impl Module for Memory {
    fn filter(&mut self, input: f32, mode: FilterMode, damping: f32, c: Coefficients) -> f32 {
        let delta = input - self.y;
        let band = c.a * self.x + c.b * delta;
        let low = self.y + c.b * self.x + c.c * delta;
        self.x = clean(2. * band - self.x);
        self.y = clean(2. * low - self.y);
        match mode {
            FilterMode::Lowpass => low,
            FilterMode::Highpass => input - damping * band - low,
            FilterMode::Bandpass => band,
            FilterMode::Notch => input - damping * band,
        }
    }

    fn noise(&mut self, color: NoiseColor) -> f32 {
        let n = white(&mut self.rng);
        match color {
            NoiseColor::White => n,
            NoiseColor::Pink => {
                self.x = 0.99765 * self.x + n * 0.099046;
                self.y = 0.963 * self.y + n * 0.296516;
                self.z = 0.57 * self.z + n * 1.05269;
                0.225 * (self.x + self.y + self.z + n * 0.1848)
            }
            NoiseColor::Brown => {
                self.x = 0.997 * self.x + n * 0.046;
                self.x
            }
        }
    }

    fn envelope(
        &mut self,
        gate: &mut Gate,
        high: bool,
        attack: f32,
        decay: f32,
        sustain: f32,
        release: f32,
    ) -> f32 {
        if !high {
            self.x = clean(self.x * release);
        } else if !gate.high || gate.rising {
            self.x = (self.x + attack).min(1.);
            gate.rising = self.x < 1.;
        } else {
            self.x = clean(sustain + (self.x - sustain) * decay);
        }
        gate.high = high;
        self.x
    }
}

fn clean(v: f32) -> f32 {
    if v.abs() > 1e-18 {
        bounded(v, -65536., 65536.)
    } else {
        0.
    }
}

fn bounded(v: f32, low: f32, high: f32) -> f32 {
    if v.is_finite() {
        v.clamp(low, high)
    } else {
        0.
    }
}

fn white(seed: &mut u32) -> f32 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *seed = x;
    x as i32 as f32 / 2147483648.
}

fn wrap(t: f32) -> f32 {
    t - t.floor()
}

fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = 1. - t / dt;
        -x * x
    } else if t > 1. - dt {
        let x = 1. + (t - 1.) / dt;
        x * x
    } else {
        0.
    }
}

fn oscillator(wave: Wave, t: f32, dt: f32, width: f32) -> f32 {
    match wave {
        Wave::Sine => (TAU * t).sin(),
        Wave::Triangle => 1. - 4. * (t - 0.5).abs(),
        Wave::Saw => 2. * t - 1. - blep(t, dt),
        Wave::Pulse => {
            let square = if t < width { 1. } else { -1. };
            square + 1. - width * 2. + blep(t, dt) - blep(wrap(t - width), dt)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_prewarp_tracks_tangent_over_the_full_cutoff_range() {
        for i in 1..=4550 {
            let hz = i as f32 * 0.0001;
            let c = Coefficients::new(hz, 0.12);
            let relative = (c.b / c.a) / (PI * hz).tan() - 1.;
            assert!(relative.abs() < 0.0001, "frequency {hz}, error {relative}");
        }
    }
}
