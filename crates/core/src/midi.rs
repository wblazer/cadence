use crate::{Clip, Param, Project};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod curve;
pub use curve::Controller;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MidiMapping {
    pub channel: u8,
    pub cc: u8,
    pub track: u64,
    pub param: Param,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MidiSetup {
    pub channel: Option<u8>,
    pub track: Option<u64>,
    pub clip: Option<u64>,
    pub mappings: Vec<MidiMapping>,
}

fn check_source(channel: u8, cc: u8) -> Result<()> {
    ensure!((1..=16).contains(&channel), "Use MIDI channels 1–16");
    ensure!(cc < 120 && cc != 64, "Use CC 0–119 except sustain (64)");
    Ok(())
}

impl MidiSetup {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn assign(
        &mut self,
        channel: u8,
        cc: u8,
        track: Option<u64>,
        param: Option<Param>,
    ) -> Result<()> {
        check_source(channel, cc)?;
        ensure!(
            track.is_some() == param.is_some(),
            "Choose both track and parameter"
        );
        self.mappings.retain(|m| {
            (m.channel, m.cc) != (channel, cc) && (Some(m.track), Some(m.param)) != (track, param)
        });
        if let (Some(track), Some(param)) = (track, param) {
            self.mappings.push(MidiMapping {
                channel,
                cc,
                track,
                param,
            });
        }
        Ok(())
    }

    pub(crate) fn remove_track(&mut self, track: u64) {
        self.mappings.retain(|m| m.track != track);
        if self.track == Some(track) {
            self.track = None;
            self.clip = None;
        }
    }

    pub(crate) fn forget_clip(&mut self, clip: u64) {
        if self.clip == Some(clip) {
            self.clip = None;
        }
    }

    pub(crate) fn validate(&self, project: &Project) -> Result<()> {
        if let Some(ch) = self.channel {
            check_source(ch, 0)?;
        }
        if let Some(track) = self.track {
            ensure!(project.track(track).is_some(), "No such MIDI track");
        }
        if let Some(id) = self.clip {
            ensure!(
                project
                    .clip(id)
                    .is_some_and(|(t, c)| Some(t.id) == self.track && c.audio.is_none()),
                "Pin a MIDI clip on the chosen track"
            );
        }
        let mut inputs = HashSet::new();
        let mut targets = HashSet::new();
        for m in &self.mappings {
            check_source(m.channel, m.cc)?;
            ensure!(project.track(m.track).is_some(), "Unknown MIDI Learn track");
            ensure!(
                inputs.insert((m.channel, m.cc)) && targets.insert((m.track, m.param)),
                "Duplicate MIDI controller or target"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Expression {
    pub bend: i16,
    pub modulation: u8,
    pub expression: u8,
    pub brightness: u8,
    pub pressure: u8,
}

impl Default for Expression {
    fn default() -> Self {
        Self {
            bend: 0,
            modulation: 0,
            expression: 127,
            brightness: 64,
            pressure: 0,
        }
    }
}

impl Expression {
    pub fn controller(&mut self, cc: u8, value: u8) -> bool {
        match cc {
            1 => self.modulation = value,
            11 => self.expression = value,
            74 => self.brightness = value,
            121 => *self = Self::default(),
            _ => return false,
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PerformancePoint {
    pub beat: f64,
    pub state: Expression,
}

impl Clip {
    pub fn expression_at(&self, beat: f64) -> Expression {
        let index = self.performance.partition_point(|p| p.beat <= beat);
        self.performance[..index]
            .last()
            .map_or_else(Expression::default, |p| p.state)
    }

    pub(crate) fn split_performance(&mut self, split: f64) -> Vec<PerformancePoint> {
        let index = self.performance.partition_point(|p| p.beat < split);
        let right = self.performance_slice(split, self.length - split);
        self.performance.truncate(index);
        right
    }

    pub fn performance_slice(&self, from: f64, length: f64) -> Vec<PerformancePoint> {
        let index = self.performance.partition_point(|p| p.beat < from);
        let mut right = vec![];
        if let Some(last) = self.performance[..index].last()
            && last.state != Expression::default()
            && self.performance.get(index).is_none_or(|p| p.beat > from)
        {
            right.push(PerformancePoint {
                beat: 0.,
                state: last.state,
            });
        }
        right.extend(
            self.performance[index..]
                .iter()
                .take_while(|p| p.beat - from < length)
                .map(|p| PerformancePoint {
                    beat: p.beat - from,
                    state: p.state,
                }),
        );
        right
    }

    pub(crate) fn validate_performance(&self) -> Result<()> {
        ensure!(
            self.performance.is_empty() || self.audio.is_none(),
            "Expression needs a MIDI clip"
        );
        let mut previous = -1.;
        for p in &self.performance {
            ensure!(
                (0. ..self.length).contains(&p.beat) && p.beat > previous,
                "Expression must be ordered, unique and inside the clip"
            );
            let s = p.state;
            ensure!(
                (-8192..=8191).contains(&s.bend)
                    && [s.pressure, s.modulation, s.expression, s.brightness]
                        .into_iter()
                        .all(|v| v < 128),
                "Use 14-bit signed bend and 7-bit controller values"
            );
            previous = p.beat;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
