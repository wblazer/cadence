use crate::*;
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, mem::size_of_val, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CompAction {
    Add {
        take: u64,
        at: Option<f64>,
        #[serde(default)]
        mute: bool,
    },
    Pick {
        lane: usize,
        start: f64,
        end: f64,
    },
    Nudge {
        lane: usize,
        ms: f64,
    },
    Blend {
        ms: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeStack {
    pub lanes: Vec<TakeLane>,
    pub picks: Vec<TakePick>,
    pub blend: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeLane {
    pub name: String,
    pub origin: f64,
    pub scale: f64,
    pub seconds: f64,
    pub audio: AudioRegion,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakePick {
    pub lane: usize,
    pub from: f64,
    pub to: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct TakeAxis {
    pub origin: f64,
    pub scale: f64,
    pub start: f64,
    pub end: f64,
}

fn ordered(a: f64, b: f64) -> [f64; 2] {
    [a.min(b), a.max(b)]
}

const EPS: f64 = 1e-8;

impl TakeAxis {
    pub fn new(p: &Project, c: &Clip) -> Result<Self> {
        let a = c.audio.context("Choose an audio lead first")?;
        let seconds = p.duration(c.start, c.length);
        Ok(Self {
            origin: a.offset + if a.reverse { seconds * a.speed } else { 0. },
            scale: if a.reverse { -a.speed } else { a.speed },
            start: c.start,
            end: c.start + c.length,
        })
    }

    pub fn source(self, p: &Project, beat: f64) -> f64 {
        self.origin + self.scale * p.seconds_between(self.start, beat)
    }

    pub fn beats(self, p: &Project, [a, b]: [f64; 2]) -> [f64; 2] {
        let beat = |x| p.beat_after(self.start, (x - self.origin) / self.scale);
        ordered(beat(a), beat(b))
    }

    pub fn visible(self, p: &Project, range: [f64; 2]) -> Option<[f64; 2]> {
        let [a, b] = self.beats(p, range);
        let a = a.max(self.start);
        let b = b.min(self.end);
        (b - a > EPS).then_some([a, b])
    }

    pub fn lane(
        self,
        p: &Project,
        at: f64,
        seconds: f64,
        name: String,
        audio: AudioRegion,
    ) -> TakeLane {
        TakeLane {
            name,
            origin: self.source(p, at),
            scale: self.scale,
            seconds,
            audio,
        }
    }
}

impl TakeLane {
    pub fn bounds(&self) -> [f64; 2] {
        ordered(self.origin, self.origin + self.seconds * self.scale)
    }

    pub fn elapsed(&self, x: f64) -> f64 {
        ((x - self.origin) / self.scale).clamp(0., self.seconds)
    }
}

impl Project {
    pub fn push_take(&mut self, clip: u64, lane: TakeLane) -> Result<usize> {
        let (_, c) = self.clip(clip).context("Select a lead clip")?;
        let axis = TakeAxis::new(self, c)?;
        ensure!(
            axis.visible(self, lane.bounds()).is_some(),
            "Align the take inside the lead"
        );
        let stack = self.clip_mut(clip)?.takes.get_or_insert_with(|| {
            Arc::new(TakeStack {
                lanes: vec![],
                picks: vec![],
                blend: 0.012 * axis.scale.abs(),
            })
        });
        let stack = Arc::make_mut(stack);
        stack.lanes.push(lane);
        Ok(stack.lanes.len())
    }

    pub fn comp(&mut self, clip: u64, action: CompAction) -> Result<()> {
        let (_, c) = self.clip(clip).context("Select a lead clip")?;
        let axis = TakeAxis::new(self, c)?;
        match action {
            CompAction::Add { take, at, mute } => {
                ensure!(take != clip, "Choose a different audio clip");
                let (_, other) = self.clip(take).context("Choose an existing take")?;
                ensure!(
                    other.takes.is_none(),
                    "Print that comp before using it as a new take"
                );
                let at = at.unwrap_or(other.start);
                ensure!((0. ..=self.length).contains(&at), "Align inside the song");
                let mut audio = other.audio.context("Choose an audio take")?;
                audio.original = None;
                audio.print_end = None;
                let lane = axis.lane(
                    self,
                    at,
                    self.duration(other.start, other.length),
                    other.name.clone(),
                    audio,
                );
                self.push_take(clip, lane)?;
                if mute {
                    self.clip_mut(take)?.muted = true;
                }
            }
            CompAction::Pick { lane, start, end } => {
                ensure!(
                    start >= axis.start - EPS && end <= axis.end + EPS && end - start >= MIN_BEAT,
                    "Paint a phrase inside the audio lead"
                );
                let [from, to] = ordered(axis.source(self, start), axis.source(self, end));
                self.stack_mut(clip)?.pick(TakePick { lane, from, to })?;
            }
            CompAction::Blend { ms } => {
                ensure!((1. ..=250.).contains(&ms), "Choose a 1–250 ms crossfade");
                self.stack_mut(clip)?.blend = ms / 1000. * axis.scale.abs();
            }
            CompAction::Nudge { lane, ms } => {
                ensure!(
                    ms.is_finite() && ms.abs() <= 10_000.,
                    "Nudge within ±10 seconds"
                );
                let span = ordered(axis.origin, axis.source(self, axis.end));
                let stack = self.stack_mut(clip)?;
                let mut moved = stack.lane(lane)?.clone();
                moved.origin += ms / 1000. * axis.scale;
                let [lo, hi] = moved.bounds();
                ensure!(
                    lo < span[1] && hi > span[0],
                    "Keep part of the take inside the clip"
                );
                ensure!(
                    stack
                        .picks
                        .iter()
                        .filter(|p| p.lane == lane)
                        .all(|p| p.from.max(lo) + EPS < p.to.min(hi)),
                    "Nudge would lose a phrase"
                );
                for p in stack.picks.iter_mut().filter(|p| p.lane == lane) {
                    p.from = p.from.max(lo);
                    p.to = p.to.min(hi);
                }
                stack.lanes[lane - 1] = moved;
            }
        }
        Ok(())
    }

    fn stack_mut(&mut self, clip: u64) -> Result<&mut TakeStack> {
        Ok(Arc::make_mut(
            self.clip_mut(clip)?
                .takes
                .as_mut()
                .context("Add a take first")?,
        ))
    }
}

impl TakeStack {
    pub fn lane(&self, lane: usize) -> Result<&TakeLane> {
        lane.checked_sub(1)
            .and_then(|i| self.lanes.get(i))
            .context("Choose a valid take number")
    }

    pub fn sources(&self) -> impl Iterator<Item = u64> + '_ {
        self.lanes.iter().map(|l| l.audio.source)
    }

    pub(crate) fn remap(&mut self, map: &HashMap<u64, u64>) {
        for l in &mut self.lanes {
            if let Some(&id) = map.get(&l.audio.source) {
                l.audio.source = id;
            }
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        size_of_val(self)
            + size_of_val(self.lanes.as_slice())
            + size_of_val(self.picks.as_slice())
            + self.lanes.iter().map(|l| l.name.len()).sum::<usize>()
    }

    pub(crate) fn validate(&self, source: u64, media: &HashMap<u64, &Arc<Sample>>) -> Result<()> {
        ensure!(
            !self.lanes.is_empty() && (0.00025..=1.).contains(&self.blend),
            "Invalid take stack or crossfade"
        );
        let total = media.get(&source).context("Unknown lead audio")?.seconds();
        for l in &self.lanes {
            check_name(&l.name)?;
            let a = l.audio;
            ensure!(
                a.original.is_none() && a.print_end.is_none(),
                "Takes cannot contain a stretch original or print release"
            );
            let sample = media.get(&a.source).context("Unknown take source")?;
            ensure!(
                (0.25..=4.).contains(&l.scale.abs())
                    && l.origin.abs() <= 1e6
                    && (0.25..=4.).contains(&a.speed)
                    && (0. ..=2.).contains(&a.gain),
                "Invalid take alignment"
            );
            ensure!(
                a.offset >= 0.
                    && l.seconds * a.speed * sample.sample_rate as f64 >= 1. - EPS
                    && a.offset + l.seconds * a.speed <= sample.seconds() + EPS,
                "Trim must stay inside the take"
            );
            for (s, [lo, hi]) in [(a.fade_in, a.fade_in_range), (a.fade_out, a.fade_out_range)] {
                ensure!(
                    s >= 0.
                        && s <= l.seconds + EPS
                        && lo >= 0.
                        && lo <= hi
                        && hi <= 1.
                        && (s > 0. || [lo, hi] == [0., 1.]),
                    "Invalid take fade"
                );
            }
        }
        let mut last = 0.;
        for p in &self.picks {
            let [lo, hi] = self.lane(p.lane)?.bounds();
            ensure!(
                p.from >= last
                    && p.to > p.from
                    && p.to <= total + EPS
                    && p.from >= lo - EPS
                    && p.to <= hi + EPS,
                "Keep phrases ordered, within their takes and non-overlapping"
            );
            last = p.to;
        }
        Ok(())
    }

    fn pick(&mut self, mut new: TakePick) -> Result<()> {
        new.from = new.from.max(0.);
        if new.lane != 0 {
            let [lo, hi] = self.lane(new.lane)?.bounds();
            ensure!(
                new.from >= lo - EPS && new.to <= hi + EPS,
                "Drag inside the recorded part of this take"
            );
        }
        let mut out: Vec<TakePick> = Vec::with_capacity(self.picks.len() + 2);
        let mut push = |mut p: TakePick| {
            if p.to - p.from <= EPS || p.lane == 0 {
                return;
            }
            if let Some(last) = out.last_mut()
                && (last.to - p.from).abs() < EPS
            {
                p.from = last.to;
                if last.lane == p.lane {
                    last.to = p.to;
                    return;
                }
            }
            out.push(p);
        };
        for &p in &self.picks {
            if p.from >= new.from {
                break;
            }
            push(TakePick {
                to: p.to.min(new.from),
                ..p
            });
        }
        push(new);
        for &p in &self.picks {
            if p.to > new.to {
                push(TakePick {
                    from: p.from.max(new.to),
                    ..p
                });
            }
        }
        self.picks = out;
        Ok(())
    }

    pub fn weights(&self, x: f64) -> [(usize, f32); 2] {
        let i = self.picks.partition_point(|p| p.to <= x);
        let Some(p) = self.picks.get(i).filter(|p| p.from <= x) else {
            return [(0, 1.), (0, 0.)];
        };
        let left = x - p.from < (p.to - p.from) * 0.5;
        let (edge, distance, neighbor) = if left {
            (
                p.from,
                x - p.from,
                i.checked_sub(1)
                    .and_then(|j| self.picks.get(j))
                    .filter(|q| q.to == p.from),
            )
        } else {
            (
                p.to,
                p.to - x,
                self.picks.get(i + 1).filter(|q| q.from == p.to),
            )
        };
        if distance >= self.blend {
            return [(p.lane, 1.), (0, 0.)];
        }
        let width = self.blend.min((p.to - p.from) * 0.5);
        let Some(other) = neighbor else {
            let t = smooth(distance / width);
            return [(p.lane, t), (0, 1. - t)];
        };
        let (a, b) = if left { (other, p) } else { (p, other) };
        let lo = (edge - self.blend * 0.5)
            .max((a.from + edge) * 0.5)
            .max(self.lanes[b.lane - 1].bounds()[0]);
        let hi = (edge + self.blend * 0.5)
            .min((b.to + edge) * 0.5)
            .min(self.lanes[a.lane - 1].bounds()[1]);
        if hi - lo < self.blend.min((a.to - a.from).min(b.to - b.from)) * 0.1 {
            return [(p.lane, smooth(distance / width)), (0, 0.)];
        }
        let t = smooth((x - lo) / (hi - lo));
        [(a.lane, 1. - t), (b.lane, t)]
    }
}

fn smooth(t: f64) -> f32 {
    let t = t.clamp(0., 1.);
    (t * t * (3. - 2. * t)) as f32
}
