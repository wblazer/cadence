use std::f32::consts::PI;

pub type Frame = [f32; 2];
pub const SILENCE: Frame = [0.0; 2];

#[inline]
pub fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
pub fn clean(v: f32) -> f32 {
    if v.abs() > 1e-17 { v } else { 0.0 }
}

#[inline]
pub fn mix(a: f32, b: f32, w: f32) -> f32 {
    a + (b - a) * w
}

#[inline]
pub fn blend(a: Frame, b: Frame, w: f32) -> Frame {
    [mix(a[0], b[0], w), mix(a[1], b[1], w)]
}

#[inline]
pub fn add(bus: &mut Frame, signal: Frame, gain: f32) {
    bus[0] += signal[0] * gain;
    bus[1] += signal[1] * gain;
}

#[inline]
pub fn peak(v: Frame) -> f32 {
    v[0].abs().max(v[1].abs())
}

#[inline]
pub fn pitch_ratio(semitones: f32) -> f32 {
    (semitones * (1.0 / 12.0)).exp2()
}

#[inline]
pub fn note_hz(note: f32) -> f32 {
    440.0 * pitch_ratio(note - 69.0)
}

#[inline]
pub fn coefficient(seconds: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (seconds * sr)).exp()
}

#[inline]
pub fn wrap(x: f32) -> f32 {
    x - x.floor()
}

#[inline]
pub fn sine(phase: f32) -> f32 {
    let x = (0.25 - (wrap(phase + 0.25) - 0.5).abs()) * (2.0 * PI);
    let z = x * x;
    x * (1.0
        + z * (-0.16666667
            + z * (0.008333331 + z * (-0.000198409 + z * (2.7526e-6 - z * 2.388e-8)))))
}

#[inline]
fn blep(t: f32, step: f32) -> f32 {
    if t < step {
        let x = t / step - 1.0;
        -x * x
    } else if t > 1.0 - step {
        let x = (t - 1.0) / step + 1.0;
        x * x
    } else {
        0.0
    }
}

#[inline]
pub fn saw(phase: f32, step: f32) -> f32 {
    2.0 * phase - 1.0 - blep(phase, step)
}

#[inline]
pub fn pulse(phase: f32, step: f32, duty: f32) -> f32 {
    let square = if phase < duty { 2.0 } else { 0.0 };
    square - 2.0 * duty + blep(phase, step) - blep(wrap(phase - duty), step)
}

#[inline]
pub fn triangle(phase: f32) -> f32 {
    1.0 - 4.0 * (phase - 0.5).abs()
}

#[inline]
pub fn saturate(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    let z = x * x;
    x * (27.0 + z) / (27.0 + 9.0 * z)
}

#[derive(Clone, Copy)]
pub struct Noise(pub u32);

impl Noise {
    pub fn sample(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as i32 as f32) * (1.0 / 2147483648.0)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Filter {
    ic1: f32,
    ic2: f32,
}

#[derive(Clone, Copy, Default)]
pub struct Coeffs {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl Coeffs {
    pub fn new(hz: f32, damping: f32, sr: f32) -> Self {
        let g = (PI * (hz / sr).clamp(0.0001, 0.455)).tan();
        let a1 = 1.0 / (1.0 + g * (g + damping));
        let a2 = g * a1;
        Self {
            a1,
            a2,
            a3: a2 * g,
            k: damping,
        }
    }
}

impl Filter {
    #[inline]
    pub fn process(&mut self, x: f32, c: Coeffs) -> [f32; 3] {
        let difference = x - self.ic2;
        let bp = c.a1 * self.ic1 + c.a2 * difference;
        let lp = self.ic2 + c.a2 * self.ic1 + c.a3 * difference;
        self.ic1 = clean(2.0 * bp - self.ic1);
        self.ic2 = clean(2.0 * lp - self.ic2);
        [lp, bp, x - c.k * bp - lp]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bipolar_oscillators_are_centered() {
        let mut sum = [0.0; 4];
        for i in 0..1000 {
            let p = i as f32 * 0.001;
            assert!((sine(p) - (p * 2.0 * PI).sin()).abs() < 2e-6);
            for (s, x) in
                sum.iter_mut()
                    .zip([sine(p), saw(p, 0.001), triangle(p), pulse(p, 0.001, 0.3)])
            {
                *s += x;
            }
        }
        assert!(sum.iter().all(|x| x.abs() < 0.01));
    }
}
