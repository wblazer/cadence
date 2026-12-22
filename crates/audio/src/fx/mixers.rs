use super::{Line, Params};
use crate::dsp::*;
use std::f32::consts::{PI, SQRT_2};

#[derive(Default)]
pub(super) struct Bell {
    filters: [Filter; 2],
    coeffs: Coeffs,
    boost: f32,
}

impl Bell {
    pub fn process(&mut self, input: Frame, p: Params, sr: f32, update: bool) -> Frame {
        if update {
            let gain = 10f32.powf((30. * p.amount - 15.) / 20.);
            let hz = 30. * (9. * p.tone).exp2();
            let q = 0.25 * (5. * p.time).exp2();
            let k = 1. / (q * gain.sqrt());
            self.coeffs = Coeffs::new(hz, k, sr);
            self.boost = k * (gain - 1.);
        }
        std::array::from_fn(|i| {
            let band = self.filters[i].process(input[i], self.coeffs)[1];
            input[i] + band * self.boost
        })
    }
}

#[derive(Default)]
pub(super) struct LowCut {
    filters: [[Filter; 2]; 2],
    coeffs: [Coeffs; 2],
}

impl LowCut {
    pub fn process(&mut self, input: Frame, p: Params, sr: f32, update: bool) -> Frame {
        if update {
            let hz = 20. * (7. * p.tone).exp2();
            let q = 0.5 * (2. * p.amount).exp2();
            self.coeffs = [
                Coeffs::new(hz, mix(1., 1.306563, p.time) / q, sr),
                Coeffs::new(hz, 0.5411961 / q, sr),
            ];
        }
        std::array::from_fn(|i| {
            let first = self.filters[i][0].process(input[i], self.coeffs[0])[2];
            let second = self.filters[i][1].process(first, self.coeffs[1])[2];
            mix(first, second, p.time)
        })
    }
}

pub(super) struct Tape {
    lines: [Line; 2],
    head: [Filter; 2],
    roll: [Filter; 2],
    bass: Coeffs,
    treble: Coeffs,
    previous: Frame,
    oversampled: Frame,
    dc: Frame,
    dc_cut: f32,
    drive: f32,
    makeup: f32,
    phase: f64,
}

impl Tape {
    pub fn new(sr: f32) -> Self {
        Self {
            lines: std::array::from_fn(|_| Line::new((sr * 0.003).ceil() as usize + 2)),
            head: [Filter::default(); 2],
            roll: [Filter::default(); 2],
            bass: Coeffs::new(86., 0.86, sr),
            treble: Coeffs::default(),
            previous: SILENCE,
            oversampled: SILENCE,
            dc: SILENCE,
            dc_cut: coefficient(1. / (18. * PI), sr),
            drive: 1.,
            makeup: 1.,
            phase: 0.,
        }
    }

    pub fn reset(&mut self) {
        self.lines.iter_mut().for_each(Line::reset);
        self.head = [Filter::default(); 2];
        self.roll = [Filter::default(); 2];
        self.previous = SILENCE;
        self.oversampled = SILENCE;
        self.dc = SILENCE;
        self.phase = 0.;
    }

    pub fn process(&mut self, input: Frame, p: Params, sr: f32, update: bool) -> Frame {
        if update {
            self.drive = 10f32.powf(0.9 * p.amount);
            self.makeup = self.drive.powf(-0.75);
            self.treble = Coeffs::new(4000. * (p.tone * 2.).exp2(), SQRT_2, sr);
        }
        let phase = self.phase as f32;
        self.phase = (self.phase + 0.31 / sr as f64).fract();
        let flutter =
            0.70 * sine(phase) + 0.23 * sine(3. * phase + 0.19) + 0.07 * sine(17. * phase);
        let lag = (0.5 + 0.5 * flutter) * sr * 0.003 * p.time;
        let bias = p.amount * 0.14;
        let offset = saturate(bias);
        std::array::from_fn(|i| {
            let bump = self.head[i].process(input[i], self.bass)[1];
            let driven = self.drive * (input[i] + 0.13 * bump);
            let midpoint = saturate(0.5 * (driven + self.previous[i]) + bias) - offset;
            let current = saturate(driven + bias) - offset;
            let y = (self.oversampled[i] + 2. * midpoint + current) * 0.25 * self.makeup;
            self.oversampled[i] = current;
            self.previous[i] = driven;
            self.dc[i] = clean(mix(self.dc[i], y, self.dc_cut));
            let rolled = self.roll[i].process(y - self.dc[i], self.treble)[0];
            self.lines[i].write(rolled);
            self.lines[i].read(lag + 1.)
        })
    }
}

pub(super) struct Motion {
    level: Frame,
    smooth: f32,
    cycle: f64,
    first: bool,
    floor: f32,
}

impl Motion {
    pub fn new(sr: f32) -> Self {
        Self {
            level: SILENCE,
            smooth: coefficient(0.0006, sr),
            cycle: 1.,
            first: true,
            floor: 1.,
        }
    }

    pub fn reset(&mut self) {
        self.first = true;
    }

    fn apply(&mut self, input: Frame, gain: Frame) -> Frame {
        if self.first {
            self.first = false;
            self.level = gain;
        } else {
            self.level = blend(self.level, gain, self.smooth);
        }
        [input[0] * self.level[0], input[1] * self.level[1]]
    }

    pub fn pump(&mut self, input: Frame, p: Params, beat: f64, update: bool) -> Frame {
        if update {
            self.cycle = (2f64).powi((4. * p.time).round() as i32 - 2);
            self.floor = 10f32.powf(-1.2 * p.amount);
        }
        let phase = (beat / self.cycle).rem_euclid(1.) as f32;
        let x = (phase / 0.86).min(1.);
        let release = mix(x, 1. - (1. - x).powi(4), p.tone);
        let down = ((1. - phase) / 0.02).min(1.);
        let value = release * down * down * (3. - 2. * down);
        self.apply(input, [mix(self.floor, 1., value); 2])
    }

    pub fn pan(&mut self, input: Frame, p: Params, beat: f64, update: bool) -> Frame {
        if update {
            self.cycle = (2f64).powi((6. * p.time).round() as i32 - 2);
        }
        let lfo = sine((beat / self.cycle).fract() as f32);
        let pan = (p.amount * mix(lfo, saturate(lfo * 5.), p.tone)).clamp(-1., 1.);
        self.apply(input, [(1. - pan).sqrt(), (1. + pan).sqrt()])
    }
}

#[derive(Default)]
pub(super) struct Phaser {
    state: [[f32; 6]; 2],
    coefficients: [[f32; 6]; 2],
    feedback: Frame,
    phase: f64,
    step: f64,
}

impl Phaser {
    pub fn process(&mut self, input: Frame, p: Params, sr: f32, update: bool) -> Frame {
        if update {
            self.step = 0.05 * (6. * p.time).exp2() as f64 / sr as f64;
            for (i, coefficients) in self.coefficients.iter_mut().enumerate() {
                let sweep = 1.78 * sine(self.phase as f32 + 0.16 * i as f32);
                let hz = 100. * (p.tone * 5. + sweep).exp2();
                let g = (PI * (hz / sr).min(0.43)).tan();
                *coefficients = [0.57, 0.74, 0.92, 1.1, 1.37, 1.76].map(|ratio| {
                    let w = ratio * g;
                    (w - 1.) / (w + 1.)
                });
            }
        }
        self.phase = (self.phase + self.step).fract();
        let feedback = p.amount * 0.8;
        std::array::from_fn(|i| {
            let mut out = input[i] + feedback * saturate(self.feedback[i]);
            for (state, a) in self.state[i].iter_mut().zip(self.coefficients[i]) {
                let y = a * out + *state;
                *state = clean(out - a * y);
                out = y;
            }
            self.feedback[i] = clean(out);
            out * (1. - 0.38 * feedback)
        })
    }
}
