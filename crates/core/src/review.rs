use crate::*;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

mod notes;
mod settings;
pub(crate) mod words;

pub use notes::{ClipReview, Edited, ExpressionReview, NoteReview, NoteTally, NoteValue};
use words::*;

const ROWS: usize = 48;
const MAX_ROWS: usize = 256;
const CLIPS: usize = 16;
const SETTINGS: usize = 160;
const LINES: usize = 12;
const OMISSIONS: usize = 24;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Notes,
    Expression,
    Clips,
    Audio,
    Tracks,
    Sound,
    Effects,
    Automation,
    Mix,
    Tempo,
    Song,
    Midi,
}

impl Domain {
    pub const ALL: [Self; 12] = [
        Self::Notes,
        Self::Expression,
        Self::Clips,
        Self::Audio,
        Self::Tracks,
        Self::Sound,
        Self::Effects,
        Self::Automation,
        Self::Mix,
        Self::Tempo,
        Self::Song,
        Self::Midi,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Notes => "notes",
            Self::Expression => "wheels and touch",
            Self::Clips => "clip placement",
            Self::Audio => "recordings",
            Self::Tracks => "track list",
            Self::Sound => "sounds",
            Self::Effects => "effects",
            Self::Automation => "automation",
            Self::Mix => "mix",
            Self::Tempo => "tempo/meter/swing",
            Self::Song => "song settings",
            Self::Midi => "MIDI setup",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReviewPage {
    pub clip: Option<u64>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Review {
    pub title: String,
    pub lines: Vec<String>,
    pub lines_omitted: usize,
    pub complete: bool,
    pub omitted: Vec<String>,
    pub changed: Vec<Domain>,
    pub unchanged: Vec<Domain>,
    pub notes: NoteTally,
    pub clips: Vec<ClipReview>,
    pub clips_total: usize,
    pub next_offset: Option<usize>,
    pub settings: Vec<SettingReview>,
    pub settings_total: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReviewBrief {
    pub title: String,
    pub lines: Vec<String>,
    pub lines_omitted: usize,
    pub changed: Vec<Domain>,
    pub unchanged: Vec<Domain>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SettingReview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<u64>,
    pub name: String,
    pub changes: Vec<String>,
}

struct Setting {
    track: Option<u64>,
    text: String,
}

struct Draft<'a> {
    a: &'a Project,
    b: &'a Project,
    changed: BTreeSet<Domain>,
    settings: Vec<Setting>,
    omitted: Vec<String>,
}

impl Draft<'_> {
    fn set(&mut self, domain: Domain, track: Option<u64>, text: impl Into<String>) {
        self.changed.insert(domain);
        self.settings.push(Setting {
            track,
            text: text.into(),
        });
    }

    fn name(&self, track: u64) -> String {
        self.b
            .track(track)
            .or_else(|| self.a.track(track))
            .map_or_else(|| format!("track {track}"), |t| t.name.clone())
    }
}

impl Session {
    pub fn review(&self, page: ReviewPage) -> Result<Option<Review>> {
        self.variation()
            .map(|v| Review::new(self.original(), &v.change.project, page))
            .transpose()
    }
}

impl Review {
    pub fn new(a: &Project, b: &Project, page: ReviewPage) -> Result<Self> {
        let limit = page.limit.unwrap_or(ROWS);
        ensure!(
            (1..=MAX_ROWS).contains(&limit),
            "limit must be 1–{MAX_ROWS}"
        );
        let mut draft = Draft {
            a,
            b,
            changed: BTreeSet::new(),
            settings: vec![],
            omitted: vec![],
        };
        settings::compare(&mut draft);
        let found = notes::compare(&mut draft);
        let clips_total = found.len();
        let offset = page.offset.unwrap_or(0);
        let (picked, next_offset) = if let Some(id) = page.clip {
            let one = found.iter().find(|c| c.id == id).cloned();
            let one = one
                .or_else(|| notes::same(a, b, id))
                .with_context(|| format!("No clip {id} in A or B"))?;
            draft
                .omitted
                .insert(0, format!("This page itemizes clip {id} only"));
            (vec![one], None)
        } else {
            let size = page.limit.map_or(CLIPS, |n| n.min(CLIPS));
            let end = offset.saturating_add(size).min(clips_total);
            let first = offset.min(clips_total);
            if first > 0 {
                draft
                    .omitted
                    .push(format!("{} before this page", count(first, "changed clip")));
            }
            if end < clips_total {
                draft.omitted.push(format!(
                    "{}, read with offset={end}",
                    count(clips_total - end, "more changed clip")
                ));
            }
            (
                found[first..end].to_vec(),
                (end < clips_total).then_some(end),
            )
        };
        let shares = share(
            &picked.iter().map(|c| c.rows_total()).collect::<Vec<_>>(),
            if page.clip.is_some() { limit } else { ROWS },
        );
        let mut clips = vec![];
        for (clip, size) in picked.iter().zip(shares) {
            let from = if page.clip.is_some() { offset } else { 0 };
            let row = clip.review(a, b, from, size);
            if from > 0 {
                draft.omitted.push(format!(
                    "{} before this page",
                    count(from.min(clip.rows_total()), "changed note")
                ));
            }
            if let Some(next) = row.next_offset {
                draft.omitted.push(format!(
                    "{} in “{}”, read with clip={} offset={next}",
                    count(row.rows_total - next, "more changed note"),
                    row.name,
                    row.clip
                ));
            }
            clips.push(row);
        }

        let unchanged: Vec<_> = Domain::ALL
            .into_iter()
            .filter(|d| !draft.changed.contains(d))
            .collect();
        let rest = remainder(&draft, &found, &unchanged);
        let groups = lines(&draft, &found);
        let wanted = groups.each_ref().map(Vec::len);
        let shares = share(&wanted, LINES - usize::from(rest.is_some()));
        let mut lines = vec![];
        for (group, size) in groups.into_iter().zip(shares) {
            lines.extend(group.into_iter().take(size));
        }
        let lines_omitted = wanted.iter().sum::<usize>() - lines.len();
        lines.extend(rest);

        let settings_total = draft.settings.len();
        if settings_total > SETTINGS {
            draft.omitted.push(format!(
                "{} beyond the first {SETTINGS}",
                count(settings_total - SETTINGS, "setting change")
            ));
        }
        let mut settings: Vec<SettingReview> = vec![];
        for item in draft.settings.iter().take(SETTINGS) {
            if settings.last().is_none_or(|s| s.track != item.track) {
                settings.push(SettingReview {
                    track: item.track,
                    name: item
                        .track
                        .map_or_else(|| "Song".into(), |id| draft.name(id)),
                    changes: vec![],
                });
            }
            settings.last_mut().unwrap().changes.push(item.text.clone());
        }
        let mut omitted = draft.omitted.clone();
        if omitted.len() > OMISSIONS {
            let extra = omitted.len() - OMISSIONS + 1;
            omitted.truncate(OMISSIONS - 1);
            omitted.push(format!(
                "{} not listed here",
                count(extra, "other omission")
            ));
        }
        let mut notes = NoteTally {
            before: a.note_count(),
            after: b.note_count(),
            ..Default::default()
        };
        found.iter().for_each(|c| notes.include(&c.tally));
        notes.settle();
        Ok(Self {
            title: title(&draft, &found, &notes),
            lines,
            lines_omitted,
            complete: omitted.is_empty(),
            omitted,
            changed: draft.changed.into_iter().collect(),
            unchanged,
            notes,
            clips,
            clips_total,
            next_offset,
            settings,
            settings_total,
        })
    }

    pub fn brief(self) -> ReviewBrief {
        ReviewBrief {
            title: self.title,
            lines: self.lines,
            lines_omitted: self.lines_omitted,
            changed: self.changed,
            unchanged: self.unchanged,
        }
    }
}

fn share(wanted: &[usize], budget: usize) -> Vec<usize> {
    let mut order: Vec<_> = (0..wanted.len()).collect();
    order.sort_by_key(|&i| wanted[i]);
    let mut given = vec![0; wanted.len()];
    let mut left = budget;
    for (seen, i) in order.into_iter().enumerate() {
        given[i] = wanted[i].min(left / (wanted.len() - seen));
        left -= given[i];
    }
    given
}

fn lines(draft: &Draft, found: &[notes::Pair]) -> [Vec<String>; 3] {
    let mut song = vec![];
    let mut mix: BTreeMap<usize, (u64, Vec<String>)> = BTreeMap::new();
    let mut order = BTreeMap::new();
    for (i, t) in draft.b.tracks.iter().chain(&draft.a.tracks).enumerate() {
        order.entry(t.id).or_insert(i);
    }
    for item in &draft.settings {
        match item.track {
            None => song.push(capital(&item.text)),
            Some(id) => mix
                .entry(order[&id])
                .or_insert((id, vec![]))
                .1
                .push(item.text.clone()),
        }
    }
    let mix = mix
        .into_values()
        .map(|(id, texts)| format!("{}: {}", draft.name(id), few(&texts, 4, ", ")))
        .collect();
    [song, notes::lines(draft, found), mix]
}

fn remainder(draft: &Draft, found: &[notes::Pair], unchanged: &[Domain]) -> Option<String> {
    let points: usize = found.iter().map(|c| c.kept_points()).sum();
    let kept = !draft.changed.contains(&Domain::Expression) && points > 0;
    if draft.changed.len() == 1 {
        let place = if found.len() == 1 {
            "this clip"
        } else {
            "these clips"
        };
        return Some(if kept {
            format!(
                "Everything else is identical, including {} in {place}",
                count(points, "wheel and touch point")
            )
        } else {
            "Everything else is identical".into()
        });
    }
    let names: Vec<_> = unchanged.iter().map(|d| d.label().to_owned()).collect();
    (!names.is_empty()).then(|| format!("Unchanged: {}", list(&names)))
}

fn title(draft: &Draft, found: &[notes::Pair], tally: &NoteTally) -> String {
    let mut parts = vec![];
    if draft.changed.len() == 1
        && let [only] = found
        && let [phrase] = only.phrases().as_slice()
    {
        return capital(phrase);
    }
    for (n, what) in [
        (tally.edited, "changed"),
        (tally.added, "added"),
        (tally.removed, "removed"),
        (tally.moved_in, "moved between clips"),
        (tally.renumbered, "rewritten unchanged"),
    ] {
        if n > 0 {
            parts.push(format!("{} {what}", count(n, "note")));
        }
    }
    let others: Vec<_> = draft
        .changed
        .iter()
        .filter(|d| **d != Domain::Notes || parts.is_empty())
        .map(|d| d.label().to_owned())
        .collect();
    capital(&match (parts.is_empty(), others.is_empty()) {
        (true, true) => "no difference".into(),
        (true, false) => format!("{} changed", list(&others)),
        (false, true) => parts.join(", "),
        (false, false) => format!("{}, plus {}", parts.join(", "), list(&others)),
    })
}

#[cfg(test)]
mod tests;
