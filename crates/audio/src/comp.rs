use crate::{
    MediaWriter,
    dsp::Frame,
    stream::{Primed, Reader},
};
use anyhow::{Context, Result, ensure};
use cadence_core::{AudioRegion, Clip, Project, Sample, TakeLane, TakeStack};
use std::{collections::HashMap, path::Path, sync::Arc};

#[cfg(test)]
mod tests;

#[derive(PartialEq)]
struct Voice {
    media: usize,
    lo: usize,
    hi: usize,
    rate: f64,
    stride: f64,
}

impl Voice {
    fn new(p: &Project, media: usize, a: AudioRegion, seconds: f64, rate: f64) -> Self {
        let sr = p.media[media].sample.sample_rate as f64;
        let frames = p.media[media].sample.frame_count();
        let lo = ((a.offset * sr).round() as usize).min(frames.saturating_sub(1));
        let hi = (((a.offset + seconds * a.speed) * sr).round() as usize)
            .min(frames)
            .max(lo + 1);
        Self {
            media,
            lo,
            hi,
            rate: sr * a.speed,
            stride: sr * a.speed / rate,
        }
    }

    fn position(&self, a: AudioRegion, t: f64) -> f64 {
        let last = (self.hi - self.lo - 1) as f64;
        let pos = (self.rate * t).clamp(0., last);
        if a.reverse { last - pos } else { pos }
    }

    fn frame(&self, p: &Project, reader: &mut Reader, a: AudioRegion, t: f64, gain: f32) -> Frame {
        reader
            .interpolate(
                &p.media[self.media].sample,
                self.lo..self.hi,
                self.position(a, t),
                self.stride,
                gain,
            )
            .unwrap_or_default()
    }
}

#[derive(PartialEq)]
pub(crate) struct Comp {
    stack: Arc<TakeStack>,
    voices: Vec<Voice>,
    speed: f64,
}

impl Comp {
    pub fn new(p: &Project, c: &Clip, ids: &HashMap<u64, usize>, sr: f64) -> Option<Self> {
        let stack = c.takes.as_ref()?.clone();
        if stack.picks.is_empty() {
            return None;
        }
        let speed = c.audio?.speed;
        let voices = stack
            .lanes
            .iter()
            .map(|l| {
                Voice::new(
                    p,
                    ids[&l.audio.source],
                    l.audio,
                    l.seconds,
                    sr * l.scale.abs() / speed,
                )
            })
            .collect();
        Some(Self {
            stack,
            voices,
            speed,
        })
    }

    pub fn prime(&self, p: &Project, x: f64, reverse: bool, reader: &mut Reader) -> Primed {
        let horizon = self.speed * 0.12;
        let pad = self.stack.blend * 0.5;
        let (lo, hi) = if reverse {
            (x - horizon - pad, x + pad)
        } else {
            (x - pad, x + horizon + pad)
        };
        let picks = &self.stack.picks;
        let mut ready = Primed::READY;
        let first = picks.partition_point(|pick| pick.to < lo);
        for pick in &picks[first..] {
            if pick.from > hi {
                break;
            }
            let i = pick.lane - 1;
            let l = &self.stack.lanes[i];
            let v = &self.voices[i];
            let sample = &p.media[v.media].sample;
            let at = x.clamp(pick.from - pad, pick.to + pad);
            let pos = v.lo + v.position(l.audio, l.elapsed(at)) as usize;
            let backwards = l.audio.reverse ^ reverse ^ (l.scale < 0.);
            let primed = reader.prime(sample, pos, backwards);
            ready &= if at == x { primed } else { primed.later() };
        }
        ready
    }

    pub fn mix(
        &self,
        p: &Project,
        reader: &mut Reader,
        x: f64,
        gain: f32,
        lead: impl FnOnce(&mut Reader) -> Frame,
    ) -> Frame {
        let mut out = [0.; 2];
        let mut original = 0.;
        for (lane, w) in self.stack.weights(x) {
            if w <= 0. {
                continue;
            }
            if lane == 0 {
                original = w;
                continue;
            }
            let l: &TakeLane = &self.stack.lanes[lane - 1];
            let t = l.elapsed(x);
            let scale = l.audio.gain_at(t, l.seconds - t);
            let frame = self.voices[lane - 1].frame(p, reader, l.audio, t, gain * scale * w);
            out[0] += frame[0];
            out[1] += frame[1];
        }
        if original > 0. {
            let a = lead(reader);
            out[0] += a[0] * original;
            out[1] += a[1] * original;
        }
        out
    }
}

pub fn print_comp(root: &Path, p: &Project, id: u64, name: String) -> Result<Arc<Sample>> {
    p.validate()?;
    let c = p.clip(id).context("No such clip")?.1;
    let a = c.audio.context("Choose an audio comp")?;
    let seconds = p.duration(c.start, c.length);
    let rate = p.sample(a.source).unwrap().sample_rate.max(48000);
    let sr = f64::from(rate);
    let count = (seconds * sr).ceil() as usize;
    ensure!(
        count <= cadence_core::WAV_FRAMES,
        "The print exceeds the WAV limit"
    );
    let ids = p
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect::<HashMap<_, _>>();
    let lead = Voice::new(p, ids[&a.source], a, seconds, sr);
    ensure!(c.takes.is_some(), "Choose a clip with takes");
    let comp = Comp::new(p, c, &ids, sr);
    p.require_audio()?;
    let mut reader = Reader::new(
        true,
        crate::stream::Cache::new(2 * cadence_core::STREAM_ROLLING),
    );
    let mut writer = MediaWriter::new(root, rate)?;
    let mut block = [[0.; 2]; 2048];
    for start in (0..count).step_by(block.len()) {
        let n = block.len().min(count - start);
        for (i, dst) in block[..n].iter_mut().enumerate() {
            let t = (start + i) as f64 / sr;
            let gain = a.gain_at(t, seconds - t);
            let x = a.offset + if a.reverse { seconds - t } else { t } * a.speed;
            let original = |r: &mut Reader| lead.frame(p, r, a, t, gain);
            *dst = match &comp {
                Some(mix) => mix.mix(p, &mut reader, x, gain, original),
                None => original(&mut reader),
            };
        }
        reader.check()?;
        writer.write(&block[..n])?;
    }
    writer.finish(
        name,
        cadence_core::MAX_SAMPLE_FRAMES.saturating_sub(p.sample_frames()),
    )
}
