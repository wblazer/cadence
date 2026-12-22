use crate::{Clip, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum LaunchGrid {
    Now,
    HalfPulse,
    Pulse,
    #[default]
    Bar,
    TwoBars,
}

impl LaunchGrid {
    pub fn boundary(self, project: &Project, beat: f64) -> f64 {
        if beat == 0. || self == Self::Now {
            return beat;
        }
        let m = project.measure(beat);
        match self {
            Self::Now => beat,
            Self::HalfPulse | Self::Pulse => {
                let pulse = m.pulse() * if self == Self::Pulse { 1. } else { 0.5 };
                let count = ((beat - m.start) / pulse).floor() + 1.;
                (m.start + count * pulse).min(m.end)
            }
            Self::Bar => m.end,
            Self::TwoBars => project.bar_start((m.index / 2 + 1) * 2),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LaunchAction {
    Open,
    Grid {
        grid: LaunchGrid,
    },
    Fire {
        clips: Vec<u64>,
        #[serde(default)]
        replace: bool,
        #[serde(default)]
        once: bool,
        grid: Option<LaunchGrid>,
    },
    Scene {
        scene: usize,
        #[serde(default)]
        once: bool,
        grid: Option<LaunchGrid>,
    },
    Stop {
        track: Option<u64>,
        grid: Option<LaunchGrid>,
    },
    Cancel {
        track: Option<u64>,
    },
    Snapshot,
    Finish {
        grid: Option<LaunchGrid>,
    },
    Restart,
    Take {
        end: Option<f64>,
    },
    Back {
        #[serde(default)]
        discard: bool,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LaunchRun {
    pub clip: u64,
    pub start: f64,
    pub end: f64,
    #[serde(default)]
    pub once: bool,
}

impl Clip {
    pub fn cycle_at(&self, p: &Project, start: f64, cycle: usize) -> f64 {
        if self.audio.is_some() {
            p.beat_after(start, p.duration(self.start, self.length) * cycle as f64)
        } else {
            start + self.length * cycle as f64
        }
    }
}
