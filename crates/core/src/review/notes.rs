use super::*;
use std::collections::HashMap;

mod audio;
mod curves;

const DETAILS: usize = 6;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edited {
    Unchanged,
    Edited,
    Added,
    Removed,
    Moved,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct NoteTally {
    pub before: usize,
    pub after: usize,
    pub edited: usize,
    pub added: usize,
    pub removed: usize,
    pub moved_in: usize,
    pub moved_out: usize,
    pub renumbered: usize,
    pub untouched: usize,
}

impl NoteTally {
    pub(super) fn include(&mut self, other: &Self) {
        self.edited += other.edited;
        self.added += other.added;
        self.removed += other.removed;
        self.moved_in += other.moved_in;
        self.moved_out += other.moved_out;
        self.renumbered += other.renumbered;
    }

    pub(super) fn settle(&mut self) {
        self.untouched =
            self.before - self.edited - self.removed - self.moved_out - self.renumbered;
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ExpressionReview {
    pub before: usize,
    pub after: usize,
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct NoteValue {
    pub start: f64,
    pub length: f64,
    pub pitch: u8,
    pub velocity: f64,
}

impl From<&Note> for NoteValue {
    fn from(n: &Note) -> Self {
        let Note {
            id: _,
            start,
            length,
            pitch,
            velocity,
        } = *n;
        Self {
            start,
            length,
            pitch,
            velocity: exact(velocity),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct NoteReview {
    pub note: u64,
    pub change: Edited,
    pub at: String,
    pub beat: f64,
    pub song_beat: f64,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch: Option<[u8; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub velocity: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was: Option<NoteValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<NoteValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_clip: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ClipReview {
    pub clip: u64,
    pub name: String,
    pub track: u64,
    pub track_name: String,
    pub change: Edited,
    pub start: f64,
    pub at: String,
    pub changes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<u64>,
    pub notes: NoteTally,
    pub expression: ExpressionReview,
    pub rows: Vec<NoteReview>,
    pub rows_total: usize,
    pub next_offset: Option<usize>,
}

type Home<'a> = (&'a Track, &'a Clip);
type Sides<'a> = (Option<Home<'a>>, Option<Home<'a>>);

#[derive(Clone, Copy)]
struct Delta<'a> {
    old: Option<(Home<'a>, &'a Note)>,
    new: Option<(Home<'a>, &'a Note)>,
}

impl Delta<'_> {
    fn change(&self) -> Edited {
        match (self.old, self.new) {
            (Some(((_, a), _)), Some(((_, b), _))) if a.id != b.id => Edited::Moved,
            (Some(_), Some(_)) => Edited::Edited,
            (None, _) => Edited::Added,
            _ => Edited::Removed,
        }
    }

    fn beat(&self) -> f64 {
        self.new.or(self.old).map_or(0., |(_, n)| n.start)
    }

    fn at(&self, a: &Project, b: &Project) -> String {
        let song = if self.new.is_some() { b } else { a };
        self.new
            .or(self.old)
            .map_or_else(String::new, |((_, c), n)| song.stamp(c.start + n.start))
    }

    fn text(&self) -> String {
        let (Some(((ta, ca), a)), Some(((tb, cb), b))) = (self.old, self.new) else {
            let Some(((t, _), n)) = self.new.or(self.old) else {
                return String::new();
            };
            return format!(
                "{}, {}, velocity {}",
                pitch(t, n.pitch),
                beats(n.length),
                percent(exact(n.velocity), 1)
            );
        };
        let mut parts = vec![];
        if a.pitch != b.pitch {
            parts.push(format!("{} → {}", pitch(ta, a.pitch), pitch(tb, b.pitch)));
        } else {
            parts.push(pitch(tb, b.pitch));
        }
        if ca.id != cb.id {
            parts.push(format!("from “{}”", ca.name));
            let (from, to) = (ca.start + a.start, cb.start + b.start);
            if from != to {
                parts.push(format!("song beat {}", pair(from, to, 3, plain)));
            }
        } else if a.start != b.start {
            parts.push(format!("start {}", units(a.start, b.start, "beats")));
        }
        if a.length != b.length {
            parts.push(format!("length {}", units(a.length, b.length, "beats")));
        }
        if a.velocity != b.velocity {
            parts.push(format!(
                "velocity {}",
                pair(exact(a.velocity), exact(b.velocity), 0, percent)
            ));
        }
        parts.join(", ")
    }

    fn row(&self, a: &Project, b: &Project) -> Option<NoteReview> {
        let ((_, clip), note) = self.new.or(self.old)?;
        let change = self.change();
        let mut row = NoteReview {
            note: note.id,
            change,
            at: self.at(a, b),
            beat: note.start,
            song_beat: clip.start + note.start,
            text: self.text(),
            pitch: None,
            start: None,
            length: None,
            velocity: None,
            was: None,
            now: None,
            from_clip: None,
        };
        if change != Edited::Edited {
            row.was = self.old.map(|(_, n)| n.into());
            row.now = self.new.map(|(_, n)| n.into());
            row.from_clip = self
                .old
                .filter(|_| change == Edited::Moved)
                .map(|((_, c), _)| c.id);
        } else if let (Some((_, x)), Some((_, y))) = (self.old, self.new) {
            row.pitch = (x.pitch != y.pitch).then_some([x.pitch, y.pitch]);
            row.start = (x.start != y.start).then_some([x.start, y.start]);
            row.length = (x.length != y.length).then_some([x.length, y.length]);
            row.velocity =
                (x.velocity != y.velocity).then(|| [exact(x.velocity), exact(y.velocity)]);
        }
        Some(row)
    }
}

fn beats(v: f64) -> String {
    format!("{} beat{}", number(v), if v == 1. { "" } else { "s" })
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn uniform(mut values: impl Iterator<Item = f64>) -> Option<f64> {
    let first = values.next()?;
    values.all(|v| near(v, first)).then_some(first)
}

fn shift(delta: f64) -> String {
    format!(
        "{} {}",
        beats(delta.abs()),
        if delta < 0. { "earlier" } else { "later" }
    )
}

#[derive(Clone)]
pub(super) struct Pair<'a> {
    pub id: u64,
    pub tally: NoteTally,
    old: Option<Home<'a>>,
    new: Option<Home<'a>>,
    deltas: Vec<Delta<'a>>,
    copy_of: Option<u64>,
    placement: Vec<String>,
    audio: Vec<String>,
    curves: Vec<String>,
    expression: ExpressionReview,
}

impl<'a> Pair<'a> {
    fn home(&self) -> Home<'a> {
        self.new.or(self.old).expect("A clip on either side")
    }

    fn change(&self) -> Edited {
        match (self.old, self.new) {
            (None, _) => Edited::Added,
            (_, None) => Edited::Removed,
            _ if self.altered() => Edited::Edited,
            _ => Edited::Unchanged,
        }
    }

    fn altered(&self) -> bool {
        self.expression.changed
            || !self.placement.is_empty()
            || !self.audio.is_empty()
            || self.tally.untouched != self.tally.before.max(self.tally.after)
    }

    pub fn placed(&self) -> bool {
        self.old.is_none() || self.new.is_none() || !self.placement.is_empty()
    }

    pub fn rows_total(&self) -> usize {
        if self.copy_of.is_some() {
            0
        } else {
            self.deltas.len()
        }
    }

    pub fn kept_points(&self) -> usize {
        if self.expression.changed {
            0
        } else {
            self.expression.after
        }
    }

    pub fn review(&self, a: &Project, b: &Project, offset: usize, size: usize) -> ClipReview {
        let (track, clip) = self.home();
        let total = self.rows_total();
        let end = offset.saturating_add(size).min(total);
        let song = if self.new.is_some() { b } else { a };
        ClipReview {
            clip: self.id,
            name: clip.name.clone(),
            track: track.id,
            track_name: track.name.clone(),
            change: self.change(),
            start: clip.start,
            at: song.stamp(clip.start),
            changes: [&self.placement, &self.audio, &self.curves]
                .into_iter()
                .flatten()
                .cloned()
                .collect(),
            copy_of: self.copy_of,
            notes: self.tally,
            expression: self.expression.clone(),
            rows: self.deltas[offset.min(end)..end]
                .iter()
                .filter_map(|d| d.row(a, b))
                .collect(),
            rows_total: total,
            next_offset: (end < total).then_some(end),
        }
    }

    fn edits(&self) -> impl Iterator<Item = (&'a Note, &'a Note)> + '_ {
        self.deltas
            .iter()
            .filter(|d| d.change() == Edited::Edited)
            .filter_map(|d| Some((d.old?.1, d.new?.1)))
    }

    pub fn phrases(&self) -> Vec<String> {
        if self.old.is_none() || self.new.is_none() {
            return vec![];
        }
        describe(
            &self.edits().collect::<Vec<_>>(),
            &self.tally,
            self.home().0.patch.instrument == Instrument::Kit,
        )
    }

    fn kept(&self) -> Option<String> {
        let t = &self.tally;
        if t.edited == 0 || t.before != t.after || t.before != t.edited + t.untouched {
            return None;
        }
        let mut same = vec![];
        for (kept, what) in [
            (self.edits().all(|(a, b)| a.pitch == b.pitch), "pitch"),
            (self.edits().all(|(a, b)| a.start == b.start), "start"),
            (self.edits().all(|(a, b)| a.length == b.length), "length"),
            (
                self.edits().all(|(a, b)| a.velocity == b.velocity),
                "velocity",
            ),
        ] {
            if kept {
                same.push(what.to_string());
            }
        }
        (!same.is_empty()).then(|| format!("same {}", list(&same)))
    }

    fn line(&self, a: &Project, b: &Project) -> String {
        let (track, clip) = self.home();
        let song = if self.new.is_some() { b } else { a };
        let mut parts = vec![];
        if let Some(verb) = match self.change() {
            Edited::Added => Some("added"),
            Edited::Removed => Some("removed"),
            _ => None,
        } {
            let content = if clip.audio.is_some() {
                "audio".into()
            } else {
                count(clip.notes.len(), "note")
            };
            parts.push(format!("{verb} at {}, {content}", song.stamp(clip.start)));
            if let Some(id) = self.copy_of {
                let name = a.clip(id).map_or("", |(_, c)| c.name.as_str());
                parts.push(format!("an exact copy of “{name}” (clip {id})"));
            }
            if self.expression.changed {
                parts.push(count(
                    self.expression.before + self.expression.after,
                    "wheel and touch point",
                ));
            }
        }
        parts.extend(self.placement.iter().cloned());
        parts.extend(self.audio.iter().cloned());
        parts.extend(self.phrases());
        parts.extend(self.kept());
        parts.extend(self.curves.iter().cloned());
        format!("{} · “{}”: {}", track.name, clip.name, parts.join(", "))
    }

    fn details(&self, a: &Project, b: &Project) -> Option<String> {
        if self.copy_of.is_some() || self.deltas.is_empty() {
            return None;
        }
        let plain = self
            .deltas
            .iter()
            .all(|d| d.change() == self.deltas[0].change());
        let rows: Vec<_> = self
            .deltas
            .iter()
            .take(DETAILS)
            .map(|d| {
                let verb = match d.change() {
                    Edited::Added if !plain => "added ",
                    Edited::Removed if !plain => "removed ",
                    _ => "",
                };
                format!("{} {verb}{}", d.at(a, b), d.text())
            })
            .collect();
        let mut text = rows.join(" · ");
        if self.deltas.len() > DETAILS {
            text.push_str(&format!(" · {} more", self.deltas.len() - DETAILS));
        }
        Some(text)
    }
}

type Change = (f64, f64);

fn describe(edits: &[(&Note, &Note)], tally: &NoteTally, kit: bool) -> Vec<String> {
    let mut parts = vec![];
    let total = tally.before;
    let notes = |n: usize| {
        if n == total {
            count(n, "note")
        } else {
            format!("{n} of {}", count(total, "note"))
        }
    };
    let mut say = |pairs: Vec<Change>, tell: &dyn Fn(&[Change]) -> String| {
        if !pairs.is_empty() {
            parts.push(format!("{} {}", notes(pairs.len()), tell(&pairs)));
        }
    };
    let pick = |read: fn(&Note) -> f64| -> Vec<_> {
        edits
            .iter()
            .map(|(a, b)| (read(a), read(b)))
            .filter(|(a, b)| a != b)
            .collect()
    };
    say(
        pick(|n| n.pitch.into()),
        &|p| match uniform(p.iter().map(|(a, b)| b - a)) {
            _ if kit => "on a different drum".into(),
            Some(by) => interval(by as i32),
            None => "at new pitches".into(),
        },
    );
    say(pick(|n| n.start), &|p| {
        uniform(p.iter().map(|(a, b)| b - a)).map_or_else(
            || {
                let most = p.iter().map(|(a, b)| (b - a).abs()).fold(0., f64::max);
                format!("retimed by up to {}", beats(most))
            },
            shift,
        )
    });
    say(pick(|n| n.length), &|p| {
        let ratio = uniform(p.iter().map(|(a, b)| b / a));
        if ratio.is_some_and(|r| near(r, 0.5)) {
            "half as long".into()
        } else if ratio.is_some_and(|r| near(r, 2.)) {
            "twice as long".into()
        } else if let Some(to) = uniform(p.iter().map(|(_, b)| *b)) {
            format!("now {} long", beats(to))
        } else if p.iter().all(|(a, b)| b < a) {
            "shorter".into()
        } else if p.iter().all(|(a, b)| b > a) {
            "longer".into()
        } else {
            "at new lengths".into()
        }
    });
    say(pick(|n| exact(n.velocity)), &|p| {
        if let Some(to) = uniform(p.iter().map(|(_, b)| *b)) {
            format!("now at velocity {}", percent(to, 1))
        } else if p.iter().all(|(a, b)| b < a) {
            "softer".into()
        } else if p.iter().all(|(a, b)| b > a) {
            "louder".into()
        } else {
            "at new velocities".into()
        }
    });
    for (n, what) in [
        (tally.added, "added"),
        (tally.removed, "removed"),
        (tally.moved_in, "moved in from another clip"),
        (tally.moved_out, "moved to another clip"),
        (tally.renumbered, "rewritten unchanged with new IDs"),
    ] {
        if n > 0 {
            parts.push(format!("{} {what}", count(n, "note")));
        }
    }
    parts
}

fn index(project: &Project) -> HashMap<u64, Home<'_>> {
    project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(move |c| (c.id, (t, c))))
        .collect()
}

pub(super) fn compare<'a>(draft: &mut Draft<'a>) -> Vec<Pair<'a>> {
    let (a, b) = (draft.a, draft.b);
    let (old, new) = (index(a), index(b));
    let mut edited: Vec<Sides> = vec![];
    let mut added = vec![];
    for t in &b.tracks {
        for c in &t.clips {
            match old.get(&c.id).copied() {
                Some((was, clip)) if was.id == t.id && clip == c => {}
                Some(was) => edited.push((Some(was), Some((t, c)))),
                None => added.push((None, Some((t, c)))),
            }
        }
    }
    let copies = !added.is_empty();
    edited.extend(added);
    for t in &a.tracks {
        for c in &t.clips {
            if !new.contains_key(&c.id) {
                edited.push((Some((t, c)), None));
            }
        }
    }
    let homes = |side: fn(&Sides<'a>) -> Option<Home<'a>>| {
        edited
            .iter()
            .filter_map(side)
            .flat_map(|home| home.1.notes.iter().map(move |n| (n.id, (home, n))))
            .collect::<HashMap<_, _>>()
    };
    let (was, now) = (homes(|p| p.0), homes(|p| p.1));
    let mut sources: HashMap<_, Vec<&Clip>> = HashMap::new();
    if copies {
        for (_, clip) in old.values() {
            sources
                .entry((clip.notes.len(), clip.performance.len()))
                .or_default()
                .push(clip);
        }
        sources
            .values_mut()
            .for_each(|clips| clips.sort_by_key(|c| c.id));
    }
    let mut found = vec![];
    for (old, new) in edited {
        let mut pair = matched(old, new, &was, &now);
        if let (None, Some((_, clip))) = (old, new)
            && (!clip.notes.is_empty() || clip.audio.is_some())
        {
            pair.copy_of = sources
                .get(&(clip.notes.len(), clip.performance.len()))
                .and_then(|list| list.iter().find(|c| copied(c, clip)))
                .map(|c| c.id);
        }
        let t = &pair.tally;
        if (t.before, t.after) != (t.untouched, t.untouched) {
            draft.changed.insert(Domain::Notes);
        }
        if let (Some(from), Some(to)) = (old, new) {
            pair.placement = placement(a, b, from, to);
            pair.audio = audio::compare(draft, from.1, to.1);
            pair.curves = curves::compare(from.1, to.1);
            pair.expression.changed = from.1.performance != to.1.performance;
            if pair.expression.changed {
                draft.omitted.push(format!(
                    "Single wheel and touch points in “{}” (clip {})",
                    to.1.name, pair.id
                ));
            }
            if !pair.altered() {
                pair.placement
                    .push("same content, stored in a new order".into());
            }
        } else {
            let (_, clip) = pair.home();
            pair.expression.changed = !clip.performance.is_empty();
            if clip.audio.is_some() {
                draft.changed.insert(Domain::Audio);
            }
            if pair.expression.changed && pair.copy_of.is_none() {
                draft.omitted.push(format!(
                    "Wheel and touch points of “{}” (clip {})",
                    clip.name, pair.id
                ));
            }
        }
        if pair.placed() {
            draft.changed.insert(Domain::Clips);
        }
        if pair.expression.changed {
            draft.changed.insert(Domain::Expression);
        }
        if !pair.audio.is_empty() {
            draft.changed.insert(Domain::Audio);
        }
        found.push(pair);
    }
    found
}

pub(super) fn same<'a>(a: &'a Project, b: &'a Project, id: u64) -> Option<Pair<'a>> {
    let none = HashMap::new();
    let mut pair = matched(Some(a.clip(id)?), Some(b.clip(id)?), &none, &none);
    pair.deltas.clear();
    pair.tally = NoteTally {
        before: pair.tally.before,
        after: pair.tally.after,
        untouched: pair.tally.before,
        ..Default::default()
    };
    Some(pair)
}

type Notes<'a> = HashMap<u64, (Home<'a>, &'a Note)>;

fn matched<'a>(
    old: Option<Home<'a>>,
    new: Option<Home<'a>>,
    was: &Notes<'a>,
    now: &Notes<'a>,
) -> Pair<'a> {
    let notes = |home: Option<Home<'a>>| home.map_or(&[][..], |(_, c)| c.notes.as_slice());
    let points = |home: Option<Home<'a>>| home.map_or(0, |(_, c)| c.performance.len());
    let mut tally = NoteTally {
        before: notes(old).len(),
        after: notes(new).len(),
        ..Default::default()
    };
    let mut deltas = vec![];
    let key = |n: &Note| {
        (
            n.start.to_bits(),
            n.length.to_bits(),
            n.pitch,
            n.velocity.to_bits(),
        )
    };
    let mut gone: HashMap<_, Vec<&Note>> = HashMap::new();
    for n in notes(old) {
        match now.get(&n.id) {
            None => gone.entry(key(n)).or_default().push(n),
            Some(((_, c), _)) if Some(c.id) != old.map(|(_, c)| c.id) => tally.moved_out += 1,
            _ => {}
        }
    }
    for n in notes(new) {
        let Some(home) = new else { break };
        let after = Some((home, n));
        match was.get(&n.id) {
            Some(before) if before.0.1.id == home.1.id => {
                if before.1 == n {
                    tally.untouched += 1;
                } else {
                    tally.edited += 1;
                    deltas.push(Delta {
                        old: Some(*before),
                        new: after,
                    });
                }
            }
            Some(&(from, before)) => {
                tally.moved_in += 1;
                if from.1.start + before.start != home.1.start + n.start
                    || (before.length, before.pitch, before.velocity)
                        != (n.length, n.pitch, n.velocity)
                {
                    deltas.push(Delta {
                        old: Some((from, before)),
                        new: after,
                    });
                }
            }
            None if gone.get_mut(&key(n)).and_then(Vec::pop).is_some() => {
                tally.renumbered += 1;
            }
            None => {
                tally.added += 1;
                deltas.push(Delta {
                    old: None,
                    new: after,
                });
            }
        }
    }
    if let Some(home) = old {
        for n in gone.into_values().flatten() {
            tally.removed += 1;
            deltas.push(Delta {
                old: Some((home, n)),
                new: None,
            });
        }
    }
    deltas.sort_by(|a, b| {
        let id = |d: &Delta| d.new.or(d.old).map(|(_, n)| (n.pitch, n.id));
        a.beat()
            .total_cmp(&b.beat())
            .then_with(|| id(a).cmp(&id(b)))
    });
    let (_, clip) = new.or(old).expect("A clip on either side");
    Pair {
        id: clip.id,
        tally,
        old,
        new,
        deltas,
        copy_of: None,
        placement: vec![],
        audio: vec![],
        curves: vec![],
        expression: ExpressionReview {
            before: points(old),
            after: points(new),
            changed: false,
        },
    }
}

fn copied(a: &Clip, b: &Clip) -> bool {
    a.length == b.length
        && a.audio == b.audio
        && a.takes == b.takes
        && a.performance == b.performance
        && a.notes.iter().zip(&b.notes).all(|(x, y)| {
            (x.start, x.length, x.pitch, x.velocity) == (y.start, y.length, y.pitch, y.velocity)
        })
}

fn placement(a: &Project, b: &Project, (ta, x): Home, (tb, y): Home) -> Vec<String> {
    let Clip {
        id: _,
        name,
        start,
        length,
        muted,
        audio: _,
        performance: _,
        takes: _,
        notes: _,
    } = x;
    let mut out = vec![];
    if ta.id != tb.id {
        out.push(format!("moved from track “{}”", ta.name));
    }
    if name != &y.name {
        out.push(format!("renamed from “{name}”"));
    }
    if *start != y.start {
        let (from, to) = (a.stamp(*start), b.stamp(y.start));
        let place = if from == to {
            format!("song beat {}", pair(*start, y.start, 4, plain))
        } else {
            format!("{from} → {to}")
        };
        out.push(format!("clip moved {}, {place}", shift(y.start - start)));
    }
    if *length != y.length {
        out.push(format!("clip length {}", units(*length, y.length, "beats")));
    }
    if *muted != y.muted {
        out.push(
            if y.muted {
                "clip muted"
            } else {
                "clip unmuted"
            }
            .into(),
        );
    }
    out
}

pub(super) fn lines(draft: &Draft, found: &[Pair]) -> Vec<String> {
    let (a, b) = (draft.a, draft.b);
    if found.len() <= 5 {
        return found
            .iter()
            .flat_map(|c| [Some(c.line(a, b)), c.details(a, b)])
            .flatten()
            .collect();
    }
    let mut tracks: Vec<(&Track, Vec<&Pair>)> = vec![];
    for pair in found {
        let track = pair.home().0;
        match tracks.iter_mut().find(|(t, _)| t.id == track.id) {
            Some((_, clips)) => clips.push(pair),
            None => tracks.push((track, vec![pair])),
        }
    }
    tracks
        .into_iter()
        .map(|(track, clips)| {
            if let [one] = clips.as_slice() {
                return one.line(a, b);
            }
            let mut tally = NoteTally::default();
            for c in clips.iter().filter(|c| c.old.is_some() && c.new.is_some()) {
                tally.include(&c.tally);
                tally.before += c.tally.before;
            }
            let mut parts = vec![];
            let moved = |c: &&&Pair| {
                let (Some((ta, x)), Some((tb, y))) = (c.old, c.new) else {
                    return None;
                };
                (ta.id == tb.id && x.start != y.start && c.placement.len() == 1)
                    .then_some(y.start - x.start)
            };
            let shifts: Vec<_> = clips.iter().filter_map(|c| moved(&c)).collect();
            if !shifts.is_empty() {
                let how = uniform(shifts.iter().copied()).map_or("moved".into(), shift);
                parts.push(format!("{} {how}", count(shifts.len(), "clip")));
            }
            for (kind, verb) in [
                (Edited::Added, "added"),
                (Edited::Removed, "removed"),
                (Edited::Edited, "edited"),
            ] {
                let n = clips
                    .iter()
                    .filter(|c| c.change() == kind && (moved(c).is_none() || c.altered_inside()))
                    .count();
                if n > 0 {
                    parts.push(format!("{} {verb}", count(n, "clip")));
                }
            }
            for (kind, verb) in [
                (Edited::Added, "in new clips"),
                (Edited::Removed, "in removed clips"),
            ] {
                let n: usize = clips
                    .iter()
                    .filter(|c| c.change() == kind)
                    .map(|c| c.tally.before + c.tally.after)
                    .sum();
                if n > 0 {
                    parts.push(format!("{} {verb}", count(n, "note")));
                }
            }
            let edits: Vec<_> = clips.iter().flat_map(|c| c.edits()).collect();
            let kit = track.patch.instrument == Instrument::Kit;
            parts.extend(describe(&edits, &tally, kit));
            format!("{}: {}", track.name, parts.join(", "))
        })
        .collect()
}

impl Pair<'_> {
    fn altered_inside(&self) -> bool {
        let t = &self.tally;
        self.expression.changed || !self.audio.is_empty() || t.untouched != t.before.max(t.after)
    }
}
