use crate::{Clip, Instrument, MAX_BEATS, Param, Project, Track};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod score;
pub use score::{plan, timing};
#[cfg(test)]
mod tests;

pub const MAX_BLOCKS: usize = 64;
const EPS: f64 = 1e-8;

fn onset(beat: f64, swing: f32) -> f64 {
    let grid = (beat * 4.).round();
    if grid as i64 & 1 == 1 && (beat * 4. - grid).abs() < 0.25 {
        beat + f64::from(swing) * 0.15
    } else {
        beat
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Block {
    #[schemars(description = "Start in the original song, in zero-based quarter-note beats.")]
    pub start: f64,
    #[schemars(description = "Length in beats. Blocks play back to back, in array order.")]
    pub beats: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(description = "Track IDs whose clips should be muted in this block only.")]
    pub mute: Vec<u64>,
}

pub struct Phrase<'a> {
    pub track: &'a Track,
    pub clip: &'a Clip,
    pub entrance: f64,
    notes: usize,
    regions: usize,
}

impl Block {
    pub fn end(&self) -> f64 {
        self.start + self.beats
    }

    fn overlaps(&self, from: f64, to: f64) -> bool {
        from < self.end() - EPS && to > self.start + EPS
    }

    fn events(
        &self,
        t: &Track,
        c: &Clip,
        swing: f32,
        rises: &[(f64, f64)],
        entrance: &mut f64,
    ) -> (usize, usize) {
        let end = c.start + c.length;
        if c.muted || !self.overlaps(c.start, end) {
            return (0, 0);
        }
        let mut audible = |from: f64, to: f64| {
            let lo = from.max(self.start);
            let hi = to.min(self.end());
            let at = if t.value_at(Param::Gain, lo) > 0. {
                lo
            } else {
                let i = rises.partition_point(|&(_, end)| end <= lo);
                let Some(&(start, _)) = rises.get(i) else {
                    return false;
                };
                if start >= hi {
                    return false;
                }
                start.max(lo)
            };
            *entrance = entrance.min(at);
            true
        };
        if let Some(a) = c.audio {
            return (0, usize::from(a.gain > 0. && audible(c.start, end)));
        }
        let notes = c
            .notes
            .iter()
            .filter(|n| {
                let start = c.start + n.start;
                let attack = onset(start, swing);
                n.velocity > 0.
                    && attack < end
                    && self.overlaps(start, start + n.length)
                    && audible(attack, (attack + n.length).min(end))
            })
            .count();
        (notes, 0)
    }

    pub fn phrases<'a>(&'a self, project: &'a Project) -> impl Iterator<Item = Phrase<'a>> {
        let solo = project.tracks.iter().any(|t| t.solo);
        project
            .tracks
            .iter()
            .filter(move |t| !t.muted && (!solo || t.solo) && project.master > 0.)
            .flat_map(move |track| {
                let rises: Vec<_> = track
                    .curve(Param::Gain)
                    .into_iter()
                    .flat_map(|line| line.points.windows(2))
                    .filter(|p| p[0].value == 0. && p[1].value > 0.)
                    .map(|p| (p[0].beat, p[1].beat))
                    .collect();
                track.clips.iter().filter_map(move |clip| {
                    let mut entrance = f64::INFINITY;
                    let (notes, regions) =
                        self.events(track, clip, project.swing, &rises, &mut entrance);
                    entrance.is_finite().then_some(Phrase {
                        track,
                        clip,
                        entrance,
                        notes,
                        regions,
                    })
                })
            })
    }

    fn section(&self, project: &Project) -> Section {
        let mut section = Section::default();
        for phrase in self.phrases(project) {
            if section.name.is_empty() {
                section.name.clone_from(&phrase.clip.name);
            }
            section.notes += phrase.notes;
            section.regions += phrase.regions;
            if section.layers.last() == Some(&phrase.track.id) {
                let first = section.entrances.last_mut().unwrap();
                *first = first.min(phrase.entrance);
            } else {
                section.layers.push(phrase.track.id);
                section.entrances.push(phrase.entrance);
            }
        }
        if section.layers.is_empty() {
            section.name = "Rest".into();
        }
        section
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Section {
    pub name: String,
    pub layers: Vec<u64>,
    pub notes: usize,
    pub regions: usize,
    #[serde(skip)]
    entrances: Vec<f64>,
}

impl Section {
    fn opening(&self) -> impl Iterator<Item = u64> {
        let first = self.entrances.iter().copied().fold(f64::INFINITY, f64::min);
        self.layers
            .iter()
            .zip(&self.entrances)
            .filter_map(move |(&id, &at)| (at <= first + 1. / 16.).then_some(id))
    }
}

#[derive(Debug, Serialize)]
pub struct Layer {
    pub track: u64,
    pub name: String,
    pub instrument: Instrument,
    pub part: Part,
    pub muted: bool,
    pub solo: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Rhythm,
    Bass,
    Chords,
    Melody,
    Audio,
    Empty,
}

fn part(t: &Track) -> Part {
    let mut notes = 0;
    let mut low = 0;
    let mut held = 0.;
    let mut span = 0.;
    for c in t.clips.iter().filter(|c| !c.muted && !c.notes.is_empty()) {
        span += c.length;
        for n in &c.notes {
            notes += 1;
            low += usize::from(n.pitch < 48);
            held += n.length;
        }
    }
    if notes == 0 && t.clips.iter().all(|c| c.audio.is_none()) {
        Part::Empty
    } else if notes == 0 {
        Part::Audio
    } else if t.patch.instrument == Instrument::Kit {
        Part::Rhythm
    } else if matches!(t.patch.instrument, Instrument::Bass | Instrument::Sub)
        || low * 3 >= notes * 2
    {
        Part::Bass
    } else if held > span * 1.1 || t.patch.instrument == Instrument::Pad {
        Part::Chords
    } else {
        Part::Melody
    }
}

#[derive(Debug, Serialize)]
pub struct Chart {
    pub bars: u16,
    pub original: Vec<Block>,
    pub sections: Vec<Section>,
    pub layers: Vec<Layer>,
    pub shape: &'static str,
    pub suggested: Vec<Block>,
    pub roles: Vec<String>,
    pub looping: bool,
    pub start_with_suggestion: bool,
}

pub fn chart(project: &Project, bars: Option<u16>) -> Result<Chart> {
    let last = project
        .tracks
        .iter()
        .flat_map(|t| {
            t.clips.iter().map(|c| c.start + c.length).chain(
                t.automation
                    .iter()
                    .filter_map(|a| a.points.last().map(|p| p.beat)),
            )
        })
        .fold(0., f64::max);
    let automatic = bars.is_none();
    let use_loop = automatic
        && project.looping
        && (project.loop_start == 0. || project.loop_start >= 0.0625)
        && (0.25..=32.).contains(&(project.loop_end - project.loop_start))
        && last <= project.loop_end + EPS
        && project.tracks.iter().all(|t| {
            t.clips.iter().all(|c| c.start >= project.loop_start)
                && t.automation.iter().all(|a| {
                    a.points
                        .first()
                        .is_none_or(|p| p.beat >= project.loop_start)
                })
        });
    let (first, last) = if use_loop {
        (project.loop_start, project.loop_end)
    } else {
        (0., last)
    };
    let min = project
        .bars_until(project.length)
        .div_ceil(MAX_BLOCKS)
        .min(u16::MAX as usize) as u16;
    let span = last - first;
    let short = span <= 32. + EPS;
    let auto = if span <= 4. + EPS || span <= 8. + EPS && project.tracks.len() == 1 {
        1
    } else if span <= 8. + EPS || span <= 16. + EPS && project.tracks.len() == 1 {
        2
    } else if short || project.length <= 128. {
        4
    } else {
        8
    };
    let bars = bars.unwrap_or(auto.max(min));
    ensure!(
        bars >= min,
        "Choose at least {min} bars per section (up to {MAX_BLOCKS} sections)."
    );
    let mut original = Vec::new();
    let mut start = 0.;
    let trim = automatic && short && last >= 0.25;
    while start < project.length {
        let mut end = if start < first {
            first
        } else {
            let bar = project.measure(start);
            let at = project.bar_start(bar.index + bars as usize);
            at + (start - bar.start).min(project.measure(at).end - at)
        };
        if end - start < 0.0625 {
            end = project.measure(start + 0.0625).end;
        }
        if trim && start < last && end > last - 0.25 {
            end = last;
        }
        if project.length - end < 0.0625 || original.len() == MAX_BLOCKS - 1 {
            end = project.length;
        }
        original.push(Block {
            start,
            beats: end - start,
            mute: vec![],
        });
        start = end;
    }
    let sections: Vec<_> = original.iter().map(|b| b.section(project)).collect();
    let mut chart = Chart {
        bars,
        original,
        sections,
        layers: project
            .tracks
            .iter()
            .map(|t| Layer {
                track: t.id,
                name: t.name.clone(),
                instrument: t.patch.instrument,
                part: part(t),
                muted: t.muted,
                solo: t.solo,
            })
            .collect(),
        shape: "Reprise",
        suggested: vec![],
        roles: vec![],
        looping: project.looping,
        start_with_suggestion: false,
    };
    let Some(peak) = chart
        .sections
        .iter()
        .enumerate()
        .max_by_key(|(_, s)| (s.layers.len(), s.notes + s.regions))
        .filter(|(_, s)| !s.layers.is_empty())
        .map(|(i, _)| i)
    else {
        anyhow::bail!("Add a phrase first, or check mute, solo and gain.");
    };
    let begin = usize::from(first > 0.);
    let end = chart.original.partition_point(|b| b.start < last - EPS);
    if short
        && (1..=2).contains(&(end - begin))
        && chart.sections[begin..end]
            .iter()
            .all(|s| !s.layers.is_empty())
    {
        chart.arc(begin, end - 1);
    } else {
        chart.reprise(project.length, peak);
    }
    Ok(chart)
}

impl Chart {
    fn arc(&mut self, first: usize, other: usize) {
        self.start_with_suggestion = true;
        self.shape = "Song arc";
        let recipe = [
            (first, "Intro"),
            (first, "Groove"),
            (other, "Band"),
            (first, "Break"),
            (other, "Lift"),
            (first, "Return"),
            (other, "Coda"),
        ];
        for (i, (source, role)) in recipe.into_iter().enumerate() {
            let mut block = self.original[source].clone();
            let active = &self.sections[source].layers;
            let rhythm = |id| {
                self.layers
                    .iter()
                    .any(|l| l.track == id && matches!(l.part, Part::Rhythm | Part::Bass))
            };
            let lead = self
                .layers
                .iter()
                .filter(|l| active.contains(&l.track))
                .max_by_key(|l| match l.part {
                    Part::Melody => 3,
                    Part::Audio => 2,
                    Part::Chords => 1,
                    _ => 0,
                })
                .unwrap()
                .track;
            let bed = self.sections[source]
                .opening()
                .min_by_key(|&id| (id == lead, rhythm(id)))
                .unwrap();
            let has_rhythm =
                active.iter().any(|&id| rhythm(id)) && active.iter().any(|&id| !rhythm(id));
            for &id in active {
                let keep = match i {
                    0 => id == bed,
                    1 => active.len() == 2 || id != lead,
                    3 if !has_rhythm => id == lead,
                    3 => rhythm(id),
                    4 if !has_rhythm => id != lead,
                    4 => !rhythm(id),
                    6 => id == lead,
                    _ => true,
                };
                if !keep {
                    block.mute.push(id);
                }
            }
            if block.mute.len() == active.len() {
                block.mute.clear();
            }
            self.suggested.push(block);
            self.roles.push(role.into());
        }
        if self.suggested.iter().all(|b| b.mute.is_empty()) {
            self.shape = "Refrain";
            let indices = [first, other, first, first, other, first, other, other]
                .into_iter()
                .take(if first == other { 2 } else { 8 });
            self.suggested = indices.clone().map(|i| self.original[i].clone()).collect();
            self.roles = indices.map(|i| self.sections[i].name.clone()).collect();
        }
    }

    fn reprise(&mut self, beats: f64, peak: usize) {
        self.suggested.clone_from(&self.original);
        self.roles = self.sections.iter().map(|s| s.name.clone()).collect();
        let end = self.original.len() - 1;
        let before = self
            .sections
            .iter()
            .enumerate()
            .skip(end / 2)
            .take(end - end / 2)
            .filter(|(i, _)| *i != peak && *i != peak + 1)
            .min_by_key(|(_, s)| (s.layers.len(), s.notes + s.regions))
            .map_or(end, |(i, _)| i);
        if end + 1 < MAX_BLOCKS && beats + self.original[peak].beats <= MAX_BEATS {
            self.suggested.insert(before, self.original[peak].clone());
            self.roles.insert(before, "Reprise".into());
        } else if end > 0 {
            let i = if before == peak {
                (peak + 1) % (end + 1)
            } else {
                before
            };
            self.suggested.swap(i, peak);
            self.roles.swap(i, peak);
            self.shape = "Swap";
        }
    }
}
