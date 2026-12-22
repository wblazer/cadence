use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Lane {
    Midi(u64, Controller),
    Track(u64, Param),
}

impl Lane {
    pub(super) fn source(self, p: &Project) -> Source<'_> {
        match self {
            Self::Midi(id, key) => Source::Midi(p.clip(id).unwrap().1, key),
            Self::Track(id, param) => Source::Track(p.track(id).unwrap(), param),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Midi(_, Controller::Bend) => "Pitch bend",
            Self::Midi(_, Controller::Modulation) => "Mod · CC1",
            Self::Midi(_, Controller::Expression) => "Expression · CC11",
            Self::Midi(_, Controller::Brightness) => "Brightness · CC74",
            Self::Midi(_, Controller::Pressure) => "Channel pressure",
            Self::Track(_, p) => p.name(),
        }
    }

    pub fn format(self, value: f32) -> String {
        match self {
            Self::Midi(_, Controller::Bend) => format!("{:+.2} st ({value:+.0})", value / 4096.),
            Self::Midi(..) => format!("{value:.0}"),
            Self::Track(id, p) => Control::Track(id, p).format(value),
        }
    }

    pub fn position(self, value: f32) -> f32 {
        match self {
            Self::Midi(_, Controller::Bend) => 0.5 + value / 16384.,
            Self::Midi(..) => value / 127.,
            Self::Track(id, p) => Control::Track(id, p).position(value),
        }
    }

    pub fn value(self, pos: f32) -> f32 {
        match self {
            Self::Midi(_, Controller::Bend) => ((pos - 0.5) * 16384.).round().clamp(-8192., 8191.),
            Self::Midi(..) => (pos * 127.).round().clamp(0., 127.),
            Self::Track(id, p) => Control::Track(id, p).value(pos),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Midi(&'a Clip, Controller),
    Track(&'a Track, Param),
}

impl Source<'_> {
    pub fn at(self, beat: f64) -> f32 {
        match self {
            Self::Midi(c, key) => key.get(c.expression_at(beat)) as f32,
            Self::Track(t, p) => t.value_at(p, beat),
        }
    }

    pub fn events(self, a: f64, b: f64) -> impl DoubleEndedIterator<Item = Point> {
        let midi = match self {
            Self::Midi(c, key) => {
                let lo = c.performance.partition_point(|p| p.beat < a);
                let hi = c.performance.partition_point(|p| p.beat <= b);
                Some((lo..hi).filter_map(move |i| {
                    let p = c.performance[i];
                    let old = c.performance[..i]
                        .last()
                        .map_or_else(Expression::default, |p| p.state);
                    let value = key.get(p.state);
                    (value != key.get(old)).then_some(Point {
                        beat: p.beat,
                        value: value as f32,
                    })
                }))
            }
            _ => None,
        };
        let track = match self {
            Self::Track(t, param) => {
                let list = points(t, param);
                let lo = list.partition_point(|p| p.beat < a);
                let hi = list.partition_point(|p| p.beat <= b);
                &list[lo..hi]
            }
            _ => &[],
        };
        midi.into_iter().flatten().chain(track.iter().copied())
    }

    pub fn adjust(self, hit: Option<Point>, target: Option<Point>) -> Option<Edit> {
        match self {
            Self::Track(t, param) => {
                let mut list = points(t, param).to_vec();
                list.retain(|p| {
                    hit.is_none_or(|h| h.beat != p.beat) && target.is_none_or(|q| q.beat != p.beat)
                });
                if let Some(p) = target {
                    let i = list.partition_point(|q| q.beat < p.beat);
                    list.insert(i, p);
                }
                (list != points(t, param)).then_some(Edit::Automate {
                    track: t.id,
                    param,
                    points: list,
                })
            }
            Self::Midi(c, controller) => {
                let at = hit.or(target)?.beat;
                let end = self
                    .events(at.next_up(), c.length)
                    .next()
                    .map_or(c.length, |p| p.beat);
                let before = self.at(at.next_down());
                let mut start = at;
                let mut points = Vec::new();
                if let Some(p) = target {
                    start = at.min(p.beat);
                    if p.beat > at {
                        points.push(Point {
                            beat: at,
                            value: before,
                        });
                    }
                    points.push(p);
                } else {
                    points.push(Point {
                        beat: at,
                        value: before,
                    });
                }
                Some(Edit::PerformanceRange {
                    clip: c.id,
                    controller,
                    start,
                    end,
                    points,
                })
            }
        }
    }

    pub fn paint(self, stroke: &[Point], length: f64, erase: bool) -> Edit {
        let start = stroke[0].beat;
        let end = stroke.last().unwrap().beat;
        match self {
            Self::Midi(c, controller) => {
                let points = if erase {
                    vec![]
                } else {
                    sample(stroke, controller)
                };
                Edit::PerformanceRange {
                    clip: c.id,
                    controller,
                    start,
                    end,
                    points,
                }
            }
            Self::Track(t, param) => {
                let line = points(t, param);
                let lo = line.partition_point(|p| p.beat < start);
                let hi = line.partition_point(|p| p.beat <= end);
                let mut path = if erase {
                    let value = t.base(param);
                    vec![Point { beat: start, value }, Point { beat: end, value }]
                } else {
                    stroke.to_vec()
                };
                let last = path.len() - 1;
                let mut points = line[..lo].to_vec();
                if start > 0. {
                    points.push(Point {
                        beat: start,
                        value: self.at(start),
                    });
                    path[0].beat += ((path[1].beat - start) * 0.25).min(MIN_BEAT);
                }
                if end < length {
                    path[last].beat -= ((end - path[last - 1].beat) * 0.25).min(MIN_BEAT);
                    path.push(Point {
                        beat: end,
                        value: self.at(end),
                    });
                }
                points.extend(path);
                points.extend_from_slice(&line[hi..]);
                Edit::Automate {
                    track: t.id,
                    param,
                    points,
                }
            }
        }
    }
}

fn sample(stroke: &[Point], controller: Controller) -> Vec<Point> {
    let mut out = vec![stroke[0]];
    for pair in stroke.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let span = b.beat - a.beat;
        let change = b.value - a.value;
        let unit = if controller == Controller::Bend {
            40.96
        } else {
            1.
        };
        let steps = ((change.abs() / unit).ceil() as usize).min((span * 96.).ceil() as usize);
        for i in 1..=steps {
            let fraction = i as f64 / steps as f64;
            let mut beat = a.beat + fraction * span;
            if i == steps {
                beat = b.beat;
                if b.beat == stroke.last().unwrap().beat {
                    beat -= (span / (steps + 1) as f64).min(1. / 960.);
                }
            }
            let value = (a.value + fraction as f32 * change).round();
            if beat > out.last().unwrap().beat && beat < stroke.last().unwrap().beat {
                out.push(Point { beat, value });
            }
        }
    }
    out
}
