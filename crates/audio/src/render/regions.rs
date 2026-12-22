use super::Mix;
use crate::voice::interpolate;
use cadence_core::{AudioRegion, Project};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
struct Span {
    track: usize,
    media: usize,
    start: f64,
    end: f64,
    origin: f64,
    continues: bool,
    source: AudioRegion,
    lo: usize,
    hi: usize,
    stride: f64,
    playback_rate: f64,
    seconds_per_beat: f64,
}

impl Span {
    fn follows(&self, prior: &Self) -> bool {
        if self.track != prior.track
            || self.media != prior.media
            || (prior.end - self.start).abs() > 1e-9
            || self.source.reverse != prior.source.reverse
            || self.source.speed != prior.source.speed
            || self.source.gain != prior.source.gain
        {
            return false;
        }
        let (low, high) = if self.source.reverse {
            (self, prior)
        } else {
            (prior, self)
        };
        let edge =
            low.source.offset + (low.end - low.start) * low.seconds_per_beat * low.source.speed;
        (edge - high.source.offset).abs() < 1e-10
    }
}

fn join_interpolation_windows(spans: &mut [Span]) {
    let mut tails: Vec<usize> = Vec::new();
    let mut joins = Vec::new();
    for i in 0..spans.len() {
        let start = spans[i].start;
        tails.retain(|&prev| spans[prev].end >= start - 1e-9);
        if let Some(pos) = tails
            .iter()
            .position(|&prev| spans[i].follows(&spans[prev]))
        {
            let prev = tails.swap_remove(pos);
            spans[prev].continues = true;
            spans[prev].end = start;
            spans[i].origin = spans[prev].origin;
            spans[i].lo = spans[i].lo.min(spans[prev].lo);
            spans[i].hi = spans[i].hi.max(spans[prev].hi);
            joins.push((prev, i));
        }
        tails.push(i);
    }
    for (prev, next) in joins.into_iter().rev() {
        spans[prev].lo = spans[next].lo;
        spans[prev].hi = spans[next].hi;
    }
}

pub(super) struct Regions {
    spans: Vec<Span>,
    active: Vec<usize>,
    next: usize,
}

impl Regions {
    pub fn new(project: &Project, sr: f32) -> Self {
        let mut spans = Vec::new();
        if !project.media.is_empty() {
            let by_id: HashMap<_, _> = project
                .media
                .iter()
                .enumerate()
                .map(|(i, m)| (m.id, i))
                .collect();
            let fixed = project.conductor.tempos().is_empty();
            let seconds_per_beat = if fixed { 60. / project.bpm } else { 1. };
            let position = |beat| {
                if fixed {
                    beat
                } else {
                    project.seconds_at(beat)
                }
            };
            for (track, t) in project.tracks.iter().enumerate() {
                for c in t.clips.iter().filter(|c| !c.muted) {
                    let Some(source) = c.audio else { continue };
                    let Some(&media) = by_id.get(&source.source) else {
                        continue;
                    };
                    let sample = &project.media[media].sample;
                    let rate = f64::from(sample.sample_rate);
                    let playback_rate = rate * source.speed;
                    let lo = (source.offset * rate).round() as usize;
                    let seconds = project.duration(c.start, c.length);
                    let hi = ((source.offset + seconds * source.speed) * rate).round() as usize;
                    if lo >= hi || hi > sample.frames.len() {
                        continue;
                    }
                    spans.push(Span {
                        track,
                        media,
                        source,
                        lo,
                        hi,
                        playback_rate,
                        seconds_per_beat,
                        start: position(c.start),
                        end: position(c.start + c.length),
                        origin: position(c.start),
                        continues: false,
                        stride: playback_rate / f64::from(sr),
                    });
                }
            }
            spans.sort_by(|a, b| a.start.total_cmp(&b.start));
            join_interpolation_windows(&mut spans);
        }
        Self {
            active: Vec::with_capacity(spans.len()),
            spans,
            next: 0,
        }
    }

    pub fn changed(&self, previous: &Self) -> bool {
        self.spans != previous.spans
    }

    pub fn seek(&mut self, beat: f64) {
        self.active.clear();
        self.next = self.spans.partition_point(|s| s.start < beat);
        for (i, span) in self.spans[..self.next].iter().enumerate() {
            if span.end > beat {
                self.active.push(i);
            }
        }
    }

    pub fn mix(&mut self, project: &Project, beat: f64, until: f64, buses: &mut Mix) {
        while self.next < self.spans.len() && self.spans[self.next].start <= until {
            self.active.push(self.next);
            self.next += 1;
        }
        self.active.retain(|&i| {
            let span = self.spans[i];
            if (if span.continues { beat } else { until }) >= span.end {
                return false;
            }
            if beat < span.start && span.origin < span.start {
                return true;
            }
            let a = span.source;
            let frames = &project.media[span.media].sample.frames[span.lo..span.hi];
            let elapsed = (beat - span.start).max(0.) * span.seconds_per_beat;
            let last = (frames.len() - 1) as f64;
            let from_origin = (beat - span.origin).max(0.) * span.seconds_per_beat;
            let position = (from_origin * span.playback_rate).min(last);
            let position = if a.reverse { last - position } else { position };
            let gain = a.gain_at(elapsed, (span.end - beat) * span.seconds_per_beat);
            if let Some(frame) = interpolate(frames, position, span.stride, gain) {
                buses.add(span.track, frame);
            }
            true
        });
    }
}
