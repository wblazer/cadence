use super::*;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

mod sound;

const LIST: usize = 8;

pub(super) fn compare(draft: &mut Draft) {
    let (a, b) = (draft.a, draft.b);
    let Project {
        version,
        name,
        bpm,
        conductor,
        length,
        loop_start,
        loop_end,
        looping,
        metronome,
        swing,
        master,
        midi,
        inserts,
        media,
        tracks: _,
    } = a;
    if name != &b.name {
        draft.set(
            Domain::Song,
            None,
            format!("song renamed from “{name}” to “{}”", b.name),
        );
    }
    if version != &b.version {
        draft.set(
            Domain::Song,
            None,
            format!("file version {version} → {}", b.version),
        );
    }
    if *bpm != b.bpm {
        draft.set(
            Domain::Tempo,
            None,
            format!("opening tempo {}", units(*bpm, b.bpm, "BPM")),
        );
    }
    tempo_map(draft, conductor, &b.conductor);
    if *swing != b.swing {
        draft.set(
            Domain::Tempo,
            None,
            format!("swing {}", pair(exact(*swing), exact(b.swing), 0, percent)),
        );
    }
    if *length != b.length {
        draft.set(
            Domain::Song,
            None,
            format!("song length {}", units(*length, b.length, "beats")),
        );
    }
    if (*loop_start, *loop_end) != (b.loop_start, b.loop_end) {
        draft.set(
            Domain::Song,
            None,
            format!(
                "loop beats {}–{} → {}–{}",
                number(*loop_start),
                number(*loop_end),
                number(b.loop_start),
                number(b.loop_end)
            ),
        );
    }
    if *looping != b.looping {
        draft.set(Domain::Song, None, switch("loop", b.looping));
    }
    if *metronome != b.metronome {
        draft.set(Domain::Song, None, switch("metronome", b.metronome));
    }
    if *master != b.master {
        draft.set(
            Domain::Mix,
            None,
            format!("master {}", pair(exact(*master), exact(b.master), 1, level)),
        );
    }
    sound::chain(draft, None, "master ", inserts, &b.inserts);
    midi_setup(draft, midi, &b.midi);
    recordings(draft, media, &b.media);
    tracks(draft);
}

fn switch(name: &str, on: bool) -> String {
    format!("{name} {}", if on { "on" } else { "off" })
}

struct Keyed<'a, T> {
    added: Vec<&'a T>,
    removed: Vec<&'a T>,
    changed: Vec<(&'a T, &'a T)>,
}

fn keyed<'a, T: PartialEq, K: Eq + std::hash::Hash>(
    a: &'a [T],
    b: &'a [T],
    key: impl Fn(&T) -> K,
) -> Keyed<'a, T> {
    let old: HashMap<_, _> = a.iter().map(|x| (key(x), x)).collect();
    let new: HashSet<_> = b.iter().map(&key).collect();
    let mut found = Keyed {
        added: vec![],
        removed: a.iter().filter(|x| !new.contains(&key(x))).collect(),
        changed: vec![],
    };
    for y in b {
        match old.get(&key(y)) {
            None => found.added.push(y),
            Some(x) if *x != y => found.changed.push((*x, y)),
            _ => {}
        }
    }
    found
}

impl<T> Keyed<'_, T> {
    fn texts(&self, show: impl Fn(&T) -> String, change: impl Fn(&T, &T) -> String) -> Vec<String> {
        let mut out: Vec<_> = self.changed.iter().map(|(x, y)| change(x, y)).collect();
        out.extend(self.added.iter().map(|x| format!("{} added", show(x))));
        out.extend(self.removed.iter().map(|x| format!("{} removed", show(x))));
        out
    }
}

fn itemize(
    draft: &mut Draft,
    domain: Domain,
    track: Option<u64>,
    what: &str,
    differs: bool,
    texts: Vec<String>,
) {
    if !differs {
        return;
    }
    if texts.is_empty() {
        draft.set(
            domain,
            track,
            format!("{what}: same content, stored in a new order"),
        );
        return;
    }
    if texts.len() <= LIST {
        for text in texts {
            draft.set(domain, track, format!("{what} {text}"));
        }
        return;
    }
    draft.set(domain, track, format!("{what}: {} changes", texts.len()));
    let place = track.map_or_else(String::new, |id| format!(" on “{}”", draft.name(id)));
    draft
        .omitted
        .push(format!("The {} single {what} changes{place}", texts.len()));
}

fn tempo_map(draft: &mut Draft, a: &Conductor, b: &Conductor) {
    let (old, new) = (draft.a, draft.b);
    let place = |added: bool, beat: f64| if added { new } else { old }.stamp(beat);
    let ramp = |p: &TempoPoint| if p.ramp { ", ramped" } else { "" };
    let found = keyed(a.tempos(), b.tempos(), |p| p.beat.to_bits());
    let texts = found.texts(
        |p| {
            let added = b.tempos().contains(p);
            format!(
                "{} BPM at {}{}",
                number(p.bpm),
                place(added, p.beat),
                ramp(p)
            )
        },
        |x, y| {
            let bpm = if x.bpm == y.bpm {
                format!("{} BPM", number(y.bpm))
            } else {
                units(x.bpm, y.bpm, "BPM")
            };
            let how = match (x.ramp, y.ramp) {
                (false, true) => ", now a ramp",
                (true, false) => ", now a step",
                _ => ramp(y),
            };
            format!("{bpm} at {}{how}", place(true, y.beat))
        },
    );
    itemize(
        draft,
        Domain::Tempo,
        None,
        "tempo",
        a.tempos() != b.tempos(),
        texts,
    );
    let meter = |p: &MeterPoint| format!("{}/{}", p.numerator, p.denominator);
    let found = keyed(a.meters(), b.meters(), |p| p.beat.to_bits());
    let texts = found.texts(
        |p| format!("{} at song beat {}", meter(p), number(p.beat)),
        |x, y| {
            format!(
                "{} → {} at song beat {}",
                meter(x),
                meter(y),
                number(y.beat)
            )
        },
    );
    itemize(
        draft,
        Domain::Tempo,
        None,
        "meter",
        a.meters() != b.meters(),
        texts,
    );
}

fn midi_setup(draft: &mut Draft, a: &MidiSetup, b: &MidiSetup) {
    let MidiSetup {
        channel,
        track,
        clip,
        mappings,
    } = a;
    let show = |id: Option<u64>, none: &str| id.map_or_else(|| none.into(), |n| n.to_string());
    if *channel != b.channel {
        let of = |c: Option<u8>| show(c.map(u64::from), "all");
        draft.set(
            Domain::Midi,
            None,
            format!("MIDI channel {} → {}", of(*channel), of(b.channel)),
        );
    }
    for (what, x, y) in [("track", *track, b.track), ("clip", *clip, b.clip)] {
        if x != y {
            draft.set(
                Domain::Midi,
                None,
                format!(
                    "MIDI input {what} ID {} → {}",
                    show(x, "follows selection"),
                    show(y, "follows selection")
                ),
            );
        }
    }
    let found = keyed(mappings, &b.mappings, |m| (m.channel, m.cc));
    let target = |m: &MidiMapping| format!("{} {}", draft.name(m.track), m.param.name());
    let texts = found.texts(
        |m| format!("channel {} CC {} to {}", m.channel, m.cc, target(m)),
        |x, y| {
            format!(
                "channel {} CC {} {} → {}",
                y.channel,
                y.cc,
                target(x),
                target(y)
            )
        },
    );
    itemize(
        draft,
        Domain::Midi,
        None,
        "MIDI Learn",
        *mappings != b.mappings,
        texts,
    );
}

fn recordings(draft: &mut Draft, a: &[Media], b: &[Media]) {
    let found = keyed(a, b, |m| m.id);
    let show = |m: &Media| format!("“{}”, {} s", m.sample.name, number(m.sample.seconds()));
    let texts = found.texts(show, |x, y| {
        format!("source {} replaced, {} → {}", x.id, show(x), show(y))
    });
    itemize(draft, Domain::Audio, None, "recording", a != b, texts);
}

fn tracks(draft: &mut Draft) {
    let (a, b) = (draft.a, draft.b);
    let old: HashMap<_, _> = a.tracks.iter().map(|t| (t.id, t)).collect();
    let new: HashMap<_, _> = b.tracks.iter().map(|t| (t.id, t)).collect();
    order(draft, &old, &new);
    for t in &b.tracks {
        match old.get(&t.id) {
            Some(was) => sound::track(draft, was, t),
            None => whole(draft, t, true),
        }
    }
    for t in &a.tracks {
        if !new.contains_key(&t.id) {
            whole(draft, t, false);
        }
    }
}

fn whole(draft: &mut Draft, t: &Track, added: bool) {
    let project = if added { draft.b } else { draft.a };
    let output = t.routing.output.map_or("Master", |id| {
        project.track(id).map_or("Master", |t| t.name.as_str())
    });
    let notes: usize = t.clips.iter().map(|c| c.notes.len()).sum();
    let mut parts = vec![
        t.patch.instrument.name().to_string(),
        level(exact(t.gain), 1),
        format!("pan {}", pan(exact(t.pan), 0)),
        format!("output {output}"),
        count(t.clips.len(), "clip"),
        count(notes, "note"),
    ];
    for (n, what) in [
        (t.inserts.len(), "effect"),
        (t.plugins.len(), "plug-in"),
        (t.routing.sends.len(), "send"),
        (t.automation.len(), "automation lane"),
    ] {
        if n > 0 {
            parts.push(count(n, what));
        }
    }
    draft.set(
        Domain::Tracks,
        Some(t.id),
        format!(
            "track {} ({})",
            if added { "added" } else { "removed" },
            parts.join(", ")
        ),
    );
    draft.changed.extend([Domain::Sound, Domain::Mix]);
    if !t.inserts.is_empty() || !t.plugins.is_empty() || t.patch.fx_graph.is_some() {
        draft.changed.insert(Domain::Effects);
    }
    if !t.automation.is_empty() {
        draft.changed.insert(Domain::Automation);
    }
    draft.omitted.push(format!(
        "Sound and mix settings of {} track “{}” (track {})",
        if added { "new" } else { "removed" },
        t.name,
        t.id
    ));
}

fn order(draft: &mut Draft, old: &HashMap<u64, &Track>, new: &HashMap<u64, &Track>) {
    let kept = |list: &'_ [Track], other: &HashMap<u64, &Track>| -> Vec<u64> {
        list.iter()
            .map(|t| t.id)
            .filter(|id| other.contains_key(id))
            .collect()
    };
    let (x, y) = (kept(&draft.a.tracks, new), kept(&draft.b.tracks, old));
    let Some(first) = x.iter().zip(&y).position(|(a, b)| a != b) else {
        return;
    };
    let last = x.iter().zip(&y).rposition(|(a, b)| a != b).unwrap_or(first);
    let down = x[first] == y[last] && x[first + 1..=last] == y[first..last];
    let up = x[last] == y[first] && x[first..last] == y[first + 1..=last];
    let place = |list: &[Track], id| list.iter().position(|t| t.id == id).unwrap_or(0) + 1;
    if up || down {
        let id = if up { x[last] } else { x[first] };
        let text = format!(
            "moved from position {} to {} in the track list",
            place(&draft.a.tracks, id),
            place(&draft.b.tracks, id)
        );
        draft.set(Domain::Tracks, Some(id), text);
    } else {
        draft.set(Domain::Tracks, None, "tracks reordered");
        draft
            .omitted
            .push("Positions of each reordered track".into());
    }
}

fn leaves(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: BTreeSet<_> = x.keys().chain(y.keys()).collect();
            for key in keys {
                let at = format!("{path} {key}");
                leaves(&at, &a[key.as_str()], &b[key.as_str()], out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (x, y)) in x.iter().zip(y).enumerate() {
                leaves(&format!("{path} {}", i + 1), x, y, out);
            }
        }
        _ if a != b => out.push(format!("{path} {} → {}", leaf(a), leaf(b))),
        _ => {}
    }
}

fn leaf(v: &Value) -> String {
    match v {
        Value::Null => "none".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(x) if f64::from(x as f32) == x => (x as f32).to_string(),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}
