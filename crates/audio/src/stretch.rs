use crate::{dsp::Frame, voice::interpolate};
use anyhow::{Result, ensure};
use cadence_stretch::Spectra;
use std::collections::VecDeque;

#[cfg(test)]
mod tests;

pub struct Stretch {
    pub rate: u32,
    pub input: usize,
    pub output: usize,
    pub semitones: f32,
    pub drums: bool,
}

impl Stretch {
    pub fn render(
        &self,
        position: impl Fn(f64) -> f64,
        mut read: impl FnMut(usize, &mut [Frame]) -> Result<()>,
        mut write: impl FnMut(&[Frame]) -> Result<()>,
        mut progress: impl FnMut(usize) -> Result<()>,
    ) -> Result<usize> {
        progress(0)?;
        let mut spectra = Spectra::new(self.rate, self.semitones, self.drums)?;
        ensure!(
            self.output > 0 && self.input > 0,
            "Cannot stretch an empty recording"
        );
        let mut attacks = Attacks::new(self);
        let mut channels = Channels::Undetermined;
        let mut input = vec![];
        let mut start = 0;
        let mut stream = Cache::default();
        let mut grains = Cache::default();
        let mut output = vec![[0.; 2]; self.rate as usize / 125];
        let mut cursor = 0;
        let mut buffered = Vec::with_capacity(16384);
        while cursor < self.output + spectra.delay {
            progress(cursor.saturating_sub(spectra.delay))?;
            let count = if start == 0 {
                0
            } else {
                output.len().min(self.output + spectra.delay - cursor)
            };
            let end = cursor + count;
            let normalized = end.min(self.output) as f64 / self.output as f64;
            let source = position(normalized);
            ensure!((0.0..=1.0).contains(&source), "Invalid stretch map");
            let head = (source * self.input as f64).round() as usize
                + spectra.ahead
                + end.saturating_sub(self.output);
            ensure!(
                head >= start && head - start <= 65536,
                "Stretch map moves too far or backwards"
            );
            input.resize(head - start, [0.; 2]);
            let valid = self.input.saturating_sub(start).min(input.len());
            if valid > 0 {
                let frames = stream.get(start, valid, self.input, &mut read)?;
                channels.observe(frames);
                input[..valid].copy_from_slice(frames);
                if self.drums {
                    attacks.scan(self, &position, start, frames);
                }
            }
            input[valid..].fill([0.; 2]);
            spectra.process(&input, &mut output[..count])?;
            start = head;
            let skip = spectra.delay.saturating_sub(cursor).min(count);
            let audible = &mut output[skip..count];
            if self.drums && !audible.is_empty() {
                attacks.blend(
                    self,
                    cursor + skip - spectra.delay,
                    audible,
                    &mut grains,
                    &mut read,
                )?;
            }
            if let Channels::Mono(main, ratio) = channels {
                for frame in &mut *audible {
                    frame[1 - main] = frame[main] * ratio;
                }
            }
            ensure!(
                audible.iter().flatten().all(|x| x.abs() <= 4.),
                "Stretch exceeded audio headroom"
            );
            buffered.extend_from_slice(audible);
            if buffered.len() >= 8192 || end == self.output + spectra.delay {
                write(&buffered)?;
                buffered.clear();
            }
            cursor = end;
        }
        progress(self.output)?;
        Ok(attacks.count)
    }
}

enum Channels {
    Undetermined,
    Mono(usize, f32),
    Stereo,
}

impl Channels {
    fn observe(&mut self, input: &[Frame]) {
        if matches!(self, Self::Undetermined)
            && let Some(pair) = input.iter().find(|f| f[0].abs().max(f[1].abs()) > 1e-7)
        {
            let main = usize::from(pair[1].abs() > pair[0].abs());
            *self = Self::Mono(main, pair[1 - main] / pair[main]);
        }
        if let Self::Mono(main, ratio) = *self
            && input
                .iter()
                .any(|f| (f[1 - main] - f[main] * ratio).abs() > 1e-7)
        {
            *self = Self::Stereo;
        }
    }
}

#[derive(Default)]
struct Cache {
    from: usize,
    frames: Vec<Frame>,
}

impl Cache {
    fn get(
        &mut self,
        from: usize,
        n: usize,
        total: usize,
        read: &mut impl FnMut(usize, &mut [Frame]) -> Result<()>,
    ) -> Result<&[Frame]> {
        if from < self.from || from + n > self.from + self.frames.len() {
            self.from = from;
            self.frames
                .resize((total - from).min(32768.max(n)), [0.; 2]);
            read(from, &mut self.frames)?;
        }
        let i = from - self.from;
        Ok(&self.frames[i..i + n])
    }
}

struct Hit {
    source: usize,
    at: usize,
}

struct Attacks {
    hits: VecDeque<Hit>,
    previous: Frame,
    floor: f32,
    rise: f32,
    decay: f32,
    next: usize,
    count: usize,
}

impl Attacks {
    fn new(spec: &Stretch) -> Self {
        Self {
            hits: VecDeque::new(),
            previous: [0.; 2],
            floor: 0.,
            rise: 1. - (-1. / (0.004 * spec.rate as f32)).exp(),
            decay: (-1. / (0.024 * spec.rate as f32)).exp(),
            next: 0,
            count: 0,
        }
    }

    fn scan(
        &mut self,
        spec: &Stretch,
        position: impl Fn(f64) -> f64,
        start: usize,
        input: &[Frame],
    ) {
        for (i, &frame) in input.iter().enumerate() {
            let strength = frame
                .iter()
                .zip(self.previous)
                .map(|(v, prev)| (v - prev).abs() + 0.15 * v.abs())
                .fold(0., f32::max);
            self.previous = frame;
            let index = start + i;
            if index >= self.next && strength > (self.floor * 2.6).max(0.003) {
                let x = index as f64 / spec.input as f64;
                let (mut lo, mut hi) = (0., 1.);
                for _ in 0..32 {
                    let mid = (lo + hi) * 0.5;
                    if position(mid) < x {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                self.hits.push_back(Hit {
                    source: index,
                    at: (hi * spec.output as f64).round() as usize,
                });
                self.next = index + spec.rate as usize / 72;
                self.count += 1;
            }
            if strength > self.floor {
                self.floor += (strength - self.floor) * self.rise;
            } else {
                self.floor *= self.decay;
            }
        }
    }

    fn blend(
        &mut self,
        spec: &Stretch,
        start: usize,
        output: &mut [Frame],
        grains: &mut Cache,
        read: &mut impl FnMut(usize, &mut [Frame]) -> Result<()>,
    ) -> Result<()> {
        let stride = 2f64.powf(spec.semitones as f64 / 12.);
        let pre = spec.rate as usize / 100;
        let post = (0.038 * spec.rate as f64 / stride.max(1.)).round() as usize;
        while self.hits.front().is_some_and(|h| h.at + post <= start) {
            self.hits.pop_front();
        }
        for (i, hit) in self.hits.iter().enumerate() {
            let first = hit.at.saturating_sub(pre).max(start);
            let mut end = (hit.at + post).min(start + output.len());
            if first >= end {
                continue;
            }
            let mut release = post;
            if let Some(next) = self.hits.get(i + 1) {
                release = release
                    .min(next.at - hit.at)
                    .min(((next.source - hit.source) as f64 / stride) as usize);
                end = end.min(hit.at + release);
            }
            if first >= end {
                continue;
            }
            let pos = |n: usize| hit.source as f64 + (n as f64 - hit.at as f64) * stride;
            let lo = (pos(first) as usize).saturating_sub(24);
            let hi = (pos(end).ceil() as usize + 25).min(spec.input);
            if lo >= hi {
                continue;
            }
            let data = grains.get(lo, hi - lo, spec.input, read)?;
            for t in first..end {
                let x = pos(t) - lo as f64;
                let direct = if x < 0. {
                    [0.; 2]
                } else {
                    interpolate(data, x, stride, 1.).unwrap_or_default()
                };
                let mix = if t < hit.at {
                    ((1. - (hit.at - t) as f32 / pre as f32) * 1.6).clamp(0., 1.)
                } else {
                    ((1. - (t - hit.at) as f32 / release as f32) * 2.2).clamp(0., 1.)
                };
                let mix = mix * mix * (3. - 2. * mix);
                let frame = &mut output[t - start];
                for c in 0..2 {
                    frame[c] += mix * (direct[c] - frame[c]);
                }
            }
        }
        Ok(())
    }
}
