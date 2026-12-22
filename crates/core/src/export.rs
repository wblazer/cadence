use crate::{Conductor, MeterPoint, Project, TempoPoint};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportRange {
    #[default]
    Song,
    Loop,
    Selection,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportTail {
    Exact,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportSpan {
    pub start: f64,
    pub end: f64,
}

impl ExportSpan {
    pub fn song(p: &Project) -> Self {
        Self {
            start: 0.,
            end: p.length,
        }
    }

    pub fn validate(self, p: &Project) -> Result<()> {
        ensure!(
            self.start >= 0. && self.end > self.start && self.end <= p.length,
            "Use a start before the end, between beats 0 and {} on this side.",
            p.length
        );
        Ok(())
    }

    pub fn clock(self, p: &Project) -> Result<Project> {
        self.validate(p)?;
        let length = self.end - self.start;
        let mut tempos = Vec::new();
        for point in p.conductor.tempos().iter().filter(|t| t.beat > self.start) {
            if point.beat >= self.end {
                if point.ramp {
                    tempos.push(TempoPoint {
                        beat: length,
                        bpm: p.bpm_at(self.end),
                        ramp: true,
                    });
                }
                break;
            }
            tempos.push(TempoPoint {
                beat: point.beat - self.start,
                ..*point
            });
        }
        let first = p.measure(self.start);
        let mut meters = Vec::new();
        if (first.numerator, first.denominator) != (4, 4) {
            meters.push(MeterPoint {
                beat: 0.,
                numerator: first.numerator,
                denominator: first.denominator,
            });
        }
        if first.start < self.start
            && first.end < self.end
            && p.conductor
                .meters()
                .binary_search_by(|m| m.beat.total_cmp(&first.end))
                .is_err()
        {
            meters.push(MeterPoint {
                beat: first.end - self.start,
                numerator: first.numerator,
                denominator: first.denominator,
            });
        }
        for point in p
            .conductor
            .meters()
            .iter()
            .filter(|m| m.beat > self.start && m.beat < self.end)
        {
            meters.push(MeterPoint {
                beat: point.beat - self.start,
                ..*point
            });
        }
        Ok(Project {
            name: p.name.clone(),
            bpm: p.bpm_at(self.start),
            length,
            loop_end: length,
            conductor: Conductor::new(tempos, meters)?,
            ..Project::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_both_ramps_rebases_clock_and_pickup() {
        let p = Project {
            conductor: Conductor::new(
                vec![
                    TempoPoint {
                        beat: 8.,
                        bpm: 168.,
                        ramp: true,
                    },
                    TempoPoint {
                        beat: 16.,
                        bpm: 64.,
                        ramp: true,
                    },
                ],
                vec![
                    MeterPoint {
                        beat: 0.,
                        numerator: 7,
                        denominator: 8,
                    },
                    MeterPoint {
                        beat: 7.,
                        numerator: 5,
                        denominator: 4,
                    },
                    MeterPoint {
                        beat: 10.,
                        numerator: 3,
                        denominator: 4,
                    },
                ],
            )
            .unwrap(),
            ..Project::default()
        };
        let span = ExportSpan {
            start: 2.875,
            end: 10.,
        };
        let out = span.clock(&p).unwrap();
        assert_eq!(out.measure(0.).numerator, 7);
        assert_eq!(out.bar_start(1), 0.625);
        assert_eq!(out.bar_start(2), 4.125);
        assert_eq!(out.measure(out.length).numerator, 5);
        for i in 0..=1000 {
            let b = out.length * i as f64 / 1000.;
            assert!((out.bpm_at(b) - p.bpm_at(span.start + b)).abs() < 1e-10);
            assert!((out.seconds_at(b) - p.duration(span.start, b)).abs() < 1e-10);
        }
    }
}
