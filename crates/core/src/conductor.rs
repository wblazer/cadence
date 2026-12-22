use crate::{Edit, MAX_BEATS, Project};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TempoPoint {
    pub beat: f64,
    pub bpm: f64,
    #[serde(default)]
    pub ramp: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeterPoint {
    pub beat: f64,
    pub numerator: u8,
    pub denominator: u8,
}

impl MeterPoint {
    pub fn pulse(self) -> f64 {
        4. / self.denominator as f64
    }

    pub fn width(self) -> f64 {
        self.pulse() * self.numerator as f64
    }
}

const COMMON: MeterPoint = MeterPoint {
    beat: 0.,
    numerator: 4,
    denominator: 4,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Measure {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    pub numerator: u8,
    pub denominator: u8,
}

impl Measure {
    pub fn pulse(self) -> f64 {
        4. / self.denominator as f64
    }

    pub fn stamp(self, beat: f64) -> String {
        let step = (((beat - self.start).max(0.) / self.pulse()) * 4. + 1e-7).floor() as usize;
        format!("{:02}.{}.{}", self.index + 1, step / 4 + 1, step % 4 + 1)
    }

    pub fn click_at_or_after(self, beat: f64) -> f64 {
        let pulse = self.pulse();
        (self.start + ((beat - self.start).max(0.) / pulse).ceil() * pulse).min(self.end)
    }
}

#[derive(Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct Events {
    tempos: Vec<TempoPoint>,
    meters: Vec<MeterPoint>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "Events")]
pub struct Conductor {
    tempos: Arc<[TempoPoint]>,
    meters: Arc<[MeterPoint]>,
    #[serde(skip)]
    since_first_tempo: Arc<[f64]>,
    #[serde(skip)]
    bars: Arc<[usize]>,
}

impl TryFrom<Events> for Conductor {
    type Error = anyhow::Error;

    fn try_from(events: Events) -> Result<Self> {
        Self::new(events.tempos, events.meters)
    }
}

impl Conductor {
    pub fn new(tempos: Vec<TempoPoint>, meters: Vec<MeterPoint>) -> Result<Self> {
        let mut seconds = Vec::with_capacity(tempos.len());
        let mut elapsed = 0.;
        let mut compensation = 0.;
        for (i, &point) in tempos.iter().enumerate() {
            ensure!(
                (30. ..=300.).contains(&point.bpm),
                "Tempo must be 30–300 BPM"
            );
            ensure!(
                point.beat > 0. && point.beat <= MAX_BEATS,
                "Use Tempo for beat zero; place later tempi inside the song"
            );
            if i > 0 {
                let prev = tempos[i - 1];
                ensure!(
                    point.beat > prev.beat,
                    "Tempo points must be ordered and unique"
                );
                let delta = segment_seconds(prev, Some(point), point.beat) - compensation;
                let sum = elapsed + delta;
                compensation = (sum - elapsed) - delta;
                elapsed = sum;
            }
            seconds.push(elapsed);
        }
        let mut bars = Vec::with_capacity(meters.len());
        let mut index = 0;
        let mut prev = COMMON;
        for (i, &point) in meters.iter().enumerate() {
            ensure!(
                point.numerator > 0 && point.denominator.is_power_of_two(),
                "Use a positive numerator and a power-of-two denominator"
            );
            ensure!(
                (0. ..=MAX_BEATS).contains(&point.beat) && (i == 0 || point.beat > prev.beat),
                "Meters must be ordered and unique at nonnegative beats"
            );
            let span = point.beat - prev.beat;
            let whole = (span / prev.width()).floor();
            index += whole as usize + usize::from(prev.beat + whole * prev.width() < point.beat);
            bars.push(index);
            prev = point;
        }
        Ok(Self {
            tempos: tempos.into(),
            meters: meters.into(),
            since_first_tempo: seconds.into(),
            bars: bars.into(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.tempos.is_empty() && self.meters.is_empty()
    }

    pub fn tempos(&self) -> &[TempoPoint] {
        &self.tempos
    }

    pub fn meters(&self) -> &[MeterPoint] {
        &self.meters
    }

    pub(crate) fn check_length(&self, length: f64) -> Result<()> {
        ensure!(
            self.tempos.last().is_none_or(|p| p.beat <= length)
                && self.meters.last().is_none_or(|p| p.beat <= length),
            "Tempo and meter changes must fit the song"
        );
        Ok(())
    }

    fn meter_before(&self, i: usize) -> (MeterPoint, usize) {
        if i == 0 {
            (COMMON, 0)
        } else {
            (self.meters[i - 1], self.bars[i - 1])
        }
    }
}

fn segment_seconds(from: TempoPoint, to: Option<TempoPoint>, beat: f64) -> f64 {
    let offset = beat - from.beat;
    if let Some(p) = to.filter(|p| p.ramp && from.bpm != p.bpm && offset > 0.) {
        let ratio = offset / (p.beat - from.beat) * ((p.bpm - from.bpm) / from.bpm);
        if ratio != 0. {
            return offset * 60. / from.bpm * (ratio.ln_1p() / ratio);
        }
    }
    offset * 60. / from.bpm
}

fn segment_beat(from: TempoPoint, to: Option<TempoPoint>, seconds: f64) -> f64 {
    let offset = seconds * from.bpm / 60.;
    if let Some(p) = to.filter(|p| p.ramp && from.bpm != p.bpm && seconds > 0.) {
        let exponent = (p.bpm - from.bpm) * seconds / (60. * (p.beat - from.beat));
        if exponent != 0. {
            return from.beat + offset * (exponent.exp_m1() / exponent);
        }
    }
    from.beat + offset
}

#[derive(Clone, Copy)]
struct Clock<'a> {
    map: &'a Conductor,
    bpm: f64,
}

impl Clock<'_> {
    fn first(self) -> TempoPoint {
        TempoPoint {
            beat: 0.,
            bpm: self.bpm,
            ramp: false,
        }
    }

    fn origin(self) -> f64 {
        let p = self.map.tempos[0];
        segment_seconds(self.first(), Some(p), p.beat)
    }

    fn seconds_at(self, beat: f64) -> f64 {
        let points = &self.map.tempos;
        if points.is_empty() {
            return beat * 60. / self.bpm;
        }
        let i = points.partition_point(|p| p.beat <= beat);
        if i == 0 {
            return segment_seconds(self.first(), Some(points[0]), beat);
        }
        self.origin()
            + self.map.since_first_tempo[i - 1]
            + segment_seconds(points[i - 1], points.get(i).copied(), beat)
    }

    fn beat_at(self, seconds: f64) -> f64 {
        let points = &self.map.tempos;
        if points.is_empty() {
            return seconds * self.bpm / 60.;
        }
        let origin = self.origin();
        let i = self
            .map
            .since_first_tempo
            .partition_point(|s| origin + s <= seconds);
        if i == 0 {
            return segment_beat(self.first(), Some(points[0]), seconds);
        }
        let delta = seconds - (origin + self.map.since_first_tempo[i - 1]);
        segment_beat(points[i - 1], points.get(i).copied(), delta)
    }

    fn duration(self, beat: f64, length: f64) -> f64 {
        if self.map.tempos.is_empty() {
            length * 60. / self.bpm
        } else {
            self.seconds_at(beat + length) - self.seconds_at(beat)
        }
    }

    fn span(self, beat: f64, seconds: f64) -> f64 {
        if self.map.tempos.is_empty() {
            seconds * self.bpm / 60.
        } else {
            self.beat_at(self.seconds_at(beat) + seconds) - beat
        }
    }
}

impl Project {
    fn clock(&self) -> Clock<'_> {
        Clock {
            map: &self.conductor,
            bpm: self.bpm,
        }
    }

    pub fn seconds_at(&self, beat: f64) -> f64 {
        self.clock().seconds_at(beat)
    }

    pub fn beat_at(&self, seconds: f64) -> f64 {
        self.clock().beat_at(seconds)
    }

    pub fn seconds_between(&self, start: f64, end: f64) -> f64 {
        if self.conductor.tempos.is_empty() {
            (end - start) * 60. / self.bpm
        } else {
            self.seconds_at(end) - self.seconds_at(start)
        }
    }

    pub fn duration(&self, start: f64, length: f64) -> f64 {
        self.clock().duration(start, length)
    }

    pub fn beat_span(&self, start: f64, seconds: f64) -> f64 {
        self.clock().span(start, seconds)
    }

    pub fn beat_after(&self, start: f64, seconds: f64) -> f64 {
        start + self.beat_span(start, seconds)
    }

    pub fn sample_at(&self, beat: f64, sample_rate: u32) -> u64 {
        (self.seconds_at(beat) * sample_rate as f64).round() as u64
    }

    pub fn beat_at_sample(&self, sample: u64, sample_rate: u32) -> f64 {
        self.beat_at(sample as f64 / sample_rate as f64)
    }

    pub fn bpm_at(&self, beat: f64) -> f64 {
        let points = self.conductor.tempos();
        let i = points.partition_point(|p| p.beat <= beat);
        let prev = if i == 0 {
            self.clock().first()
        } else {
            points[i - 1]
        };
        if let Some(p) = points.get(i).filter(|p| p.ramp && beat > prev.beat) {
            prev.bpm + (p.bpm - prev.bpm) * ((beat - prev.beat) / (p.beat - prev.beat))
        } else {
            prev.bpm
        }
    }

    pub fn measure(&self, beat: f64) -> Measure {
        let map = &self.conductor;
        let i = map.meters.partition_point(|p| p.beat <= beat);
        let (point, first) = map.meter_before(i);
        let width = point.width();
        let mut n = ((beat - point.beat) / width).floor() as usize;
        let boundary = |n: usize| point.beat + n as f64 * width;
        if n != 0 && boundary(n) > beat {
            n -= 1;
        } else if n < usize::MAX && boundary(n + 1) <= beat {
            n += 1;
        }
        let end = boundary(n.saturating_add(1));
        Measure {
            index: first.saturating_add(n),
            start: boundary(n),
            end: map.meters.get(i).map_or(end, |p| end.min(p.beat)),
            numerator: point.numerator,
            denominator: point.denominator,
        }
    }

    pub fn bar_start(&self, index: usize) -> f64 {
        let map = &self.conductor;
        let (point, first) = map.meter_before(map.bars.partition_point(|&n| n <= index));
        point.beat + (index - first) as f64 * point.width()
    }

    pub fn bars_until(&self, beat: f64) -> usize {
        let bar = self.measure(beat);
        bar.index + usize::from(beat > bar.start)
    }

    pub fn stamp(&self, beat: f64) -> String {
        self.measure(beat).stamp(beat)
    }

    pub(crate) fn edit_conductor(&mut self, edit: &Edit) -> Result<()> {
        match edit {
            Edit::TimeMap { bpm, map } => return self.set_conductor(*bpm, map.clone()),
            Edit::Tempo { bpm } => return self.set_conductor(*bpm, self.conductor.clone()),
            _ => {}
        }
        let mut tempos = self.conductor.tempos.to_vec();
        let mut meters = self.conductor.meters.to_vec();
        match *edit {
            Edit::TempoPoint {
                beat,
                bpm,
                ramp,
                from,
            } => {
                let prior = revise(&mut tempos, beat, from, |p| p.beat)?;
                tempos.push(TempoPoint {
                    beat,
                    bpm,
                    ramp: ramp.unwrap_or(prior.is_some_and(|p| p.ramp)),
                });
                tempos.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            }
            Edit::RemoveTempo { beat } => {
                revise(&mut tempos, beat, Some(beat), |p| p.beat)?;
            }
            Edit::Meter {
                beat,
                numerator,
                denominator,
                from,
            } => {
                revise(&mut meters, beat, from, |p| p.beat)?;
                meters.push(MeterPoint {
                    beat,
                    numerator,
                    denominator,
                });
                meters.sort_by(|a, b| a.beat.total_cmp(&b.beat));
            }
            Edit::RemoveMeter { beat } => {
                revise(&mut meters, beat, Some(beat), |p| p.beat)?;
            }
            _ => unreachable!(),
        }
        self.set_conductor(self.bpm, Conductor::new(tempos, meters)?)
    }

    fn set_conductor(&mut self, initial: f64, map: Conductor) -> Result<()> {
        ensure!((30. ..=300.).contains(&initial), "Tempo must be 30–300 BPM");
        let mut end = self.length;
        if initial != self.bpm || map.tempos != self.conductor.tempos {
            let old = Clock {
                map: &self.conductor,
                bpm: self.bpm,
            };
            let new = Clock {
                map: &map,
                bpm: initial,
            };
            for c in self
                .tracks
                .iter_mut()
                .flat_map(|t| &mut t.clips)
                .filter(|c| c.audio.is_some())
            {
                if map.tempos.is_empty() && old.map.tempos.is_empty() {
                    c.length *= initial / self.bpm;
                } else {
                    c.length = new.span(c.start, old.duration(c.start, c.length));
                }
                end = end.max(c.start + c.length);
            }
        }
        self.bpm = initial;
        self.conductor = map;
        self.extend_to(end);
        Ok(())
    }
}

fn revise<T>(
    points: &mut Vec<T>,
    beat: f64,
    from: Option<f64>,
    at: impl Fn(&T) -> f64,
) -> Result<Option<T>> {
    let Some(i) = points.iter().position(|p| at(p) == from.unwrap_or(beat)) else {
        ensure!(from.is_none(), "No change at the specified beat");
        return Ok(None);
    };
    let point = points.remove(i);
    ensure!(
        !points.iter().any(|p| at(p) == beat),
        "Another change already exists there"
    );
    Ok(Some(point))
}
