use super::{Region, main};
use cadence_core::{Clip, Project, Sample};
use rune::{Color, Shape};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Weak},
};

#[derive(Clone, Copy, Default)]
struct Peak {
    lo: [f32; 2],
    hi: [f32; 2],
}

impl Peak {
    fn add(&mut self, frame: [f32; 2]) {
        for (i, value) in frame.into_iter().enumerate() {
            self.lo[i] = self.lo[i].min(value);
            self.hi[i] = self.hi[i].max(value);
        }
    }

    fn merge(&mut self, other: Self) {
        self.add(other.lo);
        self.add(other.hi);
    }

    fn height(self) -> f32 {
        self.hi[0].max(self.hi[1]).max(-self.lo[0]).max(-self.lo[1])
    }
}

const BLOCK: usize = 64;

struct Cache {
    sample: Weak<Sample>,
    blocks: Vec<Peak>,
    large: Vec<Peak>,
    scale: f32,
}

impl Cache {
    fn new(sample: &Arc<Sample>) -> Self {
        let mut all = Peak::default();
        if sample.disk.is_some() {
            let peak = sample.peaks(0..sample.frame_count());
            return Self {
                sample: Arc::downgrade(sample),
                blocks: vec![],
                large: vec![],
                scale: (0.91 / peak.height().max(0.00001)).clamp(0.25, 4.),
            };
        }
        let blocks: Vec<_> = sample
            .frames
            .chunks(BLOCK)
            .map(|chunk| {
                let mut peak = Peak::default();
                for frame in chunk {
                    peak.add(*frame);
                }
                all.merge(peak);
                peak
            })
            .collect();
        let large = blocks
            .chunks(BLOCK)
            .map(|chunk| {
                let mut peak = Peak::default();
                for b in chunk {
                    peak.merge(*b);
                }
                peak
            })
            .collect();
        Self {
            sample: Arc::downgrade(sample),
            blocks,
            large,
            scale: (0.91 / all.height().max(0.00001)).clamp(0.25, 4.),
        }
    }

    fn read(&self, sample: &Sample, a: f64, b: f64) -> Peak {
        let len = sample.frame_count();
        let mut i = ((a.min(b) * len as f64).floor() as usize).min(len - 1);
        let end = ((a.max(b) * len as f64).ceil() as usize)
            .min(len)
            .max(i + 1);
        if sample.disk.is_some() {
            let p = sample.peaks(i..end);
            return Peak { lo: p.lo, hi: p.hi };
        }
        let mut peak = Peak::default();
        while i < end {
            if i.is_multiple_of(BLOCK * BLOCK) && i + BLOCK * BLOCK <= end {
                peak.merge(self.large[i / (BLOCK * BLOCK)]);
                i += BLOCK * BLOCK;
            } else if i.is_multiple_of(BLOCK) && i + BLOCK <= end {
                peak.merge(self.blocks[i / BLOCK]);
                i += BLOCK;
            } else {
                peak.add(sample.frames[i]);
                i += 1;
            }
        }
        peak
    }
}

thread_local! {
    static PEAKS: RefCell<Vec<Rc<Cache>>> = const {RefCell::new(Vec::new())};
}

fn cached<R>(sample: &Arc<Sample>, f: impl FnOnce(&Cache) -> R) -> R {
    let hit = PEAKS.with_borrow_mut(|items| {
        let key = Arc::as_ptr(sample);
        if let Some(cache) = items.iter().find(|c| c.sample.as_ptr() == key) {
            return cache.clone();
        }
        items.retain(|c| c.sample.strong_count() != 0);
        while items.len() > 63 || items.iter().map(|c| c.blocks.len()).sum::<usize>() > 600_000 {
            items.remove(0);
        }
        let item = Rc::new(Cache::new(sample));
        items.push(item.clone());
        item
    });
    f(&hit)
}

fn peak_reader<'a>(
    p: &'a Project,
    clip: &'a Clip,
    sample: &'a Sample,
    cache: &'a Cache,
) -> impl FnMut(f64, f64) -> (Peak, Option<Color>) + 'a {
    let mut last = None;
    move |a, b| {
        let raw = || (cache.read(sample, a, b), None);
        let Some(t) = &clip.takes else { return raw() };
        let (lo, hi) = (a * sample.seconds(), b * sample.seconds());
        let mix = t.weights((lo + hi) * 0.5);
        let mut combined = Peak::default();
        let mut tint = None;
        for (idx, weight) in mix {
            if weight == 0. {
                continue;
            }
            let (peak, gain) = if idx == 0 {
                (cache.read(sample, a, b), 1.)
            } else {
                let take = &t.lanes[idx - 1];
                let audio = take.audio;
                let media = match last {
                    Some((i, s)) if i == idx => s,
                    _ => {
                        let Some(s) = p.sample(audio.source) else {
                            return raw();
                        };
                        last = Some((idx, s));
                        s
                    }
                };
                let at = |x| {
                    let t = take.elapsed(x);
                    let frame = if audio.reverse { take.seconds - t } else { t };
                    (audio.offset + frame * audio.speed) / media.seconds()
                };
                let elapsed = take.elapsed((lo + hi) * 0.5);
                if weight >= 0.5 {
                    tint = Some(super::lane(((idx - 1) % 10) as u8));
                }
                (
                    cached(media, |c| c.read(media, at(lo), at(hi))),
                    audio.gain_at(elapsed, take.seconds - elapsed),
                )
            };
            for ch in 0..2 {
                combined.lo[ch] += peak.lo[ch] * weight * gain;
                combined.hi[ch] += peak.hi[ch] * weight * gain;
            }
        }
        (combined, tint)
    }
}

fn scale(r: Region, progress: f64) -> f32 {
    r.source
        .gain_at(progress * r.seconds, (1. - progress) * r.seconds)
}

pub(crate) fn take_strip(
    p: &Project,
    c: &Clip,
    lane: usize,
    range: [f64; 2],
    n: usize,
) -> Vec<f32> {
    let Ok(axis) = cadence_core::TakeAxis::new(p, c) else {
        return vec![];
    };
    let take = c.takes.as_ref().and_then(|s| s.lane(lane).ok());
    let (a, duration) = take.map_or((c.audio.unwrap(), p.duration(c.start, c.length)), |t| {
        (t.audio, t.seconds)
    });
    let Some(sample) = p.sample(a.source) else {
        return vec![];
    };
    cached(sample, |cache| {
        let at = |i| {
            let beat = range[0] + (range[1] - range[0]) * (i as f64 / n as f64);
            let elapsed = take.map_or_else(
                || p.seconds_between(c.start, beat),
                |t| t.elapsed(axis.source(p, beat)),
            );
            let offset = if a.reverse {
                duration - elapsed
            } else {
                elapsed
            };
            ((a.offset + a.speed * offset) / sample.seconds(), elapsed)
        };
        let mut start = at(0);
        (0..n)
            .map(|i| {
                let end = at(i + 1);
                let level = cache.read(sample, start.0, end.0).height()
                    * cache.scale
                    * a.gain_at(start.1, duration - start.1);
                start = end;
                level.min(1.)
            })
            .collect()
    })
}

pub(in crate::ui) fn take_shape(
    p: &Project,
    c: &Clip,
    lane: usize,
    range: [f64; 2],
    size: [f32; 2],
    color: Color,
) -> Shape {
    let [w, h] = size;
    let n = (w / 1.65).clamp(1., 2048.) as usize;
    let levels = take_strip(p, c, lane, range, n);
    levels
        .into_iter()
        .enumerate()
        .fold(Shape::new(), |shape, (i, level)| {
            let height = (h * level).max(0.8);
            shape.rect(
                [
                    w * (i as f32 / n as f32),
                    (h - height) * 0.5,
                    (w / n as f32 - 0.3).max(0.6),
                    height,
                ],
                color,
            )
        })
}

pub(crate) fn sample_strip(sample: &Arc<Sample>, n: usize) -> Vec<f32> {
    if sample.missing() || sample.frame_count() == 0 {
        return vec![];
    }
    let at = |i: usize| i as f64 / n as f64;
    cached(sample, |cache| {
        (0..n)
            .map(|i| cache.read(sample, at(i), at(i + 1)).height().min(1.))
            .collect()
    })
}

pub(crate) fn peak_strip(p: &Project, c: &Clip, n: usize) -> Vec<f32> {
    let Some(r) = Region::new(p, c) else {
        return vec![];
    };
    let Some(sample) = p.sample(r.source.source).filter(|s| !s.missing()) else {
        return vec![];
    };
    cached(sample, |cache| {
        let progress = |i: f64| p.duration(r.start, r.beats * i / n as f64) / r.seconds;
        let mut read = peak_reader(p, c, sample, cache);
        let at = |i: usize| {
            let t = r.lo + (r.hi - r.lo) * progress(i as f64);
            if r.source.reverse { 1. - t } else { t }
        };
        (0..n)
            .map(|i| {
                let (peak, _) = read(at(i), at(i + 1));
                (peak.height() * scale(r, progress(i as f64 + 0.5))).min(1.)
            })
            .collect()
    })
}

pub fn miniature(p: &Project, c: &Clip, w: f32, h: f32, color: Color) -> Shape {
    let Some(r) = Region::new(p, c) else {
        return Shape::new();
    };
    let Some(sample) = p.sample(r.source.source) else {
        return Shape::new();
    };
    cached(sample, |cache| {
        let n = (w / 1.7).floor().clamp(2., 1024.) as usize;
        let mut shape = Shape::new();
        let progress = |i: f64| p.duration(r.start, r.beats * i / n as f64) / r.seconds;
        let mut read = peak_reader(p, c, sample, cache);
        let at = |i: usize| {
            let t = r.lo + (r.hi - r.lo) * progress(i as f64);
            if r.source.reverse { 1. - t } else { t }
        };
        for i in 0..n {
            let (peak, tint) = read(at(i), at(i + 1));
            let gain = scale(r, progress(i as f64 + 0.5));
            let height = (h * (peak.height() * cache.scale * gain).min(1.)).max(0.85);
            shape = shape.rect(
                [
                    w * i as f32 / n as f32,
                    (h - height) * 0.5,
                    (w / n as f32 - 0.35).max(0.7),
                    height,
                ],
                tint.unwrap_or(color),
            );
        }
        shape
    })
}

pub(super) fn detail(
    p: &Project,
    sample: &Arc<Sample>,
    clip: &Clip,
    r: Region,
    [w, h]: [f32; 2],
    color: Color,
    focus: bool,
) -> Shape {
    cached(sample, |cache| {
        let [left, right, fade_in, fade_out] = r.handles(w, focus);
        let span = (right - left).max(0.001);
        let mut shape = Shape::new().rect([left, 0., span, h], color.alpha(0.058));
        for y in [h * 0.25, h * 0.75] {
            shape = shape.rect([0., y, w, 0.9], color.alpha(0.35));
        }
        shape = shape.rect([0., h * 0.5, w, 1.], main().alpha(0.08));
        let mut grid = 0.25;
        while grid * (span as f64) / r.beats < 18. {
            grid *= 2.;
        }
        let mut beat = (r.start / grid).ceil() * grid;
        while beat < r.start + r.beats {
            let x = left + span * (p.seconds_between(r.start, beat) / r.seconds) as f32;
            let strength = if p.measure(beat).start == beat {
                0.14
            } else {
                0.05
            };
            shape = shape.rect([x.round(), 0., 1., h], main().alpha(strength));
            beat += grid;
        }
        let n = (w / 1.45).ceil().clamp(2., 2048.) as usize;
        let mut read = peak_reader(p, clip, sample, cache);
        let at = |i: usize| {
            let t = i as f64 / n as f64;
            let t = if focus { r.lo + (r.hi - r.lo) * t } else { t };
            if r.source.reverse { 1. - t } else { t }
        };
        for i in 0..n {
            let (peak, tint) = read(at(i), at(i + 1));
            let color = tint.unwrap_or(color);
            let x = w * i as f32 / n as f32;
            let progress = ((x + 0.5 - left) / span) as f64;
            let gain = if (0. ..=1.).contains(&progress) {
                scale(r, progress)
            } else {
                1.
            };
            let amp = cache.scale * gain;
            for ch in 0..2 {
                let origin = h * (0.25 + ch as f32 * 0.5);
                let top = origin - h * 0.216 * (peak.hi[ch] * amp).min(1.);
                let bottom = origin - h * 0.216 * (peak.lo[ch] * amp).max(-1.);
                let tint = if ch == 0 {
                    color
                } else {
                    color.mix(main(), 0.18)
                };
                shape = shape.rect(
                    [
                        x,
                        top,
                        (w / n as f32 - 0.22).max(0.7),
                        (bottom - top).max(0.7),
                    ],
                    tint,
                );
            }
        }
        for (active, x, dot, [lo, hi]) in [
            (r.source.fade_in > 0., left, fade_in, r.source.fade_in_range),
            (
                r.source.fade_out > 0.,
                right,
                fade_out,
                r.source.fade_out_range,
            ),
        ] {
            if active {
                let y = |level: f64| h - 4. - level as f32 * (h - 14.);
                shape = shape.stroke(vec![[x, y(lo)], [dot, y(hi)]], 1.5, main().alpha(0.87));
                if hi < 1. {
                    shape = shape.stroke(vec![[dot, y(hi)], [dot, 10.]], 1., main().alpha(0.45));
                }
            }
        }
        shape
    })
}
