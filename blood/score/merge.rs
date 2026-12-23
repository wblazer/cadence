//! Joins what changed in the song with what changed in the file. Two people may work on one clip;
//! only the same property of the same thing, changed two ways, is a conflict.
use super::notation::{BEAT, LEVEL, Score, pitch_name};
use cadence_core::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prefer {
    File,
    Cadence,
}

struct Merge {
    prefer: Option<Prefer>,
    conflicts: Vec<String>,
}

impl Merge {
    fn pick<T: PartialEq + Clone>(
        &mut self,
        base: &T,
        here: &T,
        file: &T,
        what: impl FnOnce() -> String,
    ) -> T {
        if here == file || file == base {
            return here.clone();
        }
        if here == base {
            return file.clone();
        }
        match self.prefer {
            Some(Prefer::File) => file.clone(),
            Some(Prefer::Cadence) => here.clone(),
            None => {
                self.conflicts.push(what());
                here.clone()
            }
        }
    }

    /// Whether something missing on one side stays in the song.
    fn survives<T: PartialEq>(
        &mut self,
        base: Option<&T>,
        here: Option<&T>,
        file: Option<&T>,
        what: impl FnOnce() -> String,
    ) -> bool {
        let (Some(base), Some(left)) = (base, here.or(file)) else {
            return true;
        };
        if left == base {
            return false;
        }
        let cut_here = here.is_none();
        match self.prefer {
            Some(Prefer::File) => cut_here,
            Some(Prefer::Cadence) => !cut_here,
            None => {
                let (cut, kept) = if cut_here {
                    ("Cadence", "the file")
                } else {
                    ("the file", "Cadence")
                };
                self.conflicts.push(format!(
                    "{} was deleted in {cut} but edited in {kept}",
                    what()
                ));
                true
            }
        }
    }
}

/// A value the way a person would name it.
trait Tell {
    fn tell(&self) -> String;
}

impl Tell for f64 {
    fn tell(&self) -> String {
        ((self * 1000.).round() / 1000.).to_string()
    }
}

impl Tell for f32 {
    fn tell(&self) -> String {
        f64::from(*self).tell()
    }
}

impl Tell for bool {
    fn tell(&self) -> String {
        if *self { "on" } else { "off" }.into()
    }
}

impl Tell for String {
    fn tell(&self) -> String {
        format!("“{self}”")
    }
}

struct Pitch(u8);

impl Tell for Pitch {
    fn tell(&self) -> String {
        pitch_name(self.0)
    }
}

fn both(here: &impl Tell, file: &impl Tell) -> String {
    format!("{} in Cadence, {} in the file", here.tell(), file.tell())
}

/// Like `fields`, for values short enough to show.
macro_rules! told {
    ($m:ident, $label:expr, $base:expr, $here:expr, $file:expr, $out:expr; $($field:ident $(= $name:literal)?),+ $(,)?) => {
        $($out.$field = $m.pick(&$base.$field, &$here.$field, &$file.$field, || {
            #[allow(unused_mut, unused_assignments)]
            let mut name = stringify!($field);
            $(name = $name;)?
            format!("{} has two new values for {name}: {}", $label, both(&$here.$field, &$file.$field))
        });)+
    };
}

macro_rules! fields {
    ($m:ident, $label:expr, $base:expr, $here:expr, $file:expr, $out:expr; $($field:ident $(= $name:literal)?),+ $(,)?) => {
        $($out.$field = $m.pick(&$base.$field, &$here.$field, &$file.$field, || {
            #[allow(unused_mut, unused_assignments)]
            let mut name = stringify!($field);
            $(name = $name;)?
            format!("{} has two new values for {name}", $label)
        });)+
    };
}

fn order<T>(base: &[T], here: &[T], file: &[T], id: impl Fn(&T) -> u64) -> Vec<u64> {
    let list = |items: &[T]| items.iter().map(&id).collect::<Vec<_>>();
    let (base, here, file) = (list(base), list(here), list(file));
    let common = |side: &[u64]| -> Vec<u64> {
        side.iter()
            .copied()
            .filter(|id| base.contains(id) && here.contains(id) && file.contains(id))
            .collect()
    };
    let (mut lead, other) = if common(&here) == common(&base) {
        (file, here)
    } else {
        (here, file)
    };
    for (i, id) in other.iter().enumerate() {
        if lead.contains(id) {
            continue;
        }
        let after = other[..i]
            .iter()
            .rev()
            .find_map(|id| lead.iter().position(|l| l == id));
        lead.insert(after.map_or(0, |at| at + 1), *id);
    }
    lead
}

fn notes(m: &mut Merge, song: &Project, base: &Clip, here: &Clip, file: &Clip) -> Vec<Note> {
    let index = |c: &Clip| {
        c.notes
            .iter()
            .map(|n| (n.id, *n))
            .collect::<HashMap<_, _>>()
    };
    let (old, ours, theirs) = (index(base), index(here), index(file));
    let mut out = vec![];
    let label = |n: &Note| {
        format!(
            "{} at beat {} in “{}”",
            pitch_name(n.pitch),
            (n.start * 1000.).round() / 1000.,
            here.name
        )
    };
    for n in here
        .notes
        .iter()
        .chain(file.notes.iter().filter(|n| !ours.contains_key(&n.id)))
    {
        let (b, o, t) = (old.get(&n.id), ours.get(&n.id), theirs.get(&n.id));
        if let (Some(b), Some(o), Some(t)) = (b, o, t) {
            let mut n = *o;
            let clash = |name: &str, values: String| {
                let place = song.stamp(base.start + b.start);
                let place = place.trim_start_matches('0');
                format!(
                    "{} has two new values for {name}: {values} ({place} in the song)",
                    label(b)
                )
            };
            n.start = m.pick(&b.start, &o.start, &t.start, || {
                let values = format!(
                    "beat {} in Cadence, beat {} in the file",
                    o.start.tell(),
                    t.start.tell()
                );
                clash("start", values)
            });
            n.length = m.pick(&b.length, &o.length, &t.length, || {
                clash("length", both(&o.length, &t.length))
            });
            n.pitch = m.pick(&b.pitch, &o.pitch, &t.pitch, || {
                clash("pitch", both(&Pitch(o.pitch), &Pitch(t.pitch)))
            });
            n.velocity = m.pick(&b.velocity, &o.velocity, &t.velocity, || {
                clash("velocity", both(&o.velocity, &t.velocity))
            });
            out.push(n);
        } else if m.survives(b, o, t, || label(b.unwrap_or(n)))
            && !(b.is_none()
                && o.is_none()
                && here.notes.iter().any(|h| {
                    !old.contains_key(&h.id)
                        && h.pitch == n.pitch
                        && (h.start - n.start).abs() < 1e-3
                }))
        {
            out.push(*n);
        }
    }
    out.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then(a.pitch.cmp(&b.pitch))
            .then(a.id.cmp(&b.id))
    });
    out
}

fn patch(m: &mut Merge, name: &str, base: &Patch, here: &Patch, file: &Patch) -> Patch {
    let mut out = here.clone();
    if here == file || file == base {
        return out;
    }
    if here == base {
        return file.clone();
    }
    if here.instrument != file.instrument || here.graph != file.graph {
        return m.pick(base, here, file, || format!("“{name}” has two new sounds"));
    }
    fields!(m, format!("“{name}”"), base, here, file, out;
        instrument, graph, fx_graph, fx_wet, layer, layer_mix, layer_semitones, wave_a, wave_b, detune,
        interval, morph, fm, tone, resonance, motion, width, attack, decay, sustain, release, lfo_rate,
        mods, sample_start, sample_end, sample);
    out
}

/// Gives fresh IDs to notes the player made since `base` when the file has claimed theirs.
pub fn make_room(base: &Project, here: &Project, file: &Project, next: u64) -> Project {
    let mut song = here.clone();
    let ids = |p: &Project| -> HashSet<u64> {
        p.tracks
            .iter()
            .flat_map(|t| std::iter::once(t.id).chain(t.clips.iter().map(|c| c.id)))
            .collect()
    };
    let known = ids(base);
    let claimed: HashSet<u64> = ids(file).difference(&known).copied().collect();
    let mut next = next.max(song.next_id()).max(file.next_id());
    for c in song.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        for n in &mut c.notes {
            if claimed.contains(&n.id) {
                n.id = next;
                next += 1;
            }
        }
    }
    song
}

pub fn merge(
    base: &Project,
    here: &Project,
    file: &Project,
    prefer: Option<Prefer>,
) -> (Project, Vec<String>) {
    let mut m = Merge {
        prefer,
        conflicts: vec![],
    };
    let mut out = here.clone();
    told!(m, "The song", base, here, file, out;
        name, bpm = "tempo", length, loop_start = "the loop's start", loop_end = "the loop's end",
        looping = "the loop", metronome = "the click", swing, master = "master level");
    fields!(m, "The song", base, here, file, out;
        conductor = "tempo and meter changes", midi, inserts = "master effects");

    let clips = |p: &Project| -> HashMap<u64, (u64, Clip)> {
        p.tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| (c.id, (t.id, c.clone()))))
            .collect()
    };
    let (old, ours, theirs) = (clips(base), clips(here), clips(file));
    let mut homes: HashMap<u64, Vec<Clip>> = HashMap::new();
    let mut seen: Vec<_> = ours
        .keys()
        .chain(theirs.keys().filter(|id| !ours.contains_key(id)))
        .copied()
        .collect();
    seen.sort_unstable();
    for id in seen {
        let (b, o, t) = (old.get(&id), ours.get(&id), theirs.get(&id));
        let (home, clip) = match (b, o, t) {
            (Some(b), Some(o), Some(t)) => {
                let mut c = o.1.clone();
                let label = format!("Clip {id} “{}”", b.1.name);
                told!(m, label, b.1, o.1, t.1, c; name, start, length, muted = "mute");
                fields!(m, label, b.1, o.1, t.1, c; audio = "the recording", performance = "expression", takes);
                c.notes = notes(&mut m, base, &b.1, &o.1, &t.1);
                (
                    m.pick(&b.0, &o.0, &t.0, || format!("{label} moved to two tracks")),
                    c,
                )
            }
            (None, Some(o), Some(t)) => {
                let c = m.pick(&None, &Some(o.clone()), &Some(t.clone()), || {
                    format!("ID {id} was given to two new clips. Use a higher ID in the file")
                });
                c.unwrap_or_else(|| o.clone())
            }
            _ => {
                let Some(only) = o.or(t) else { continue };
                if !m.survives(b, o, t, || format!("Clip {id} “{}”", only.1.name)) {
                    continue;
                }
                only.clone()
            }
        };
        homes.entry(home).or_default().push(clip);
    }

    let bare = |t: &Track| Track {
        clips: vec![],
        ..t.clone()
    };
    out.tracks = vec![];
    for id in order(&base.tracks, &here.tracks, &file.tracks, |t| t.id) {
        let (b, o, t) = (
            base.track(id).map(bare),
            here.track(id).map(bare),
            file.track(id).map(bare),
        );
        let mut track = match (&b, &o, &t) {
            (Some(b), Some(o), Some(t)) => {
                let mut x = o.clone();
                let label = format!("“{}”", b.name);
                fields!(m, label, b, o, t, x;
                    print_source, print_latency, color, sample_source, routing, inserts = "effects", plugins = "plug-ins", automation);
                told!(m, label, b, o, t, x; name, gain, pan, muted = "mute", solo, reverb, delay);
                x.patch = patch(&mut m, &b.name, &b.patch, &o.patch, &t.patch);
                x
            }
            (None, Some(o), Some(t)) => m
                .pick(&None, &Some(o.clone()), &Some(t.clone()), || {
                    format!("ID {id} was given to two new tracks. Use a higher ID in the file")
                })
                .unwrap_or_else(|| o.clone()),
            _ => {
                let Some(only) = o.as_ref().or(t.as_ref()) else {
                    continue;
                };
                let busy = homes.contains_key(&id);
                if !m.survives(b.as_ref(), o.as_ref(), t.as_ref(), || {
                    format!("Track “{}”", only.name)
                }) {
                    if busy {
                        m.conflicts.push(format!(
                            "Track “{}” was deleted on one side while the other added to it",
                            only.name
                        ));
                    }
                    continue;
                }
                only.clone()
            }
        };
        track.clips = homes.remove(&id).unwrap_or_default();
        track
            .clips
            .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
        out.tracks.push(track);
    }
    for item in &file.media {
        if !out.media.iter().any(|x| x.id == item.id) {
            out.media.push(item.clone());
        }
    }
    out.reconcile_sources(here);
    m.conflicts.dedup();
    (out, m.conflicts)
}

/// Whether a file shows any of what changed between `old` and `now`. Whoever kept one of those
/// changes had seen them; whoever kept none may have been working from an older copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Nothing changed that a score would say.
    Nothing,
    Gone,
    Kept,
}

#[derive(Default)]
struct Trace {
    changed: bool,
    kept: bool,
}

impl Trace {
    fn see(&mut self, changed: bool, kept: bool) {
        self.changed |= changed;
        self.kept |= changed && kept;
    }
    fn plain<T: PartialEq>(&mut self, old: &T, now: &T, file: &T) {
        self.see(old != now, file == now);
    }
    fn time(&mut self, old: f64, now: f64, file: f64) {
        self.see((old - now).abs() > BEAT, (file - now).abs() <= BEAT);
    }
    fn level(&mut self, old: f32, now: f32, file: f32) {
        self.see((old - now).abs() > LEVEL, (file - now).abs() <= LEVEL);
    }
}

/// `file` must have been read against `now`, so that notes share its IDs.
pub fn shown(old: &Project, now: &Project, file: &Project, score: &Score) -> Shown {
    let mut t = Trace::default();
    t.plain(&old.name, &now.name, &file.name);
    t.plain(&old.bpm, &now.bpm, &file.bpm);
    t.plain(&old.conductor, &now.conductor, &file.conductor);
    t.plain(&old.looping, &now.looping, &file.looping);
    t.plain(&old.metronome, &now.metronome, &file.metronome);
    t.time(old.length, now.length, file.length);
    t.time(old.loop_start, now.loop_start, file.loop_start);
    t.time(old.loop_end, now.loop_end, file.loop_end);
    t.level(old.swing, now.swing, file.swing);
    t.level(old.master, now.master, file.master);
    for n in &now.tracks {
        let f = file.track(n.id);
        let Some(o) = old.track(n.id) else {
            t.see(true, f.is_some_and(|f| f.name == n.name));
            continue;
        };
        let f = f.unwrap_or(o);
        t.plain(&o.name, &n.name, &f.name);
        t.plain(&o.muted, &n.muted, &f.muted);
        t.plain(&o.solo, &n.solo, &f.solo);
        t.level(o.gain, n.gain, f.gain);
        t.level(o.pan, n.pan, f.pan);
        t.level(o.reverb, n.reverb, f.reverb);
        t.level(o.delay, n.delay, f.delay);
        // A sound the text only calls `studio` comes along unseen.
        if score
            .tracks
            .iter()
            .any(|s| s.id == n.id && !s.sound.is_empty())
        {
            t.plain(&o.patch, &n.patch, &f.patch);
        }
    }
    for o in &old.tracks {
        if now.track(o.id).is_none() {
            t.see(true, file.track(o.id).is_none());
        }
    }
    for n in now.tracks.iter().flat_map(|t| &t.clips) {
        let f = file.clip(n.id).map(|(_, c)| c);
        let Some((_, o)) = old.clip(n.id) else {
            t.see(true, f.is_some_and(|f| f.name == n.name));
            continue;
        };
        let f = f.unwrap_or(o);
        t.plain(&o.name, &n.name, &f.name);
        t.plain(&o.muted, &n.muted, &f.muted);
        t.time(o.start, n.start, f.start);
        t.time(o.length, n.length, f.length);
        shown_notes(&mut t, o, n, f);
    }
    for o in old.tracks.iter().flat_map(|t| &t.clips) {
        if now.clip(o.id).is_none() {
            t.see(true, file.clip(o.id).is_none());
        }
    }
    match (t.changed, t.kept) {
        (false, _) => Shown::Nothing,
        (true, false) => Shown::Gone,
        (true, true) => Shown::Kept,
    }
}

fn shown_notes(t: &mut Trace, old: &Clip, now: &Clip, file: &Clip) {
    let by_id = |c: &Clip| -> HashMap<u64, Note> { c.notes.iter().map(|n| (n.id, *n)).collect() };
    let (olds, nows, files) = (by_id(old), by_id(now), by_id(file));
    for n in &now.notes {
        let f = files.get(&n.id);
        let Some(o) = olds.get(&n.id) else {
            let kept = |f: &Note| f.pitch == n.pitch && (f.start - n.start).abs() <= BEAT;
            t.see(true, f.is_some_and(kept));
            continue;
        };
        let f = f.unwrap_or(o);
        t.plain(&o.pitch, &n.pitch, &f.pitch);
        t.time(o.start, n.start, f.start);
        t.time(o.length, n.length, f.length);
        t.level(o.velocity, n.velocity, f.velocity);
    }
    // A missing note says little on its own: the file may have rewritten the whole clip.
    let familiar = nows.keys().filter(|id| files.contains_key(id)).count() * 2 >= nows.len();
    for o in old.notes.iter().filter(|o| !nows.contains_key(&o.id)) {
        let back = file
            .notes
            .iter()
            .any(|f| f.pitch == o.pitch && (f.start - o.start).abs() <= BEAT);
        t.see(true, !back && familiar);
    }
}
