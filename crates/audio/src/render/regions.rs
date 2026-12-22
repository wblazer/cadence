use crate::{
    dsp::{Frame, add},
    voice::interpolate,
};
use cadence_core::{AudioRegion, MAX_TRACKS, Project};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
struct Span {
    track: usize,
    media: usize,
    start: f64,
    end: f64,
    source: AudioRegion,
    lo: usize,
    hi: usize,
    stride: f64,
    playback_rate: f64,
    seconds_per_beat: f64,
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
            let seconds_per_beat = 60. / project.bpm;
            for (track, t) in project.tracks.iter().take(MAX_TRACKS).enumerate() {
                for c in t.clips.iter().filter(|c| !c.muted) {
                    let Some(source) = c.audio else { continue };
                    let Some(&media) = by_id.get(&source.source) else {
                        continue;
                    };
                    let sample = &project.media[media].sample;
                    let rate = f64::from(sample.sample_rate);
                    let playback_rate = rate * source.speed;
                    let lo = (source.offset * rate).round() as usize;
                    let hi = (source.end(c.length, project.bpm) * rate).round() as usize;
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
                        start: c.start,
                        end: c.start + c.length,
                        stride: playback_rate / f64::from(sr),
                    });
                }
            }
            spans.sort_by(|a, b| a.start.total_cmp(&b.start));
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

    pub fn mix(
        &mut self,
        project: &Project,
        beat: f64,
        until: f64,
        buses: &mut [Frame; MAX_TRACKS],
    ) {
        while self.next < self.spans.len() && self.spans[self.next].start <= until {
            self.active.push(self.next);
            self.next += 1;
        }
        self.active.retain(|&i| {
            let span = self.spans[i];
            if until >= span.end {
                return false;
            }
            let a = span.source;
            let frames = &project.media[span.media].sample.frames[span.lo..span.hi];
            let elapsed = (beat - span.start).max(0.) * span.seconds_per_beat;
            let last = (frames.len() - 1) as f64;
            let position = (elapsed * span.playback_rate).min(last);
            let position = if a.reverse { last - position } else { position };
            let mut gain = a.gain;
            if a.fade_in > 0. {
                gain *= (elapsed / a.fade_in).min(1.) as f32;
            }
            if a.fade_out > 0. {
                gain *= ((span.end - beat) * span.seconds_per_beat / a.fade_out).min(1.) as f32;
            }
            if let Some(frame) = interpolate(frames, position, span.stride, gain) {
                add(&mut buses[span.track], frame, 1.);
            }
            true
        });
    }
}
