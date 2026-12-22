use crate::*;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StretchSource {
    pub source: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_end: Option<u32>,
    pub offset: f64,
    pub seconds: f64,
    pub speed: f64,
    pub reverse: bool,
    pub gain: f32,
    pub fade_in: f64,
    pub fade_out: f64,
    pub fade_in_range: [f64; 2],
    pub fade_out_range: [f64; 2],
    pub linear_pitch: Option<f32>,
}

impl StretchSource {
    pub(crate) fn validate(self, sample: &Sample) -> Result<()> {
        sample.check_print_end(self.print_end)?;
        ensure!(
            (0.25..=4.).contains(&self.speed)
                && (0. ..=2.).contains(&self.gain)
                && self.offset >= 0.
                && self.seconds * self.speed * sample.sample_rate as f64 >= 1. - 1e-8
                && self.offset + self.seconds * self.speed <= sample.seconds() + 1e-8
                && (0. ..=self.seconds + 1e-8).contains(&self.fade_in)
                && (0. ..=self.seconds + 1e-8).contains(&self.fade_out)
                && self.linear_pitch.is_none_or(|p| (-24. ..=24.).contains(&p)),
            "Invalid pre-stretch source window"
        );
        for (seconds, [lo, hi]) in [
            (self.fade_in, self.fade_in_range),
            (self.fade_out, self.fade_out_range),
        ] {
            ensure!(
                lo >= 0. && lo <= hi && hi <= 1. && (seconds > 0. || [lo, hi] == [0., 1.]),
                "Invalid pre-stretch fade"
            );
        }
        Ok(())
    }

    fn region(self) -> AudioRegion {
        AudioRegion {
            source: self.source,
            print_end: self.print_end,
            original: None,
            offset: self.offset,
            speed: self.speed,
            reverse: self.reverse,
            gain: self.gain,
            fade_in: self.fade_in,
            fade_out: self.fade_out,
            fade_in_range: self.fade_in_range,
            fade_out_range: self.fade_out_range,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StretchMode {
    #[default]
    Music,
    Drums,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WarpPoint {
    pub seconds: f64,
    pub beat: f64,
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(inline)]
pub struct StretchRequest {
    pub clip: Option<u64>,
    pub bars: Option<u32>,
    pub beats: Option<f64>,
    pub seconds: Option<f64>,
    pub semitones: f32,
    pub mode: StretchMode,
    pub anchors: Vec<WarpPoint>,
    pub restore: bool,
}

pub struct StretchPlan {
    pub clip: u64,
    pub start: f64,
    pub beats: f64,
    pub seconds: f64,
    pub before: f64,
    pub input: AudioRegion,
    pub input_seconds: f64,
    pub pitch: f32,
    pub mode: StretchMode,
    pub original: StretchSource,
    pub restore: bool,
    points: Vec<WarpPoint>,
}

impl StretchRequest {
    pub fn plan(&self, p: &Project, selected: Option<u64>) -> Result<StretchPlan> {
        let id = self
            .clip
            .or(selected)
            .context("Select an audio clip first")?;
        let (_, c) = p.clip(id).context("No such clip")?;
        ensure!(
            c.takes.is_none(),
            "Print the comp first to stretch, transpose or restore this clip"
        );
        let a = c.audio.context("Stretch needs an audio clip")?;
        let sample = p.sample(a.source).context("Missing audio source")?;
        ensure!(!sample.missing(), "Relink this recording before stretching");
        if let Some(original) = a.original {
            ensure!(
                p.sample(original.source).is_some_and(|s| !s.missing()),
                "Relink the original recording before stretching or restoring"
            );
        }
        let start = c.start;
        let before = p.duration(start, c.length);
        let mut original = a.original.unwrap_or(StretchSource {
            source: a.source,
            print_end: a.print_end,
            offset: a.offset,
            seconds: before,
            speed: a.speed,
            reverse: a.reverse,
            gain: a.gain,
            fade_in: a.fade_in,
            fade_out: a.fade_out,
            fade_in_range: a.fade_in_range,
            fade_out_range: a.fade_out_range,
            linear_pitch: Some(0.),
        });
        ensure!(
            (-24. ..=24.).contains(&self.semitones),
            "Pitch must be within ±24 semitones"
        );
        let musical = self.beats.is_some() || self.bars.is_some();
        let (beats, seconds) = match (self.bars, self.beats, self.seconds) {
            (None, None, None) if self.restore => {
                ensure!(a.original.is_some(), "This clip has no pre-stretch source");
                ensure!(
                    self.semitones == 0.
                        && self.anchors.is_empty()
                        && self.mode == StretchMode::Music,
                    "Use restore alone, without pitch, anchors or mode"
                );
                (p.beat_span(start, original.seconds), original.seconds)
            }
            (None, None, None) => (c.length, before),
            (Some(n), None, None) if !self.restore && n > 0 => {
                let index = p
                    .measure(start)
                    .index
                    .checked_add(n as usize)
                    .context("Too many bars")?;
                let beats = p.bar_start(index) - start;
                (beats, p.duration(start, beats))
            }
            (None, Some(n), None) if !self.restore => (n, p.duration(start, n)),
            (None, None, Some(s)) if !self.restore => (p.beat_span(start, s), s),
            _ => anyhow::bail!("Choose one target: positive bars, beats, seconds or restore"),
        };
        ensure!(
            beats >= MIN_BEAT && start + beats <= MAX_BEATS + 1e-8 && seconds > 0.,
            "Target must fit the song and last at least {MIN_BEAT} beats"
        );
        ensure!(
            self.anchors.len() <= MAX_POINTS,
            "Up to {MAX_POINTS} timing pins"
        );
        ensure!(
            musical || self.anchors.is_empty(),
            "Set beats or bars to use timing pins"
        );
        let mut points = vec![];
        let mut linear = true;
        if musical {
            points.push(WarpPoint {
                seconds: 0.,
                beat: 0.,
            });
            points.extend_from_slice(&self.anchors);
            points.push(WarpPoint {
                seconds: before,
                beat: beats,
            });
            for pair in points.windows(2) {
                let [from, to] = [pair[0], pair[1]];
                ensure!(
                    from.seconds < to.seconds && from.beat < to.beat,
                    "Timing pins must stay in order, inside the clip"
                );
                let slope = (to.seconds - from.seconds) / (to.beat - from.beat);
                let a = start + from.beat;
                let b = start + to.beat;
                ensure!(b > a, "Timing pins are too close together");
                let events = p.conductor.tempos();
                let first = events.partition_point(|t| t.beat <= a);
                let until = events.partition_point(|t| t.beat < b);
                let mut left = a;
                for right in events[first..until].iter().map(|t| t.beat).chain([b]) {
                    let rate = p.seconds_between(left, right) / ((right - left) * slope);
                    check_ratio(rate)?;
                    let last = right.next_down().max(left);
                    check_ratio(60. / (p.bpm_at(left) * slope))?;
                    check_ratio(60. / (p.bpm_at(last) * slope))?;
                    linear &= (rate - seconds / before).abs() < 1e-9
                        && (p.bpm_at(left) - p.bpm_at((left + right) * 0.5)).abs() < 1e-9;
                    left = right;
                }
            }
        }
        if !self.restore {
            check_ratio(seconds / before)?;
            ensure!(
                self.semitones != 0. || (seconds - before).abs() > 1e-9 || !linear,
                "Change the length, pitch or a timing pin"
            );
        }
        let can_redraw = a.offset == 0.
            && !a.reverse
            && a.speed == original.speed
            && (before * a.speed - sample.seconds()).abs() * sample.sample_rate as f64 <= 1.01;
        let redraw = original.linear_pitch.filter(|previous| {
            a.original.is_some()
                && can_redraw
                && (previous + self.semitones).abs() <= 24.
                && (0.25..=4.).contains(&(seconds / original.seconds))
        });
        let (input, input_seconds, pitch) = if self.restore {
            (original.region(), original.seconds, 0.)
        } else if let Some(previous) = redraw {
            (
                original.region(),
                original.seconds,
                previous + self.semitones,
            )
        } else {
            (a, before, self.semitones)
        };
        original.linear_pitch =
            (linear && (a.original.is_none() || redraw.is_some())).then_some(pitch);
        Ok(StretchPlan {
            clip: id,
            start,
            beats,
            seconds,
            before,
            input,
            input_seconds,
            pitch,
            mode: self.mode,
            original,
            restore: self.restore,
            points,
        })
    }
}

fn check_ratio(ratio: f64) -> Result<()> {
    ensure!(
        (0.25 - 1e-8..=4. + 1e-8).contains(&ratio),
        "Use ¼× to 4× the current duration, including between pins and tempo changes"
    );
    Ok(())
}

impl StretchPlan {
    pub fn position(&self, p: &Project, t: f64) -> f64 {
        if self.points.is_empty() || t <= 0. || t >= 1. {
            return t;
        }
        let beat = p.beat_span(self.start, t * self.seconds);
        (source_at(&self.points, beat) / self.before).clamp(0., 1.)
    }

    pub fn stage(
        &self,
        session: &mut Session,
        author: Author,
        sample: Option<Arc<Sample>>,
        label: &str,
    ) -> Result<()> {
        let mut p = (**session.original()).clone();
        let a = p
            .clip(self.clip)
            .and_then(|(_, c)| c.audio)
            .context("No such region")?;
        let region = if self.restore {
            self.original.region()
        } else {
            let source = session.next_id().max(p.next_id());
            p.media.push(Media {
                id: source,
                sample: sample.context("Missing stretched audio")?,
            });
            AudioRegion {
                source,
                original: Some(self.original),
                print_end: None,
                offset: 0.,
                reverse: false,
                fade_in: a.fade_in.min(self.seconds),
                fade_out: a.fade_out.min(self.seconds),
                ..a
            }
        };
        let edits = vec![Edit::Clip {
            clip: self.clip,
            name: None,
            track: None,
            start: None,
            length: Some(self.beats),
            muted: None,
            audio: Some(AudioUpdate::from_region(region)),
        }];
        let change = p.apply(&edits, session.next_id(), &[])?;
        session.install_take(label, author, edits, change)
    }
}

fn source_at(points: &[WarpPoint], beat: f64) -> f64 {
    let i = points.partition_point(|p| p.beat < beat);
    if i == 0 {
        return 0.;
    }
    let prev = points[i - 1];
    let Some(next) = points.get(i) else {
        return prev.seconds;
    };
    let x = (beat - prev.beat) / (next.beat - prev.beat);
    prev.seconds + (next.seconds - prev.seconds) * x
}
