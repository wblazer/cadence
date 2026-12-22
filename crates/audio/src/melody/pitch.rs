use crate::{
    dsp::{finite, sine},
    voice::interpolate,
};
use anyhow::{Context, Result, ensure};
use cadence_core::{AudioRegion, Sample};

const RATE: usize = 12_000;
const HOP: usize = RATE / 100;
const WINDOW: usize = HOP * 5;
const MAX_LAG: usize = 192;
pub(super) const STEP: f64 = HOP as f64 / RATE as f64;

#[derive(Clone, Copy, Default)]
pub(super) struct Frame {
    pub pitch: f32,
    pub clarity: f32,
    pub level: f32,
}

pub(super) struct Signal {
    pub frames: Vec<Frame>,
    pub reference: f32,
}

pub(super) fn analyze(sample: &Sample, a: AudioRegion, seconds: f64) -> Result<Signal> {
    let rate = f64::from(sample.sample_rate);
    let lo = (a.offset * rate).round() as usize;
    let hi = ((a.offset + seconds * a.speed) * rate).round() as usize;
    ensure!(
        lo < hi && hi <= sample.frame_count(),
        "Trim inside the recording"
    );
    let stride = rate * a.speed / RATE as f64;
    ensure!(
        (0.16..=64.).contains(&stride),
        "Unsupported audio playback rate"
    );
    let filter = (stride > 1.).then(|| LowPass::new(stride));
    let len = (seconds * RATE as f64).round() as usize;
    let mut channels = [Vec::with_capacity(len), Vec::with_capacity(len)];
    let last = (hi - lo - 1) as f64;
    let mut window = Vec::new();
    let mut page = usize::MAX;
    let mut offset = 0;
    let mut dc = [0.; 2];
    for i in 0..len {
        let t = i as f64 / RATE as f64;
        let p = (i as f64 * stride).min(last);
        let gain = a.gain_at(t, seconds - t);
        let position = if a.reverse { last - p } else { p };
        let (data, position) = if sample.disk.is_some() {
            let current = position as usize / 16384;
            if current != page {
                page = current;
                offset = (page * 16384).saturating_sub(322);
                let end = ((page + 1) * 16384 + 322).min(hi - lo);
                window.resize(end - offset, [0.; 2]);
                sample.read_frames(lo + offset, &mut window)?;
            }
            (window.as_slice(), position - offset as f64)
        } else {
            (&sample.frames[lo..hi], position)
        };
        let frame = match &filter {
            Some(filter) => filter.read(data, position, gain),
            None => interpolate(data, position, stride, gain).context("Missing audio frames")?,
        };
        if i == 0 {
            dc = frame;
        }
        for ch in 0..2 {
            let x = frame[ch] - dc[ch];
            dc[ch] += 0.025 * x;
            channels[ch].push(x);
        }
    }

    let levels: Vec<_> = channels[0]
        .chunks(HOP)
        .zip(channels[1].chunks(HOP))
        .map(|(l, r)| [rms(l), rms(r)])
        .collect();
    let mut sorted: Vec<_> = levels.iter().map(|v| v[0].max(v[1])).collect();
    sorted.sort_unstable_by(f32::total_cmp);
    let peak = sorted[sorted.len() - 1];
    ensure!(
        peak >= 0.0005,
        "This clip is too quiet. Raise its gain or try a louder phrase"
    );
    let reference = sorted[sorted.len() * 95 / 100].max(peak * 0.12);
    let gate = (reference * 0.025).max(0.0002);
    let mut frames = Vec::with_capacity(levels.len());
    for (i, level) in levels.into_iter().enumerate() {
        let left = (i * HOP).saturating_sub(2 * HOP).min(len - WINDOW);
        let window = |ch: usize| &channels[ch][left..left + WINDOW];
        let loud = usize::from(level[1] > level[0]);
        let other = 1 - loud;
        let mut frame = Frame {
            level: level[loud],
            ..Default::default()
        };
        if frame.level >= gate {
            (frame.pitch, frame.clarity) = fundamental(window(loud));
            if level[other] >= gate.max(frame.level * 0.18) && window(loud) != window(other) {
                let (pitch, clarity) = fundamental(window(other));
                if frame.clarity > 0. && clarity > 0. && (pitch - frame.pitch).abs() > 0.85 {
                    frame.clarity = 0.;
                } else if clarity > frame.clarity {
                    frame.pitch = pitch;
                    frame.clarity = clarity;
                }
            }
        }
        frames.push(frame);
    }
    Ok(Signal { frames, reference })
}

struct LowPass {
    radius: usize,
    kernel: Vec<f32>,
}

impl LowPass {
    const PHASES: usize = 64;

    fn new(stride: f64) -> Self {
        let radius = (5. * stride).ceil() as usize;
        let mut kernel = Vec::with_capacity(2 * radius * (Self::PHASES + 1));
        for phase in 0..=Self::PHASES {
            for tap in 0..2 * radius {
                let x = tap as f64 + 1. - radius as f64 - phase as f64 / Self::PHASES as f64;
                let a = std::f64::consts::PI * x / radius as f64;
                let window = 0.42 + 0.5 * a.cos() + 0.08 * (2. * a).cos();
                let p = std::f64::consts::PI * x * 0.75 / stride;
                let sinc = if p == 0. { 1. } else { p.sin() / p };
                kernel.push((0.75 * sinc * window / stride) as f32);
            }
        }
        Self { radius, kernel }
    }

    fn read(&self, data: &[[f32; 2]], position: f64, gain: f32) -> [f32; 2] {
        let center = position as usize + 1;
        let phase = (position.fract() * Self::PHASES as f64).round() as usize;
        let width = 2 * self.radius;
        let taps = &self.kernel[phase * width..(phase + 1) * width];
        let source = &data[center.saturating_sub(self.radius)..];
        let mut value = [0.; 2];
        for (frame, &weight) in source
            .iter()
            .zip(&taps[self.radius.saturating_sub(center)..])
        {
            value[0] += weight * frame[0];
            value[1] += weight * frame[1];
        }
        value.map(|v| finite(v).clamp(-2., 2.) * gain)
    }
}

fn rms(x: &[f32]) -> f32 {
    (dot(x, x) / x.len() as f32).sqrt()
}

fn dot(x: &[f32], y: &[f32]) -> f32 {
    let (a, rem_a) = x.as_chunks::<8>();
    let (b, rem_b) = y.as_chunks::<8>();
    let mut sums = [0.; 8];
    for (a, b) in a.iter().zip(b) {
        for i in 0..8 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum::<f32>() + rem_a.iter().zip(rem_b).map(|(a, b)| a * b).sum::<f32>()
}

fn fundamental(x: &[f32]) -> (f32, f32) {
    let mut similarity = [0.; MAX_LAG + 2];
    let mut energy = 2. * dot(x, x);
    for (lag, value) in similarity.iter_mut().enumerate().skip(1) {
        let end = x.len() - lag;
        energy -= x[end] * x[end] + x[lag - 1] * x[lag - 1];
        *value = 2. * dot(&x[..end], &x[lag..]) / energy.max(1e-12);
    }
    let mut peaks = [(0., 0.); MAX_LAG / 2];
    let mut count = 0;
    let mut best = 0f32;
    for lag in 2..=MAX_LAG {
        let a = similarity[lag - 1];
        let b = similarity[lag];
        let c = similarity[lag + 1];
        if b > 0.5 && a < b && b >= c {
            let (offset, height) = if lag <= 12 && (a + c).abs() < 1.98 * b {
                let angle = ((a + c) / (2. * b)).acos();
                let side = (c - a) / (2. * angle.sin());
                (side.atan2(b) / angle, b.hypot(side))
            } else {
                let d = 0.5 * (a - c) / (a - 2. * b + c);
                (d, b + 0.25 * (c - a) * d)
            };
            let height = height.min(1.);
            peaks[count] = (lag as f32 + offset, height);
            best = best.max(height);
            count += 1;
        }
    }
    let Some(&(period, clarity)) = peaks[..count]
        .iter()
        .find(|(_, q)| *q >= (best * 0.94).max(0.71))
    else {
        return (0., 0.);
    };
    let frequency = RATE as f32 / period;
    if !(64.0..=2130.).contains(&frequency) {
        return (0., 0.);
    }
    let n = ((x.len() as f32 / period).floor() * period).round() as usize;
    let start = (x.len() - n) / 2;
    let cycles = &x[start..start + n];
    let scale = 2. / (n as f32 * dot(cycles, cycles)).max(1e-12);
    let partial = |h: f32| {
        let mut i = 0.;
        let mut q = 0.;
        for (j, &v) in cycles.iter().enumerate() {
            let phase = j as f32 * h / period;
            i += v * sine(phase);
            q += v * sine(phase + 0.25);
        }
        (i * i + q * q) * scale
    };
    let support = partial(1.);
    if support < 0.004 && !(partial(2.) > 0.025 && partial(3.) > 0.025 && partial(4.) > 0.025) {
        return (0., 0.);
    }
    let pitch = 69. + 12. * (frequency / 440.).log2();
    (pitch, clarity * (0.72 + (support * 2.).min(0.28)))
}
