use super::Studio;
use anyhow::{Context, Result, ensure};
use cadence_core::Sample;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wave {
    clip: Option<u64>,
    lane: Option<usize>,
    source: Option<u64>,
    bins: Option<usize>,
    start: Option<f64>,
    end: Option<f64>,
}

pub(super) struct Plan {
    source: u64,
    sample: Arc<Sample>,
    bins: usize,
    range: [f64; 2],
}

impl Wave {
    pub fn plan(self, studio: &Studio) -> Result<Plan> {
        let p = studio
            .input
            .editor
            .as_ref()
            .map_or(studio.session.project(), |e| &e.doc);
        let source = if let Some(id) = self.clip {
            ensure!(self.source.is_none(), "Choose a clip or a source, not both");
            let clip = p.clip(id).context("No such clip")?.1;
            match self.lane.filter(|&lane| lane != 0) {
                Some(lane) => {
                    let stack = clip.takes.as_ref().context("This clip has no takes")?;
                    stack.lane(lane)?.audio.source
                }
                None => clip.audio.context("Choose an audio clip")?.source,
            }
        } else {
            self.source.context("Choose a clip or a source")?
        };
        let sample = p.sample(source).context("No such audio source")?.clone();
        ensure!(!sample.missing(), "Missing audio: {}", sample.name);
        let bins = self.bins.unwrap_or(1024);
        ensure!((1..=4096).contains(&bins), "Request 1–4096 bins");
        let seconds = sample.seconds();
        let range = [self.start.unwrap_or(0.), self.end.unwrap_or(seconds)];
        ensure!(
            range[0] >= 0. && range[0] < range[1] && range[0] < seconds && range[1].is_finite(),
            "Choose a range inside the audio"
        );
        Ok(Plan {
            source,
            sample,
            bins,
            range: [range[0], range[1].min(seconds)],
        })
    }
}

impl Plan {
    pub fn run(self) -> Value {
        let s = &self.sample;
        let rate = s.sample_rate as f64;
        let first = (self.range[0] * rate).floor() as usize;
        let last = ((self.range[1] * rate).ceil() as usize).clamp(first + 1, s.frame_count());
        let first = first.min(last - 1);
        let at = |i: usize| first + (last - first) * i / self.bins;
        let peaks: Vec<_> = (0..self.bins)
            .map(|i| {
                let from = at(i).min(last - 1);
                let p = s.peaks(from..at(i + 1).max(from + 1));
                p.hi.into_iter()
                    .chain(p.lo.map(|v| -v))
                    .fold(0f32, f32::max)
            })
            .collect();
        json!({
            "source":self.source,"name":s.name,"seconds":s.seconds(),"sample_rate":s.sample_rate,
            "start":first as f64 / rate,"end":last as f64 / rate,"peaks":peaks,
        })
    }
}
