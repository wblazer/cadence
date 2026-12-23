//! Repeats that remember which notes belong together, so a change can be carried to all of them
//! without flattening what each one does differently.
//!
//! This is session memory. A project never contains it, and every change it makes is ordinary
//! notes in an ordinary take.
use crate::{review::words, *};
use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

#[cfg(test)]
mod tests;

pub const MAX_PHRASE_NOTES: usize = 256;
pub const MAX_REPEATS: usize = 128;
const MAX_LINKED: usize = 8192;
const MAX_PHRASES: usize = 64;
/// How far a note may sit from its place in the phrase and still be recognized while linking.
const NEAR: f64 = 0.2;
const SAME: f64 = 1e-6;
/// Longer than the undo history, so a step that can still be undone is never dropped.
const STEPS: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Field {
    Pitch,
    Start,
    Length,
    Velocity,
    Added,
    Removed,
}

const FIELDS: [Field; 4] = [Field::Pitch, Field::Start, Field::Length, Field::Velocity];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Pick {
    pub note: u64,
    pub field: Field,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(inline)]
pub enum PhraseAction {
    Link {
        clip: u64,
        start: Option<f64>,
        beats: Option<f64>,
        #[serde(default)]
        clips: Vec<u64>,
        name: Option<String>,
    },
    Copy {
        clip: u64,
        start: Option<f64>,
        beats: Option<f64>,
        copies: usize,
        name: Option<String>,
    },
    Carry {
        phrase: u64,
        repeat: usize,
        only: Option<Vec<Pick>>,
    },
    Pitch {
        phrase: u64,
        note: u64,
        #[schemars(range(max = 127))]
        pitch: u8,
    },
    Unlink {
        phrase: u64,
    },
}

/// A note as the phrase sees it: its start counts from the start of the repeat.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Shape {
    pub start: f64,
    pub length: f64,
    pub pitch: u8,
    pub velocity: f32,
}

impl Shape {
    fn of(n: &Note, at: f64) -> Self {
        Self {
            start: n.start - at,
            length: n.length,
            pitch: n.pitch,
            velocity: n.velocity,
        }
    }

    fn same(&self, other: &Self, field: Field) -> bool {
        match field {
            Field::Pitch => self.pitch == other.pitch,
            Field::Start => (self.start - other.start).abs() < SAME,
            Field::Length => (self.length - other.length).abs() < SAME,
            Field::Velocity => (self.velocity - other.velocity).abs() < 1e-5,
            Field::Added | Field::Removed => true,
        }
    }

    fn matches(&self, other: &Self) -> bool {
        FIELDS.iter().all(|&f| self.same(other, f))
    }

    fn set(&mut self, other: &Self, field: Field) {
        match field {
            Field::Pitch => self.pitch = other.pitch,
            Field::Start => self.start = other.start,
            Field::Length => self.length = other.length,
            Field::Velocity => self.velocity = other.velocity,
            Field::Added | Field::Removed => {}
        }
    }

    fn covers(&self, other: &Self) -> bool {
        self.pitch == other.pitch
            && self.start < other.start + other.length - SAME
            && other.start < self.start + self.length - SAME
    }
}

#[derive(Clone, Copy, Debug)]
struct Repeat {
    clip: u64,
    at: f64,
}

#[derive(Clone, Debug)]
struct Slot {
    shape: Shape,
    notes: Vec<Option<u64>>,
}

#[derive(Clone, Debug, Default)]
struct State {
    repeats: Vec<Repeat>,
    slots: Vec<Slot>,
}

#[derive(Clone, Debug)]
struct Phrase {
    id: u64,
    name: String,
    beats: f64,
    author: Author,
    /// What the repeats share after each carry, by the history entry that made it so.
    steps: Vec<(u64, Arc<State>)>,
}

#[derive(Default)]
pub struct Phrases {
    list: Vec<Phrase>,
    last: u64,
}

/// What Keep makes true of the links.
pub(crate) struct Step {
    phrase: Phrase,
    state: Arc<State>,
    pub(crate) kept: Vec<Kept>,
    pub(crate) lines: Vec<String>,
}

/// A change that stopped at one repeat because it would have replaced something there.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Kept {
    pub repeat: usize,
    pub note: Option<u64>,
    pub field: Field,
    pub at: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Difference {
    pub note: u64,
    pub field: Field,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Here,
    /// Its notes are deleted. Undo brings it back.
    Gone,
    /// A split or move left its notes in more than one clip.
    Apart,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RepeatView {
    pub repeat: usize,
    pub clip: u64,
    pub start: f64,
    pub song_beat: f64,
    pub at: String,
    pub state: Presence,
    pub different: Vec<Difference>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PhraseView {
    pub phrase: u64,
    pub name: String,
    pub author: Author,
    pub beats: f64,
    pub note_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<Shape>,
    pub repeats: Vec<RepeatView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pending {
    pub label: String,
    pub lines: Vec<String>,
    pub kept: Vec<Kept>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PhrasesView {
    pub phrases: Vec<PhraseView>,
    pub pending: Option<Pending>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    pub clip: u64,
    pub start: f64,
    pub beats: f64,
    pub notes: usize,
    pub repeats: usize,
    /// Repeats, other than the chosen one, that already differ from it.
    pub different: usize,
    pub linked: Option<u64>,
}

struct Index<'a> {
    project: &'a Project,
    clips: HashMap<u64, (&'a Track, &'a Clip)>,
    notes: HashMap<u64, (u64, &'a Note)>,
}

impl<'a> Index<'a> {
    fn new(project: &'a Project) -> Self {
        let mut clips = HashMap::new();
        let mut notes = HashMap::new();
        for track in &project.tracks {
            for clip in &track.clips {
                clips.insert(clip.id, (track, clip));
                notes.extend(clip.notes.iter().map(|n| (n.id, (clip.id, n))));
            }
        }
        Self {
            project,
            clips,
            notes,
        }
    }

    fn presence(&self, state: &State, i: usize) -> Presence {
        let repeat = state.repeats[i];
        let mut here = false;
        for id in state.slots.iter().filter_map(|s| s.notes[i]) {
            match self.notes.get(&id) {
                Some((clip, _)) if *clip == repeat.clip => here = true,
                Some(_) => return Presence::Apart,
                None => {}
            }
        }
        if here { Presence::Here } else { Presence::Gone }
    }

    fn shape(&self, state: &State, slot: usize, i: usize) -> Option<Shape> {
        let (_, note) = self.notes.get(&state.slots[slot].notes[i]?)?;
        Some(Shape::of(note, state.repeats[i].at))
    }

    fn name(&self, clip: u64, pitch: u8) -> String {
        words::pitch(self.clips[&clip].0, pitch)
    }

    fn stamp(&self, repeat: Repeat, start: f64) -> String {
        let from = self.clips.get(&repeat.clip).map_or(0., |(_, c)| c.start);
        self.project.stamp((from + repeat.at + start).max(0.))
    }

    /// Notes inside a repeat that no slot of the phrase owns.
    fn extra(&self, state: &State, i: usize, beats: f64) -> Vec<&'a Note> {
        let repeat = state.repeats[i];
        let owned: HashSet<_> = state
            .slots
            .iter()
            .flat_map(|s| s.notes.iter().flatten())
            .collect();
        self.clips[&repeat.clip]
            .1
            .notes
            .iter()
            .filter(|n| {
                n.start >= repeat.at - SAME
                    && n.start < repeat.at + beats - SAME
                    && !owned.contains(&n.id)
            })
            .collect()
    }

    fn different(&self, state: &State, i: usize, beats: f64) -> Vec<Difference> {
        if self.presence(state, i) != Presence::Here {
            return vec![];
        }
        let repeat = state.repeats[i];
        let mut out = vec![];
        for (k, slot) in state.slots.iter().enumerate() {
            let Some(id) = slot.notes[i] else {
                continue;
            };
            let name = self.name(repeat.clip, slot.shape.pitch);
            let Some(now) = self.shape(state, k, i) else {
                out.push(Difference {
                    note: id,
                    field: Field::Removed,
                    text: format!("{name} left out"),
                });
                continue;
            };
            for field in FIELDS.into_iter().filter(|&f| !now.same(&slot.shape, f)) {
                let was = slot.shape;
                let text = match field {
                    Field::Pitch => format!("{name} → {}", self.name(repeat.clip, now.pitch)),
                    Field::Start => {
                        let by = now.start - was.start;
                        let way = if by < 0. { "earlier" } else { "later" };
                        format!("{name} {} {way}", small(by.abs()))
                    }
                    Field::Length => format!(
                        "{name} length {}",
                        words::pair(was.length, now.length, 2, words::plain)
                    ),
                    _ => format!(
                        "{name} {}",
                        words::pair(
                            words::exact(was.velocity),
                            words::exact(now.velocity),
                            0,
                            words::percent
                        )
                    ),
                };
                out.push(Difference {
                    note: id,
                    field,
                    text,
                });
            }
        }
        for n in self.extra(state, i, beats) {
            out.push(Difference {
                note: n.id,
                field: Field::Added,
                text: format!("{} added", self.name(repeat.clip, n.pitch)),
            });
        }
        out
    }

    fn view(&self, phrase: &Phrase, state: &State, full: bool) -> Option<PhraseView> {
        let repeats: Vec<_> = (0..state.repeats.len())
            .map(|i| {
                let repeat = state.repeats[i];
                let clip = self.clips.get(&repeat.clip);
                RepeatView {
                    repeat: i + 1,
                    clip: repeat.clip,
                    start: repeat.at,
                    song_beat: clip.map_or(0., |(_, c)| c.start) + repeat.at,
                    at: self.stamp(repeat, 0.),
                    state: self.presence(state, i),
                    different: self.different(state, i, phrase.beats),
                    notes: if full {
                        state
                            .slots
                            .iter()
                            .map(|s| s.notes[i].unwrap_or(0))
                            .collect()
                    } else {
                        vec![]
                    },
                }
            })
            .collect();
        Some(PhraseView {
            phrase: phrase.id,
            name: phrase.name.clone(),
            author: phrase.author,
            beats: phrase.beats,
            note_count: state.slots.len(),
            shared: if full {
                state.slots.iter().map(|s| s.shape).collect()
            } else {
                vec![]
            },
            repeats,
        })
    }
}

fn small(v: f64) -> String {
    let text = words::plain(v, 2);
    if text == "0" {
        words::plain(v, 6)
    } else {
        text
    }
}

/// Pairs notes of one pitch with their places in the phrase, in order, so a run of the same note
/// never crosses over. Leaving a note unpaired costs more than any pairing within reach.
fn align(places: &[f64], notes: &[f64]) -> Vec<Option<usize>> {
    let (n, m) = (places.len(), notes.len());
    let width = m + 1;
    let mut cost = vec![0_f64; (n + 1) * width];
    for i in 0..=n {
        for j in 0..=m {
            if i + j == 0 {
                continue;
            }
            let mut best = f64::INFINITY;
            if i > 0 {
                best = cost[(i - 1) * width + j] + 0.5;
            }
            if j > 0 {
                best = best.min(cost[i * width + j - 1] + 0.5);
            }
            if i > 0 && j > 0 {
                let off = (places[i - 1] - notes[j - 1]).abs();
                if off <= NEAR + SAME {
                    best = best.min(cost[(i - 1) * width + j - 1] + off / NEAR * 0.99);
                }
            }
            cost[i * width + j] = best;
        }
    }
    let mut out = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        let here = cost[i * width + j];
        let off = (places[i - 1] - notes[j - 1]).abs();
        if off <= NEAR + SAME && here == cost[(i - 1) * width + j - 1] + off / NEAR * 0.99 {
            out[i - 1] = Some(j - 1);
            i -= 1;
            j -= 1;
        } else if here == cost[(i - 1) * width + j] + 0.5 {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out
}

/// Splits a long run into stretches no pairing can cross, then aligns each one.
fn align_run(places: &[f64], notes: &[f64]) -> Result<Vec<Option<usize>>> {
    let mut out = Vec::with_capacity(places.len());
    let (mut i, mut j) = (0, 0);
    while i < places.len() || j < notes.len() {
        let (from, to) = (i, j);
        let first = |i: usize, j: usize| {
            let place = places.get(i).copied().unwrap_or(f64::INFINITY);
            place.min(notes.get(j).copied().unwrap_or(f64::INFINITY))
        };
        let mut edge = first(i, j);
        while first(i, j) <= edge + NEAR + 2. * SAME {
            edge = first(i, j);
            if places.get(i).is_some_and(|&p| p <= edge) {
                i += 1;
            } else {
                j += 1;
            }
        }
        ensure!(
            (i - from + 1) * (j - to + 1) <= 4_000_000,
            "Too many repeated notes to match here · Choose fewer bars"
        );
        let pairs = align(&places[from..i], &notes[to..j]);
        out.extend(pairs.into_iter().map(|p| p.map(|k| k + to)));
    }
    Ok(out)
}

struct Span<'a> {
    clip: &'a Clip,
    track: &'a Track,
    start: f64,
    beats: f64,
    notes: Vec<&'a Note>,
}

impl<'a> Span<'a> {
    fn new(project: &'a Project, id: u64, start: Option<f64>, beats: Option<f64>) -> Result<Self> {
        let (track, clip) = project.clip(id).with_context(|| format!("No clip {id}"))?;
        ensure!(clip.audio.is_none(), "Choose a clip with notes, not audio");
        let start = start.unwrap_or(0.);
        let beats = beats.unwrap_or(clip.length - start);
        ensure!(
            start >= 0. && beats >= 0.25 && start + beats <= clip.length + SAME,
            "Choose at least a quarter beat inside “{}”",
            clip.name
        );
        let mut notes: Vec<_> = clip
            .notes
            .iter()
            .filter(|n| n.start >= start - SAME && n.start < start + beats - SAME)
            .collect();
        notes.sort_by(|a, b| {
            a.start
                .total_cmp(&b.start)
                .then(a.pitch.cmp(&b.pitch))
                .then(a.id.cmp(&b.id))
        });
        ensure!(!notes.is_empty(), "There are no notes in that phrase");
        ensure!(
            notes.len() <= MAX_PHRASE_NOTES,
            "A phrase holds up to {MAX_PHRASE_NOTES} notes · Choose fewer bars"
        );
        Ok(Self {
            clip,
            track,
            start,
            beats,
            notes,
        })
    }

    fn whole(&self) -> bool {
        self.start < SAME && self.beats >= self.clip.length - SAME
    }

    fn state(&self) -> State {
        State {
            repeats: vec![Repeat {
                clip: self.clip.id,
                at: self.start,
            }],
            slots: self
                .notes
                .iter()
                .map(|n| Slot {
                    shape: Shape::of(n, self.start),
                    notes: vec![Some(n.id)],
                })
                .collect(),
        }
    }

    fn targets(&self, project: &'a Project, clips: &[u64]) -> Result<Vec<&'a Clip>> {
        if clips.is_empty() {
            let near = self.track.clips.iter().filter(|c| c.audio.is_none());
            return Ok(if self.whole() {
                near.collect()
            } else {
                vec![self.clip]
            });
        }
        let mut seen = HashSet::new();
        let mut out = vec![];
        for &id in clips.iter().chain([&self.clip.id]) {
            let (_, clip) = project.clip(id).with_context(|| format!("No clip {id}"))?;
            ensure!(clip.audio.is_none(), "“{}” is audio", clip.name);
            if seen.insert(id) {
                out.push(clip);
            }
        }
        Ok(out)
    }

    /// Every repeat of this phrase, each note paired with the one it repeats.
    fn find(
        &self,
        project: &Project,
        clips: &[u64],
        taken: impl Fn(u64, f64, f64) -> bool,
    ) -> Result<State> {
        let mut found = vec![];
        for clip in self.targets(project, clips)? {
            let first = (self.start / self.beats + SAME).floor();
            let mut places = vec![];
            for k in 0.. {
                let at = self.start + (k as f64 - first) * self.beats;
                if at + self.beats > clip.length + SAME {
                    break;
                }
                ensure!(
                    k < 4096,
                    "That phrase is too short for a clip this long · Choose more bars"
                );
                let itself = clip.id == self.clip.id && (at - self.start).abs() < SAME;
                if !itself && !taken(clip.id, at, self.beats) {
                    places.push(at);
                }
            }
            let pairs = self.pair(clip, &places)?;
            let before = found.len();
            for (at, notes) in places.into_iter().zip(pairs) {
                if notes.iter().flatten().count() * 2 >= self.notes.len() {
                    found.push((clip.start + at, Repeat { clip: clip.id, at }, notes));
                }
            }
            ensure!(
                clips.is_empty() || clip.id == self.clip.id || found.len() > before,
                "“{}” doesn’t repeat this phrase",
                clip.name
            );
        }
        found.push((
            self.clip.start + self.start,
            Repeat {
                clip: self.clip.id,
                at: self.start,
            },
            self.notes.iter().map(|n| Some(n.id)).collect(),
        ));
        ensure!(
            found.len() <= MAX_REPEATS && found.len() * self.notes.len() <= MAX_LINKED,
            "That is {} repeats of {} notes, too many to link at once · Choose a longer phrase or fewer clips",
            found.len(),
            self.notes.len()
        );
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.clip.cmp(&b.1.clip)));
        let mut state = State {
            repeats: found.iter().map(|f| f.1).collect(),
            slots: vec![],
        };
        for (k, n) in self.notes.iter().enumerate() {
            state.slots.push(Slot {
                shape: Shape::of(n, self.start),
                notes: found.iter().map(|f| f.2[k]).collect(),
            });
        }
        Ok(state)
    }

    fn pair(&self, clip: &Clip, places: &[f64]) -> Result<Vec<Vec<Option<u64>>>> {
        let own: HashSet<_> = self.notes.iter().map(|n| n.id).collect();
        let mut left: BTreeMap<u8, Vec<&Note>> = BTreeMap::new();
        for n in clip.notes.iter().filter(|n| !own.contains(&n.id)) {
            left.entry(n.pitch).or_default().push(n);
        }
        let mut out = vec![vec![None; self.notes.len()]; places.len()];
        let mut used = HashSet::new();
        let pitches: std::collections::BTreeSet<_> = self.notes.iter().map(|n| n.pitch).collect();
        for pitch in pitches {
            let Some(notes) = left.get_mut(&pitch) else {
                continue;
            };
            notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
            let mut wanted = vec![];
            for (w, at) in places.iter().enumerate() {
                for (k, n) in self
                    .notes
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.pitch == pitch)
                {
                    wanted.push((at + n.start - self.start, w, k));
                }
            }
            wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
            let at: Vec<_> = wanted.iter().map(|w| w.0).collect();
            let have: Vec<_> = notes.iter().map(|n| n.start).collect();
            for ((_, w, k), pair) in wanted.into_iter().zip(align_run(&at, &have)?) {
                if let Some(j) = pair {
                    out[w][k] = Some(notes[j].id);
                    used.insert(notes[j].id);
                }
            }
        }
        // A note already at another pitch still belongs if nothing else could stand in its place.
        for (w, at) in places.iter().enumerate() {
            let paired = out[w].iter().flatten().count();
            if paired * 2 < self.notes.len() || paired == self.notes.len() {
                continue;
            }
            let spare: Vec<_> = clip
                .notes
                .iter()
                .filter(|n| {
                    !used.contains(&n.id)
                        && !own.contains(&n.id)
                        && n.start > at - 0.0625
                        && n.start < at + self.beats
                })
                .collect();
            let near = |n: &Note, k: usize| {
                (n.start - at - self.notes[k].start + self.start).abs() <= 0.0625
            };
            let open: Vec<_> = (0..self.notes.len())
                .filter(|&k| out[w][k].is_none())
                .collect();
            for &k in &open {
                let mut here = spare.iter().filter(|n| near(n, k));
                if let (Some(n), None) = (here.next(), here.next())
                    && !used.contains(&n.id)
                    && open.iter().filter(|&&other| near(n, other)).count() == 1
                {
                    out[w][k] = Some(n.id);
                    used.insert(n.id);
                }
            }
        }
        Ok(out)
    }
}

struct Plan {
    label: String,
    edits: Vec<Edit>,
    state: State,
    kept: Vec<Kept>,
    lines: Vec<String>,
    repeats: usize,
}

#[derive(Clone, Copy)]
enum Revision<'a> {
    Carry {
        repeat: usize,
        only: Option<&'a [Pick]>,
    },
    Pitch {
        note: u64,
        pitch: u8,
    },
}

/// One note of one repeat on its way to a new shape.
struct Move {
    slot: usize,
    note: u64,
    was: Option<Shape>,
    want: Shape,
    fields: Vec<Field>,
}

impl Phrase {
    fn remember(&mut self, revision: u64, state: Arc<State>) {
        self.steps.push((revision, state));
        if self.steps.len() > STEPS {
            self.steps.remove(0);
        }
    }

    /// The newest state whose history entry isn't undone.
    fn state(&self, undone: &HashSet<u64>) -> Option<&Arc<State>> {
        let live = self.steps.iter().rev().find(|(r, _)| !undone.contains(r));
        live.map(|(_, state)| state)
    }

    fn carry_changes(
        &self,
        index: &Index,
        state: &State,
        from: usize,
        only: Option<&[Pick]>,
    ) -> Result<Vec<Difference>> {
        match index.presence(state, from) {
            Presence::Here => {}
            Presence::Gone => bail!("Repeat {} is deleted", from + 1),
            Presence::Apart => bail!(
                "Repeat {} was split into another clip · Unlink, then link the phrase again",
                from + 1
            ),
        }
        let mut chosen = index.different(state, from, self.beats);
        if let Some(only) = only {
            for pick in only {
                ensure!(
                    chosen
                        .iter()
                        .any(|d| (d.note, d.field) == (pick.note, pick.field)),
                    "Note {} has no such change in repeat {}",
                    pick.note,
                    from + 1
                );
            }
            chosen.retain(|d| {
                only.contains(&Pick {
                    note: d.note,
                    field: d.field,
                })
            });
        }
        ensure!(
            !chosen.is_empty(),
            "Repeat {} matches what the others share, so there is nothing to carry",
            from + 1
        );
        Ok(chosen)
    }

    fn revise(
        &self,
        project: &Project,
        state: &State,
        revision: Revision,
        next_id: u64,
    ) -> Result<Plan> {
        let index = Index::new(project);
        let (from, chosen, pitch) = match revision {
            Revision::Carry { repeat, only } => {
                ensure!(
                    (1..=state.repeats.len()).contains(&repeat),
                    "Choose repeat 1–{}",
                    state.repeats.len()
                );
                let from = repeat - 1;
                (from, self.carry_changes(&index, state, from, only)?, None)
            }
            Revision::Pitch { note, pitch } => {
                ensure!(pitch <= 127, "Pitch must be 0–127");
                let (slot, from) = state
                    .slots
                    .iter()
                    .find_map(|slot| {
                        let i = slot.notes.iter().position(|&n| n == Some(note))?;
                        Some((slot, i))
                    })
                    .with_context(|| format!("Note {note} is not linked to phrase {}", self.id))?;
                ensure!(
                    index.notes.contains_key(&note)
                        && index.presence(state, from) == Presence::Here,
                    "Note {note} is missing or its repeat was split · Choose a live linked note"
                );
                let clip = state.repeats[from].clip;
                let old = index.name(clip, slot.shape.pitch);
                ensure!(
                    pitch != slot.shape.pitch,
                    "The shared pitch is already {old}"
                );
                let change = Difference {
                    note,
                    field: Field::Pitch,
                    text: format!("{old} → {}", index.name(clip, pitch)),
                };
                (from, vec![change], Some(pitch))
            }
        };
        let targets: Vec<_> = (0..state.repeats.len())
            .filter(|&i| {
                (pitch.is_some() || i != from) && index.presence(state, i) == Presence::Here
            })
            .collect();
        ensure!(!targets.is_empty(), "No other repeats are left to carry to");

        let mut changes: BTreeMap<usize, Vec<Field>> = BTreeMap::new();
        let mut removed = vec![];
        let mut added = vec![];
        for d in &chosen {
            if d.field == Field::Added {
                let (_, note) = index.notes[&d.note];
                added.push((d.note, Shape::of(note, state.repeats[from].at)));
                continue;
            }
            let slot = state
                .slots
                .iter()
                .position(|s| s.notes[from] == Some(d.note))
                .context("That note is no longer linked")?;
            if d.field == Field::Removed {
                removed.push(slot);
            } else {
                changes.entry(slot).or_default().push(d.field);
            }
        }

        let mut next = state.clone();
        for (&k, fields) in &changes {
            if let Some(pitch) = pitch {
                next.slots[k].shape.pitch = pitch;
            } else {
                let source = index.shape(state, k, from).unwrap();
                for &f in fields {
                    next.slots[k].shape.set(&source, f);
                }
            }
        }
        for (id, shape) in &added {
            let mut notes = vec![None; state.repeats.len()];
            notes[from] = Some(*id);
            next.slots.push(Slot {
                shape: *shape,
                notes,
            });
        }

        let mut by_place: HashMap<(u64, u8), Vec<&Note>> = HashMap::new();
        for clip in targets
            .iter()
            .map(|&i| state.repeats[i].clip)
            .collect::<HashSet<_>>()
        {
            for n in &index.clips[&clip].1.notes {
                by_place.entry((clip, n.pitch)).or_default().push(n);
            }
        }
        let family: HashMap<u64, (usize, usize)> = state
            .slots
            .iter()
            .enumerate()
            .flat_map(|(k, s)| {
                let ids = s.notes.iter().enumerate();
                ids.filter_map(move |(i, id)| Some(((*id)?, (i, k))))
            })
            .collect();

        let mut free = next_id;
        let mut edits = vec![];
        let mut kept = vec![];
        let mut own = vec![];
        let mut touched = 0;
        for &i in &targets {
            let repeat = state.repeats[i];
            let clip = index.clips[&repeat.clip].1;
            let before = (edits.len(), kept.len());
            let mut keep = |note, field, start, text| {
                kept.push(Kept {
                    repeat: i + 1,
                    note,
                    field,
                    at: index.stamp(repeat, start),
                    text,
                });
            };
            let fits = |s: &Shape| {
                s.start + repeat.at >= -SAME
                    && s.length >= MIN_BEAT
                    && s.start + repeat.at + s.length <= clip.length + 1e-8
            };
            let mut moves: Vec<Move> = vec![];
            let mut local = vec![];
            for (&k, fields) in &changes {
                let shared = state.slots[k].shape;
                let new = next.slots[k].shape;
                let name = index.name(repeat.clip, shared.pitch);
                let Some(was) = index.shape(state, k, i) else {
                    keep(
                        None,
                        fields[0],
                        shared.start,
                        format!("{name} is left out here"),
                    );
                    continue;
                };
                let mut m = Move {
                    slot: k,
                    note: state.slots[k].notes[i].unwrap(),
                    was: Some(was),
                    want: was,
                    fields: vec![],
                };
                for &f in fields {
                    if was.same(&new, f) {
                        continue;
                    }
                    if was.same(&shared, f) {
                        m.want.set(&new, f);
                        m.fields.push(f);
                    } else {
                        local.push((m.note, was, f));
                    }
                }
                let placed = [Field::Start, Field::Length];
                if m.fields.iter().any(|f| placed.contains(f)) && !fits(&m.want) {
                    for f in placed.into_iter().filter(|f| m.fields.contains(f)) {
                        let text = format!("{name} would run outside the clip");
                        keep(Some(m.note), f, was.start, text);
                        m.want.set(&was, f);
                    }
                    m.fields.retain(|f| !placed.contains(f));
                }
                if !m.fields.is_empty() {
                    moves.push(m);
                }
            }
            for (n, (_, shape)) in added.iter().enumerate() {
                let slot = state.slots.len() + n;
                if !fits(shape) {
                    let name = index.name(repeat.clip, shape.pitch);
                    let text = format!("{name} would run outside the clip");
                    keep(None, Field::Added, shape.start, text);
                } else {
                    moves.push(Move {
                        slot,
                        note: free,
                        was: None,
                        want: *shape,
                        fields: vec![Field::Added],
                    });
                    free += 1;
                }
            }
            let mut drop = vec![];
            for &k in &removed {
                let shared = state.slots[k].shape;
                let Some(was) = index.shape(state, k, i) else {
                    continue;
                };
                let id = state.slots[k].notes[i].unwrap();
                if was.matches(&shared) {
                    drop.push(id);
                } else {
                    let name = index.name(repeat.clip, was.pitch);
                    let text = format!("{name} was changed here, so it stays");
                    keep(Some(id), Field::Removed, was.start, text);
                }
            }

            // Two notes of one pitch on top of each other cut each other off. Unless the phrase
            // itself does that, leave this repeat's own note alone.
            while let Some(hit) = moves.iter().position(|m| {
                let moving = m.fields.iter().any(|f| {
                    matches!(
                        f,
                        Field::Pitch | Field::Start | Field::Length | Field::Added
                    )
                });
                let clash = |id: u64, other: &Shape| {
                    let known = family.get(&id);
                    m.want.covers(other)
                        && !m.was.is_some_and(|w| w.covers(other))
                        && known.is_none_or(|&(r, k)| {
                            pitch.is_some()
                                || r != i
                                || !matches!(
                                    (index.shape(&next, m.slot, from), index.shape(state, k, from)),
                                    (Some(a), Some(b)) if a.covers(&b)
                                )
                        })
                };
                let still = by_place.get(&(repeat.clip, m.want.pitch));
                moving
                    && (still.into_iter().flatten().any(|n| {
                        n.id != m.note
                            && !drop.contains(&n.id)
                            && !moves.iter().any(|x| x.note == n.id)
                            && clash(n.id, &Shape::of(n, repeat.at))
                    }) || moves
                        .iter()
                        .any(|x| x.note != m.note && x.was.is_some() && clash(x.note, &x.want)))
            }) {
                let m = moves.remove(hit);
                let name = index.name(repeat.clip, m.want.pitch);
                let id = m.was.is_some().then_some(m.note);
                let text = format!("{name} already plays here");
                keep(id, m.fields[0], m.want.start, text);
            }

            let result = |id, was| moves.iter().find(|m| m.note == id).map_or(was, |m| m.want);
            for (note, was, field) in local {
                let now = result(note, was);
                let name = index.name(repeat.clip, now.pitch);
                let text = format!("{name} keeps its own {}", property(field));
                keep(Some(note), field, now.start, text);
            }
            for m in &moves {
                let start = (repeat.at + m.want.start).max(0.);
                if m.was.is_none() {
                    next.slots[m.slot].notes[i] = Some(m.note);
                    edits.push(Edit::AddNotes {
                        clip: repeat.clip,
                        notes: vec![NoteInput {
                            id: m.note,
                            start,
                            length: m.want.length,
                            pitch: m.want.pitch,
                            velocity: m.want.velocity,
                        }],
                    });
                    continue;
                }
                let has = |f| m.fields.contains(&f);
                edits.push(Edit::Note {
                    clip: repeat.clip,
                    note: m.note,
                    start: has(Field::Start).then_some(start),
                    length: has(Field::Length).then_some(m.want.length),
                    pitch: has(Field::Pitch).then_some(m.want.pitch),
                    velocity: has(Field::Velocity).then_some(m.want.velocity),
                });
            }
            if !drop.is_empty() {
                edits.push(Edit::RemoveNotes {
                    clip: repeat.clip,
                    notes: drop,
                });
            }
            touched += usize::from(edits.len() > before.0);
            let stopped = &kept[before.1..];
            for (k, slot) in state.slots.iter().enumerate() {
                let Some(now) = index.shape(state, k, i) else {
                    continue;
                };
                let mine: Vec<_> = FIELDS
                    .into_iter()
                    .filter(|&f| !now.same(&slot.shape, f) && !now.same(&next.slots[k].shape, f))
                    .filter(|&f| {
                        !stopped
                            .iter()
                            .any(|s| s.note == slot.notes[i] && s.field == f)
                    })
                    .map(|f| property(f).to_string())
                    .collect();
                if !mine.is_empty() {
                    let actual = result(slot.notes[i].unwrap(), now);
                    own.push(format!(
                        "{} · {} keeps its own {}",
                        index.stamp(repeat, actual.start),
                        index.name(repeat.clip, actual.pitch),
                        words::list(&mine)
                    ));
                }
            }
        }
        for &k in removed.iter().rev() {
            next.slots.remove(k);
        }
        ensure!(
            next.slots.len() <= MAX_PHRASE_NOTES
                && next.slots.len() * next.repeats.len() <= MAX_LINKED,
            "A phrase holds up to {MAX_PHRASE_NOTES} notes"
        );
        ensure!(
            edits.len() <= MAX_EDITS,
            "That is {} note changes, and one take holds {MAX_EDITS} · Carry fewer at once",
            edits.len()
        );
        let what = match chosen.as_slice() {
            [one] => one.text.clone(),
            many => format!("{} changes", many.len()),
        };
        let unit = if pitch.is_some() {
            "repeat"
        } else {
            "more repeat"
        };
        let label = format!("{what} in {}", words::count(touched, unit));
        let mut lines: Vec<_> = kept
            .iter()
            .map(|k| format!("{} · {}", k.at, k.text))
            .collect();
        lines.extend(own);
        let more = lines.len().saturating_sub(12);
        lines.truncate(12);
        if more > 0 {
            lines.push(format!("{more} more like these"));
        }
        Ok(Plan {
            label,
            edits,
            state: next,
            kept,
            lines,
            repeats: touched,
        })
    }
}

fn property(field: Field) -> &'static str {
    match field {
        Field::Pitch => "pitch",
        Field::Start => "timing",
        Field::Length => "length",
        Field::Velocity => "dynamics",
        Field::Added | Field::Removed => "notes",
    }
}

fn copies(project: &Project, span: &Span, whole: bool, count: usize, next_id: u64) -> Result<Plan> {
    let n = span.notes.len();
    ensure!(
        (1..MAX_REPEATS).contains(&count) && (count + 1) * n <= MAX_LINKED,
        "Make 1–{} copies",
        (MAX_LINKED / n - 1).min(MAX_REPEATS - 1)
    );
    let clip = span.clip;
    let mut state = span.state();
    let mut edits = vec![];
    let mut free = next_id;
    let mut id = || {
        free += 1;
        free - 1
    };
    let end = span.start + (count + 1) as f64 * span.beats;
    let reach = if whole {
        clip.start + clip.length * (count + 1) as f64
    } else {
        clip.start + end
    };
    ensure!(
        reach <= MAX_BEATS,
        "Those copies would pass the longest song"
    );
    let edge = clip.start + clip.length;
    if let Some(other) = span
        .track
        .clips
        .iter()
        .find(|c| c.id != clip.id && c.start < reach - SAME && c.start + c.length > edge + SAME)
    {
        bail!(
            "“{}” at {} is in the way · Move it or make fewer copies",
            other.name,
            project.stamp(other.start)
        );
    }
    let mut length = clip.length;
    if !whole {
        let from = span.start + span.beats;
        if let Some(n) = clip
            .notes
            .iter()
            .find(|n| n.start >= from - SAME && n.start < end - SAME)
        {
            bail!(
                "There are already notes at {} · Clear them, or link them instead",
                project.stamp(clip.start + n.start)
            );
        }
        ensure!(
            !clip
                .performance
                .iter()
                .any(|p| p.beat >= span.start && p.beat < end),
            "This phrase has wheel or touch data, which copies inside a clip would lose · Give the phrase its own clip and copy that"
        );
        if end > clip.length + SAME {
            length = end;
            edits.push(Edit::Clip {
                clip: clip.id,
                track: None,
                name: None,
                start: None,
                length: Some(length),
                muted: None,
                audio: None,
            });
        }
    }
    for k in 1..=count {
        let at = if whole {
            0.
        } else {
            span.start + k as f64 * span.beats
        };
        let into = if whole { id() } else { clip.id };
        let mut notes = Vec::with_capacity(n);
        for (note, slot) in span.notes.iter().zip(&mut state.slots) {
            let start = at + slot.shape.start.max(0.);
            let mut copy = NoteInput::from(**note);
            copy.id = id();
            copy.start = start;
            copy.length = note.length.min(length - start);
            slot.notes.push(Some(copy.id));
            notes.push(copy);
        }
        state.repeats.push(Repeat { clip: into, at });
        if !whole {
            edits.push(Edit::AddNotes { clip: into, notes });
            continue;
        }
        edits.push(Edit::AddClip {
            track: span.track.id,
            id: Some(into),
            name: Some(clip.name.clone()),
            start: clip.start + clip.length * k as f64,
            length: clip.length,
            notes,
        });
        if !clip.performance.is_empty() {
            edits.push(Edit::Performance {
                clip: into,
                points: clip.performance.clone(),
            });
        }
        if clip.muted {
            edits.push(Edit::Clip {
                clip: into,
                track: None,
                name: None,
                start: None,
                length: None,
                muted: Some(true),
                audio: None,
            });
        }
    }
    Ok(Plan {
        label: format!(
            "{count} linked {}",
            if count == 1 { "copy" } else { "copies" }
        ),
        edits,
        state,
        kept: vec![],
        lines: vec![],
        repeats: count,
    })
}

impl Phrases {
    fn add(&mut self, mut phrase: Phrase) -> u64 {
        self.last += 1;
        phrase.id = self.last;
        self.list.push(phrase);
        self.last
    }

    /// Links belong to one song. Another song may reuse the same IDs for other notes.
    pub(crate) fn clear(&mut self) {
        self.list.clear();
    }

    /// History entries that can never be redone take their steps with them.
    pub(crate) fn forget(&mut self, revisions: impl Iterator<Item = u64>) {
        if self.list.is_empty() {
            return;
        }
        let gone: HashSet<_> = revisions.collect();
        for p in &mut self.list {
            p.steps.retain(|(r, _)| !gone.contains(r));
        }
        self.list.retain(|p| !p.steps.is_empty());
    }

    pub(crate) fn detach_reused(&mut self, before: &Project, after: &Project, revision: u64) {
        if self.list.is_empty() {
            return;
        }
        let ids = |p: &Project| {
            p.tracks
                .iter()
                .flat_map(|t| &t.clips)
                .flat_map(|c| &c.notes)
                .map(|n| n.id)
                .collect::<HashSet<_>>()
        };
        let old = ids(before);
        let mut added = ids(after);
        added.retain(|id| !old.contains(id));
        if added.is_empty() {
            return;
        }
        for phrase in &mut self.list {
            let Some((_, state)) = phrase.steps.last() else {
                continue;
            };
            if state
                .slots
                .iter()
                .flat_map(|s| s.notes.iter().flatten())
                .any(|id| added.contains(id))
            {
                let mut next = (**state).clone();
                for id in next.slots.iter_mut().flat_map(|s| &mut s.notes) {
                    if id.is_some_and(|n| added.contains(&n)) {
                        *id = None;
                    }
                }
                phrase.remember(revision, Arc::new(next));
            }
        }
    }

    pub(crate) fn advance(&mut self, step: Step, revision: u64) {
        let Some(phrase) = self.list.iter_mut().find(|p| p.id == step.phrase.id) else {
            if step.phrase.id == 0 {
                let mut phrase = step.phrase;
                phrase.steps = vec![(revision, step.state)];
                self.add(phrase);
            }
            return;
        };
        phrase.remember(revision, step.state);
    }
}

impl Session {
    fn undone(&self) -> HashSet<u64> {
        self.redo_revisions().collect()
    }

    /// The links as they stand on the side being heard.
    pub fn phrases(&self, full: Option<u64>) -> PhrasesView {
        let step = self.variation().and_then(|v| Some((v, v.phrase.as_ref()?)));
        let pending = step.map(|(v, step)| Pending {
            label: v.entry.label.clone(),
            lines: step.lines.clone(),
            kept: step.kept.clone(),
        });
        let step = step
            .filter(|(v, _)| v.side == Side::B)
            .map(|(_, step)| step);
        if self.phrases.list.is_empty() && step.is_none() {
            return PhrasesView {
                phrases: vec![],
                pending,
            };
        }
        let undone = self.undone();
        let index = Index::new(self.project());
        let fresh = step.filter(|s| s.phrase.id == 0).map(|s| &s.phrase);
        let phrases = self
            .phrases
            .list
            .iter()
            .chain(fresh)
            .filter_map(|p| {
                let state = step
                    .filter(|s| s.phrase.id == p.id)
                    .map(|s| &s.state)
                    .or_else(|| p.state(&undone))?;
                let full = full.is_some_and(|id| id == 0 || id == p.id);
                index.view(p, state, full)
            })
            .collect();
        PhrasesView { phrases, pending }
    }

    fn linked(&self, clip: u64, start: f64, beats: f64) -> Option<u64> {
        let undone = self.undone();
        self.phrases.list.iter().find_map(|p| {
            let state = p.state(&undone)?;
            let hit = state.repeats.iter().any(|r| {
                r.clip == clip && r.at < start + beats - SAME && start < r.at + p.beats - SAME
            });
            hit.then_some(p.id)
        })
    }

    fn find_state(&self, span: &Span, clips: &[u64]) -> Result<State> {
        let undone = self.undone();
        let mut ranges: HashMap<u64, Vec<(f64, f64)>> = HashMap::new();
        let mut claimed = HashSet::new();
        for p in &self.phrases.list {
            if let Some(state) = p.state(&undone) {
                for r in &state.repeats {
                    ranges
                        .entry(r.clip)
                        .or_default()
                        .push((r.at, r.at + p.beats));
                }
                for slot in &state.slots {
                    claimed.extend(slot.notes.iter().flatten().copied());
                }
            }
        }
        let state = span.find(self.original(), clips, |clip, at, beats| {
            ranges.get(&clip).is_some_and(|rs| {
                rs.iter()
                    .any(|&(a, b)| a < at + beats - SAME && at < b - SAME)
            })
        })?;
        ensure!(
            !state
                .slots
                .iter()
                .flat_map(|s| s.notes.iter().flatten())
                .any(|id| claimed.contains(id)),
            "Some of these notes are already linked · Unlink them first"
        );
        Ok(state)
    }

    pub fn find_phrase(
        &self,
        clip: u64,
        start: Option<f64>,
        beats: Option<f64>,
        clips: &[u64],
    ) -> Result<Found> {
        let span = Span::new(self.original(), clip, start, beats)?;
        let state = self.find_state(&span, clips)?;
        let index = Index::new(self.original());
        let different = (0..state.repeats.len())
            .filter(|&i| {
                !index.different(&state, i, span.beats).is_empty()
                    || state.slots.iter().any(|s| s.notes[i].is_none())
            })
            .count();
        Ok(Found {
            clip,
            start: span.start,
            beats: span.beats,
            notes: span.notes.len(),
            repeats: state.repeats.len(),
            different,
            linked: self.linked(clip, span.start, span.beats),
        })
    }

    pub fn link_phrase(
        &mut self,
        clip: u64,
        start: Option<f64>,
        beats: Option<f64>,
        clips: &[u64],
        name: Option<String>,
        author: Author,
    ) -> Result<u64> {
        ensure!(
            self.variation().is_none(),
            "Keep or discard the take before linking"
        );
        let document = self.original().clone();
        let span = Span::new(&document, clip, start, beats)?;
        self.check_free(&span)?;
        let state = self.find_state(&span, clips)?;
        ensure!(
            state.repeats.len() > 1,
            "No repeats of that phrase found · Try another length, or make linked copies"
        );
        let phrase = described(&span, name, author, vec![(0, Arc::new(state))])?;
        self.links_changed();
        Ok(self.phrases.add(phrase))
    }

    fn check_free(&self, span: &Span) -> Result<()> {
        if let Some(id) = self.linked(span.clip.id, span.start, span.beats) {
            bail!("Those notes are already linked as phrase {id} · Unlink it first");
        }
        ensure!(
            self.phrases.list.len() < MAX_PHRASES,
            "Up to {MAX_PHRASES} linked phrases at once · Unlink one first"
        );
        Ok(())
    }

    pub fn unlink_phrase(&mut self, id: u64, author: Author) -> Result<()> {
        ensure!(
            self.variation().is_none(),
            "Keep or discard the take before unlinking"
        );
        let at = self.phrases.list.iter().position(|p| p.id == id);
        let at = at.with_context(|| format!("No linked phrase {id}"))?;
        ensure!(
            author == Author::You || self.phrases.list[at].author == Author::Agent,
            "The musician linked this phrase. Ask them to unlink it."
        );
        self.phrases.list.remove(at);
        self.links_changed();
        Ok(())
    }

    /// Stages linked copies as take B. Returns how many.
    pub fn copy_phrase(
        &mut self,
        clip: u64,
        start: Option<f64>,
        beats: Option<f64>,
        count: usize,
        name: Option<String>,
        author: Author,
    ) -> Result<usize> {
        let document = self.original().clone();
        let span = Span::new(&document, clip, start, beats)?;
        self.check_free(&span)?;
        let next = self.next_id().max(document.next_id());
        let plan = copies(
            &document,
            &span,
            beats.is_none() && span.whole(),
            count,
            next,
        )?;
        let phrase = described(&span, name, author, vec![])?;
        self.stage_phrase(phrase, plan, author)
    }

    /// Stages one repeat's changes in all the others as take B. Returns how many repeats change,
    /// or 0 when they already match and only the link needed to catch up.
    pub fn carry_phrase(
        &mut self,
        id: u64,
        repeat: usize,
        only: Option<&[Pick]>,
        author: Author,
    ) -> Result<usize> {
        self.revise_phrase(id, Revision::Carry { repeat, only }, author)
    }

    pub fn pitch_phrase(&mut self, id: u64, note: u64, pitch: u8, author: Author) -> Result<usize> {
        self.revise_phrase(id, Revision::Pitch { note, pitch }, author)
    }

    fn revise_phrase(&mut self, id: u64, revision: Revision, author: Author) -> Result<usize> {
        ensure!(
            self.variation().is_none(),
            "Keep or discard the current take first"
        );
        let undone = self.undone();
        let phrase = self.phrases.list.iter().find(|p| p.id == id);
        let phrase = phrase.with_context(|| format!("No linked phrase {id}"))?;
        let state = phrase.state(&undone).context("Those copies are undone")?;
        let document = self.original().clone();
        let next = self.next_id().max(document.next_id());
        let plan = phrase.revise(&document, state, revision, next)?;
        let mut phrase = phrase.clone();
        phrase.steps.clear();
        if plan.edits.is_empty() {
            if matches!(revision, Revision::Pitch { .. }) {
                if plan.kept.is_empty() {
                    bail!(
                        "All linked notes already have that pitch · Use carry to update the link"
                    );
                }
                bail!(
                    "No linked notes can change pitch here: {}",
                    words::few(&plan.lines, 3, "; ")
                );
            }
            ensure!(
                plan.kept.is_empty(),
                "Every other repeat keeps its own here: {}",
                words::few(&plan.lines, 3, "; ")
            );
            let step = Step {
                phrase,
                state: Arc::new(plan.state),
                kept: vec![],
                lines: vec![],
            };
            let revision = self.undoable().map_or(0, |e| e.revision);
            self.phrases.advance(step, revision);
            self.links_changed();
            return Ok(0);
        }
        self.stage_phrase(phrase, plan, author)
    }

    fn stage_phrase(&mut self, phrase: Phrase, plan: Plan, author: Author) -> Result<usize> {
        let label: String = plan.label.chars().take(64).collect();
        self.propose(&label, author, plan.edits, &[])?;
        self.attach(Step {
            phrase,
            state: Arc::new(plan.state),
            kept: plan.kept,
            lines: plan.lines,
        });
        Ok(plan.repeats)
    }
}

fn described(
    span: &Span,
    name: Option<String>,
    author: Author,
    steps: Vec<(u64, Arc<State>)>,
) -> Result<Phrase> {
    let name = name.unwrap_or_else(|| span.clip.name.clone());
    check_name(&name)?;
    Ok(Phrase {
        id: 0,
        name,
        beats: span.beats,
        author,
        steps,
    })
}
