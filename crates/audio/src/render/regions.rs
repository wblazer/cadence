use super::Mix;
use crate::comp::Comp;
use crate::stream::{Primed, Reader};
use cadence_core::{AudioRegion, Project};
use std::collections::HashMap;

#[cfg(test)]
mod continuity;
#[cfg(test)]
mod scale;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Span {
    track: usize,
    comp: Option<usize>,
    pub(super) media: usize,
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
    pub(super) fn launch(
        project: &Project,
        track: usize,
        clip: &cadence_core::Clip,
        by_id: &HashMap<u64, usize>,
        sr: f32,
    ) -> Option<Self> {
        let source = clip.audio?;
        let media = *by_id.get(&source.source)?;
        let sample = &project.media[media].sample;
        let rate = f64::from(sample.sample_rate);
        let playback_rate = rate * source.speed;
        let lo = (source.offset * rate).round() as usize;
        let end = project.duration(clip.start, clip.length);
        let hi = ((source.offset + end * source.speed) * rate).round() as usize;
        (lo < hi && hi <= sample.frame_count() && !sample.missing()).then_some(Self {
            track,
            comp: None,
            media,
            source,
            lo,
            hi,
            playback_rate,
            seconds_per_beat: 1.,
            start: 0.,
            end,
            origin: 0.,
            continues: false,
            stride: playback_rate / f64::from(sr),
        })
    }

    pub(super) fn sound(
        &self,
        project: &Project,
        beat: f64,
        reader: &mut Reader,
        buses: &mut Mix,
        comps: &[Comp],
    ) {
        let sample = &project.media[self.media].sample;
        let elapsed = (beat - self.start).max(0.) * self.seconds_per_beat;
        let gain = self
            .source
            .gain_at(elapsed, (self.end - beat) * self.seconds_per_beat);
        let lead = |r: &mut Reader| {
            let position = self.position(beat);
            if self.source.print_end.is_some()
                && self.stride == 1.
                && (position - position.round()).abs() < 1e-6
            {
                r.aligned(sample, self.lo + position.round() as usize, gain)
            } else {
                r.interpolate(sample, self.lo..self.hi, position, self.stride, gain)
            }
        };
        if let Some(i) = self.comp {
            let frame = comps[i].mix(project, reader, self.coordinate(beat), gain, |r| {
                lead(r).unwrap_or_default()
            });
            buses.add(self.track, frame);
        } else if let Some(frame) = lead(reader) {
            buses.add(self.track, frame);
        }
    }

    fn position(&self, beat: f64) -> f64 {
        let elapsed = (beat - self.origin).max(0.) * self.seconds_per_beat;
        let last = (self.hi - self.lo - 1) as f64;
        let pos = (elapsed * self.playback_rate).min(last);
        if self.source.reverse { last - pos } else { pos }
    }

    fn coordinate(&self, beat: f64) -> f64 {
        let distance = if self.source.reverse {
            self.end - beat
        } else {
            beat - self.start
        };
        self.source.offset + distance * self.seconds_per_beat * self.source.speed
    }

    pub(super) fn prime(
        &self,
        project: &Project,
        beat: f64,
        reader: &mut Reader,
        comps: &[Comp],
    ) -> Primed {
        let mut ready = reader.prime(
            &project.media[self.media].sample,
            self.lo + self.position(beat) as usize,
            self.source.reverse,
        );
        if let Some(i) = self.comp {
            ready &= comps[i].prime(project, self.coordinate(beat), self.source.reverse, reader);
        }
        ready
    }

    pub(super) fn ready(&self, project: &Project, reader: &mut Reader) -> Result<bool, ()> {
        reader.ready(
            &project.media[self.media].sample,
            self.lo + self.position(0.) as usize,
            self.source.reverse,
        )
    }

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
    comps: Vec<Comp>,
    spans: Vec<Span>,
    endings: Vec<Span>,
    tail: Option<(f64, u64)>,
    active: Vec<usize>,
    next: usize,
    streaming: bool,
    loop_start: f64,
    loop_end: f64,
    loop_entry: Vec<usize>,
    loop_keys: Vec<(usize, usize)>,
    keys: Vec<(usize, usize)>,
}

fn simultaneous(spans: &[Span], sr: f32) -> usize {
    let mut ends: Vec<_> = spans
        .iter()
        .map(|s| {
            if s.continues {
                s.end + 1. / (sr as f64 * s.seconds_per_beat)
            } else {
                s.end
            }
        })
        .collect();
    ends.sort_unstable_by(f64::total_cmp);
    let mut peak = 0;
    let mut ended = 0;
    for (i, span) in spans.iter().enumerate() {
        while ended < i && ends[ended] <= span.start {
            ended += 1;
        }
        peak = peak.max(i + 1 - ended);
    }
    peak
}

impl Regions {
    pub fn new(project: &Project, sr: f32, score: &super::Score, mix: &Mix, ahead: f64) -> Self {
        let mut spans = Vec::new();
        let mut comps = Vec::new();
        let mut endings = Vec::new();
        let fixed = project.conductor.tempos().is_empty();
        let position = |beat| {
            if fixed {
                beat
            } else {
                project.seconds_at(beat)
            }
        };
        let loop_start = position(project.loop_start);
        let loop_end = position(project.loop_end);
        let loop_ahead = loop_start
            + if fixed {
                ahead * project.bpm / 60.
            } else {
                ahead
            };
        if !project.media.is_empty() {
            let by_id: HashMap<_, _> = project
                .media
                .iter()
                .enumerate()
                .map(|(i, m)| (m.id, i))
                .collect();
            let seconds_per_beat = if fixed { 60. / project.bpm } else { 1. };
            for (track, t) in project.tracks.iter().enumerate() {
                if mix.parked(track) {
                    continue;
                }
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
                    if lo >= hi || hi > sample.frame_count() {
                        continue;
                    }
                    let span = Span {
                        track,
                        comp: Comp::new(project, c, &by_id, sr as f64).map(|comp| {
                            comps.push(comp);
                            comps.len() - 1
                        }),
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
                    };
                    if span.comp.is_none()
                        && source.print_end == Some(hi as u32)
                        && hi < sample.frame_count()
                        && (c.start + c.length - project.length).abs() < 1e-8
                        && !source.reverse
                        && source.speed == 1.
                        && source.fade_out == 0.
                    {
                        endings.push(span);
                    }
                    spans.push(span);
                }
            }
            spans.sort_by(|a, b| a.start.total_cmp(&b.start));
            join_interpolation_windows(&mut spans);
        }
        let mut loop_keys = Vec::new();
        if project.looping {
            let start = project.loop_start;
            let held = score.events[..score.cursor(start)]
                .iter()
                .rev()
                .take_while(|e| e.last_off > start)
                .filter(|e| e.hit.off > start)
                .take(super::BASE_VOICES);
            for event in held {
                let track = event.hit.track;
                let patch = &project.tracks[track].patch;
                let Some(sample) = patch.sample.as_ref().filter(|s| s.disk.is_some()) else {
                    continue;
                };
                let offset = (patch.sample_start as f64 * sample.frame_count() as f64) as usize;
                let pitch = event.hit.pitch as i16;
                for (kind, key) in [
                    (Some(patch.instrument), pitch),
                    (patch.layer, pitch + patch.layer_semitones as i16),
                ] {
                    if kind == Some(cadence_core::Instrument::Sampler) {
                        let ratio = crate::voice::sample_ratio(sample.sample_rate as f32, sr, key);
                        let position = event.elapsed(project, start) * sr as f64 * ratio;
                        loop_keys.push((track, offset.saturating_add(position as usize)));
                    }
                }
            }
        }
        Self {
            endings,
            tail: None,
            loop_start,
            loop_end,
            loop_keys,
            keys: project
                .tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    if mix.parked(i) {
                        return None;
                    }
                    let s = t.patch.sample.as_ref()?;
                    s.disk.as_ref()?;
                    Some((
                        i,
                        (t.patch.sample_start as f64 * s.frame_count() as f64) as usize,
                    ))
                })
                .take(super::BASE_VOICES)
                .collect(),
            loop_entry: spans
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    project.looping
                        && s.start <= loop_ahead
                        && s.start < loop_end
                        && s.end > loop_start
                })
                .map(|(i, _)| i)
                .collect(),
            streaming: project.sources().any(|s| s.disk.is_some()),
            active: Vec::with_capacity(simultaneous(&spans, sr)),
            comps,
            spans,
            next: 0,
        }
    }

    pub fn changed(&self, previous: &Self) -> bool {
        self.spans != previous.spans || self.comps != previous.comps
    }

    pub fn seek(&mut self, beat: f64) {
        self.stop_tail();
        self.active.clear();
        self.next = self.spans.partition_point(|s| s.start < beat);
        for (i, span) in self.spans[..self.next].iter().enumerate() {
            if span.end > beat {
                self.active.push(i);
            }
        }
    }

    pub fn preload_keys(&self, project: &Project, reader: &mut Reader) -> Primed {
        let mut ready = Primed::READY;
        for &(i, start) in &self.keys {
            if let Some(sample) = &project.tracks[i].patch.sample {
                ready &= reader.prime(sample, start, false).later();
            }
        }
        ready
    }

    pub fn prime(&self, project: &Project, beat: f64, ahead: f64, reader: &mut Reader) -> Primed {
        if !self.streaming {
            return Primed::READY;
        }
        let mut ready = Primed::READY;
        for &i in &self.active {
            ready &= self.spans[i].prime(project, beat, reader, &self.comps);
        }
        let approaching_loop =
            project.looping && beat < self.loop_end && beat + ahead >= self.loop_end;
        if approaching_loop {
            for &i in &self.loop_entry {
                let span = &self.spans[i];
                ready &= span
                    .prime(
                        project,
                        self.loop_start.max(span.start),
                        reader,
                        &self.comps,
                    )
                    .later();
            }
            for &(track, at) in &self.loop_keys {
                if let Some(sample) = &project.tracks[track].patch.sample {
                    ready &= reader.prime(sample, at, false).later();
                }
            }
            ready &= self.preload_keys(project, reader);
        }
        for span in &self.spans[self.next..] {
            if span.start > beat + ahead || (approaching_loop && span.start >= self.loop_end) {
                break;
            }
            let primed = span.prime(project, span.start, reader, &self.comps);
            ready &= if span.start <= beat + ahead / 64. {
                primed
            } else {
                primed.later()
            };
        }
        ready
    }

    pub fn start_tail(&mut self, at: f64) {
        self.tail = (!self.endings.is_empty()).then_some((at, 0));
    }

    pub fn stop_tail(&mut self) {
        self.tail = None;
    }

    pub fn ringing(&self) -> bool {
        self.tail.is_some()
    }

    pub fn mix_tail(&mut self, project: &Project, reader: &mut Reader, buses: &mut Mix) {
        let Some((at, n)) = self.tail else { return };
        self.tail = None;
        for span in &self.endings {
            let sample = &project.media[span.media].sample;
            let offset = (at - span.start).max(0.) * span.seconds_per_beat * span.playback_rate;
            let position = span.lo as f64 + offset.round() + n as f64 * span.stride;
            if position >= sample.frame_count() as f64 {
                continue;
            }
            self.tail = Some((at, n + 1));
            if n.is_multiple_of(64) {
                reader.prime(sample, position as usize, false);
            }
            let frame = if span.stride == 1. {
                reader.aligned(sample, position as usize, span.source.gain)
            } else {
                reader.interpolate(
                    sample,
                    0..sample.frame_count(),
                    position,
                    span.stride,
                    span.source.gain,
                )
            };
            if let Some(frame) = frame {
                buses.add(span.track, frame);
            }
        }
    }

    pub fn mix(
        &mut self,
        project: &Project,
        beat: f64,
        until: f64,
        reader: &mut Reader,
        buses: &mut Mix,
    ) {
        let mut sound = |i: usize| {
            let span = &self.spans[i];
            if (if span.continues { beat } else { until }) >= span.end {
                return false;
            }
            if beat < span.start && span.origin < span.start {
                return true;
            }
            span.sound(project, beat, reader, buses, &self.comps);
            true
        };
        self.active.retain(|&i| sound(i));
        while self.next < self.spans.len() && self.spans[self.next].start <= until {
            if sound(self.next) {
                self.active.push(self.next);
            }
            self.next += 1;
        }
    }
}
