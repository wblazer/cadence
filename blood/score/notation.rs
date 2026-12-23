//! The musical half of the bridge: the Blood engine reads and writes the text, this maps it to a song.
use anyhow::{Context, Result, bail, ensure};
use cadence_core::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    process::{Command, Stdio},
    sync::OnceLock,
    time::{Duration, Instant},
};

/// Below what the text spells out: 1/10000 beat and 1/1000 velocity.
pub const BEAT: f64 = 6e-5;
pub const LEVEL: f32 = 6e-4;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    pub start: f64,
    pub length: f64,
    pub pitch: u8,
    pub velocity: f32,
    #[serde(default)]
    pub from: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub line: u64,
    pub name: String,
    pub start: f64,
    pub length: f64,
    pub muted: bool,
    pub audio: bool,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tweak {
    pub key: String,
    pub value: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub line: u64,
    pub name: String,
    /// A built-in sound, or empty when the sound lives in the studio file.
    pub sound: String,
    pub kit: bool,
    pub gain: f32,
    pub pan: f32,
    pub reverb: f32,
    pub delay: f32,
    pub muted: bool,
    pub solo: bool,
    pub tweaks: Vec<Tweak>,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Score {
    pub name: String,
    /// The mark of the studio file this score needs, or empty.
    #[serde(default)]
    pub studio: String,
    pub length: f64,
    pub bpm: f64,
    pub tempos: Vec<TempoPoint>,
    pub meters: Vec<MeterPoint>,
    pub loop_start: f64,
    pub loop_end: f64,
    pub looping: bool,
    pub master: f32,
    pub swing: f32,
    pub click: bool,
    pub tracks: Vec<Track>,
    /// Patterns nothing plays, as lines to show.
    #[serde(default)]
    pub idle: Vec<String>,
}

/// Which session note each note in the text is, clip by clip in reading order.
pub type NoteIds = HashMap<u64, Vec<u64>>;

fn engine(mode: &str, input: &[u8]) -> Result<Vec<u8>> {
    let path = match std::env::var_os("CADENCE_NOTATION") {
        Some(path) => std::path::PathBuf::from(path),
        None => std::env::current_exe()?.with_file_name("cadence-notation"),
    };
    ensure!(
        path.is_absolute(),
        "CADENCE_NOTATION must be an absolute path"
    );
    let mut child = Command::new(&path)
        .arg(mode)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Can't start the score reader {}", path.display()))?;
    let mut stdin = child.stdin.take().context("No engine input")?;
    let mut stdout = child.stdout.take().context("No engine output")?;
    let mut stderr = child.stderr.take().context("No engine output")?;
    std::thread::scope(|scope| {
        scope.spawn(move || stdin.write_all(input));
        let out = scope.spawn(move || {
            let mut buf = vec![];
            stdout.read_to_end(&mut buf).map(|_| buf)
        });
        let err = scope.spawn(move || {
            let mut buf = String::new();
            stderr.read_to_string(&mut buf).map(|_| buf)
        });
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(20) {
                child.kill()?;
                child.wait()?;
                bail!("The score reader took too long");
            }
            std::thread::sleep(Duration::from_micros(500));
        };
        let out = out.join().ok().context("Score reader failed")??;
        let err = err.join().ok().context("Score reader failed")??;
        ensure!(
            status.success(),
            "{}",
            if err.trim().is_empty() {
                "The score reader stopped unexpectedly"
            } else {
                err.trim()
            }
        );
        Ok(out)
    })
}

pub fn read(text: &str) -> Result<Score> {
    Ok(serde_json::from_slice(&engine("--read", text.as_bytes())?)?)
}

pub fn sketch(
    project: &Project,
    next_id: u64,
    start: f64,
    cells: &str,
    repeats: u8,
) -> Result<ideas::Idea> {
    ensure!(
        project.master > 0.,
        "Raise the master gain to hear the sketch"
    );
    let request = serde_json::to_vec(&serde_json::json!({ "cells": cells, "repeats": repeats }))?;
    let clip: Clip = serde_json::from_slice(&engine("--sketch", &request)?)?;
    let beats = clip.length;
    let count = clip.notes.len();
    ensure!(
        start + beats <= project.length + 1e-8,
        "Not enough room for {beats} beats. Start earlier or shorten the sketch."
    );
    let (track, mut edits) = harmony::keys_track(project, next_id, "Sketch")?;
    edits.push(Edit::AddClip {
        track,
        id: None,
        name: Some("Sketch".into()),
        start,
        length: beats,
        notes: clip
            .notes
            .into_iter()
            .map(|n| NoteInput {
                id: 0,
                pitch: n.pitch,
                start: n.start,
                length: n.length,
                velocity: n.velocity,
            })
            .collect(),
    });
    let beats_text = format!("{beats:.4}");
    let beats_text = beats_text.trim_end_matches('0').trim_end_matches('.');
    let label = format!(
        "Sketch · {count} note{} · {beats_text} beat{}",
        if count == 1 { "" } else { "s" },
        if beats == 1. { "" } else { "s" }
    );
    Ok(ideas::Idea {
        summary: format!("{label} · New {} track", harmony::PRESET),
        label,
        start,
        beats,
        edits,
    })
}

/// Each `change` that may now alter a different note than it did in `old`.
pub fn strays(old: &str, text: &str) -> Result<Vec<String>> {
    if old == text || !text.contains("change") {
        return Ok(vec![]);
    }
    let ask = serde_json::to_vec(&serde_json::json!({"old": old, "text": text}))?;
    let out = String::from_utf8(engine("--strays", &ask)?)?;
    Ok(out.lines().map(str::to_owned).collect())
}

/// The line that names the studio file, or the first.
pub fn studio_line(text: &str) -> usize {
    text.lines()
        .position(|l| l.split_whitespace().next() == Some("studio"))
        .map_or(1, |at| at + 1)
}

/// `text` edited to say `score`, or a new score when `text` is empty.
pub fn write(text: &str, score: &Score) -> Result<String> {
    #[derive(Serialize)]
    struct Request<'a> {
        text: &'a str,
        score: &'a Score,
    }
    let out = engine("--write", &serde_json::to_vec(&Request { text, score })?)?;
    Ok(String::from_utf8(out)?)
}

fn presets() -> &'static [(String, Patch)] {
    static PRESETS: OnceLock<Vec<(String, Patch)>> = OnceLock::new();
    PRESETS.get_or_init(library::presets)
}

const TWEAKS: [&str; 13] = [
    "tone",
    "resonance",
    "morph",
    "fm",
    "motion",
    "width",
    "detune",
    "attack",
    "decay",
    "sustain",
    "release",
    "lfo",
    "layer",
];

fn control<'a>(patch: &'a mut Patch, key: &str) -> Option<&'a mut f32> {
    Some(match key {
        "tone" => &mut patch.tone,
        "resonance" => &mut patch.resonance,
        "morph" => &mut patch.morph,
        "fm" => &mut patch.fm,
        "motion" => &mut patch.motion,
        "width" => &mut patch.width,
        "detune" => &mut patch.detune,
        "attack" => &mut patch.attack,
        "decay" => &mut patch.decay,
        "sustain" => &mut patch.sustain,
        "release" => &mut patch.release,
        "lfo" => &mut patch.lfo_rate,
        "layer" => &mut patch.layer_mix,
        _ => return None,
    })
}

fn tweak(patch: &mut Patch, tweaks: &[Tweak]) -> Result<()> {
    for t in tweaks {
        *control(patch, &t.key).with_context(|| format!("Unknown setting “{}”", t.key))? = t.value;
    }
    Ok(())
}

/// The controls that turn `base` into `patch`, if controls alone are enough.
fn difference(base: &Patch, patch: &Patch) -> Option<Vec<Tweak>> {
    let mut out = vec![];
    let (mut from, mut to) = (base.clone(), patch.clone());
    for key in TWEAKS {
        let value = *control(&mut to, key)?;
        let slot = control(&mut from, key)?;
        if *slot != value {
            *slot = value;
            out.push(Tweak {
                key: key.into(),
                value,
            });
        }
    }
    (from == to).then_some(out)
}

fn sound(track: &cadence_core::Track, written: Option<&Track>) -> (String, Vec<Tweak>) {
    let studio = || {
        let mut patch = track.patch.clone();
        let tweaks = written
            .filter(|w| w.sound.is_empty())
            .map(|w| &w.tweaks[..])
            .unwrap_or_default()
            .iter()
            .filter_map(|t| {
                Some(Tweak {
                    key: t.key.clone(),
                    value: *control(&mut patch, &t.key)?,
                })
            })
            .collect();
        (String::new(), tweaks)
    };
    let hosted = track
        .plugins
        .first()
        .is_some_and(|p| p.kind == PluginKind::Instrument && !p.bypass);
    if hosted || track.sample_source.is_some() {
        return studio();
    }
    if let Some(w) = written {
        if w.sound.is_empty() {
            return studio();
        }
        if let Some((_, base)) = presets()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&w.sound))
            && let Some(tweaks) = difference(base, &track.patch)
        {
            return (w.sound.clone(), tweaks);
        }
    }
    presets()
        .iter()
        .filter_map(|(name, base)| Some((name.clone(), difference(base, &track.patch)?)))
        .min_by_key(|(_, tweaks)| tweaks.len())
        .filter(|(_, tweaks)| tweaks.len() <= 4)
        .unwrap_or_else(studio)
}

/// What the text should say for `project`. `written` is what it says now.
pub fn describe(project: &Project, written: Option<(&Score, &NoteIds)>) -> Score {
    let old: HashMap<_, _> = written
        .iter()
        .flat_map(|(score, _)| &score.tracks)
        .map(|t| (t.id, t))
        .collect();
    let mut clips = HashMap::new();
    if let Some((_, ids)) = written {
        for (clip, ids) in ids {
            let places: HashMap<_, _> = ids.iter().zip(1..).map(|(&id, at)| (id, at)).collect();
            clips.insert(*clip, places);
        }
    }
    let tracks = project
        .tracks
        .iter()
        .map(|t| {
            let (sound, tweaks) = sound(t, old.get(&t.id).copied());
            Track {
                id: t.id,
                line: 0,
                name: t.name.clone(),
                sound,
                kit: t.patch.instrument == Instrument::Kit && t.patch.graph.is_none(),
                gain: t.gain,
                pan: t.pan,
                reverb: t.reverb,
                delay: t.delay,
                muted: t.muted,
                solo: t.solo,
                tweaks,
                clips: t
                    .clips
                    .iter()
                    .map(|c| Clip {
                        id: c.id,
                        line: 0,
                        name: c.name.clone(),
                        start: c.start,
                        length: c.length,
                        muted: c.muted,
                        audio: c.audio.is_some(),
                        notes: c
                            .notes
                            .iter()
                            .map(|n| Note {
                                start: n.start,
                                length: n.length,
                                pitch: n.pitch,
                                velocity: n.velocity,
                                from: clips
                                    .get(&c.id)
                                    .and_then(|places| places.get(&n.id))
                                    .copied()
                                    .unwrap_or(0),
                            })
                            .collect(),
                    })
                    .collect(),
            }
        })
        .collect();
    Score {
        studio: String::new(),
        idle: vec![],
        name: project.name.clone(),
        length: project.length,
        bpm: project.bpm,
        tempos: project.conductor.tempos().to_vec(),
        meters: project.conductor.meters().to_vec(),
        loop_start: project.loop_start,
        loop_end: project.loop_end,
        looping: project.looping,
        master: project.master,
        swing: project.swing,
        click: project.metronome,
        tracks,
    }
}

fn close(a: &cadence_core::Note, b: &Note) -> bool {
    a.pitch == b.pitch
        && (a.start - b.start).abs() < BEAT
        && (a.length - b.length).abs() < BEAT
        && (a.velocity - b.velocity).abs() < LEVEL
}

/// Pairs each written note with the note it most likely still is, so selection, history and merges
/// see an edit instead of a deletion and a stranger.
fn pair(old: &[cadence_core::Note], new: &[Note]) -> Vec<Option<usize>> {
    let mut order: Vec<_> = (0..old.len()).collect();
    order.sort_by(|&a, &b| old[a].start.total_cmp(&old[b].start));
    let mut used = vec![false; old.len()];
    let mut out = vec![None; new.len()];
    type Fit = fn(&cadence_core::Note, &Note) -> Option<f64>;
    let passes: [(f64, Fit); 4] = [
        (BEAT, |a, b| close(a, b).then_some(0.)),
        (BEAT, |a, b| (a.pitch == b.pitch).then_some(0.)),
        (BEAT, |a, b| Some(f64::from(a.pitch.abs_diff(b.pitch)))),
        (1., |a, b| {
            (a.pitch == b.pitch).then(|| (a.start - b.start).abs())
        }),
    ];
    for (reach, fit) in passes {
        for (i, n) in new.iter().enumerate() {
            if out[i].is_some() || n.pitch > 127 {
                continue;
            }
            let from = order.partition_point(|&k| old[k].start < n.start - reach);
            let best = order[from..]
                .iter()
                .take_while(|&&k| old[k].start <= n.start + reach)
                .filter(|&&k| !used[k])
                .filter_map(|&k| Some((k, fit(&old[k], n)?)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((k, _)) = best {
                used[k] = true;
                out[i] = Some(k);
            }
        }
    }
    out
}

fn suggest(name: &str) -> String {
    let words: Vec<_> = name.split_whitespace().map(str::to_lowercase).collect();
    let shared = |n: &str| {
        let n = n.to_lowercase();
        words.iter().filter(|w| n.contains(&w[..])).count() * 100
            + n.chars()
                .zip(name.to_lowercase().chars())
                .filter(|(a, b)| a == b)
                .count()
    };
    let mut names: Vec<_> = presets().iter().map(|(n, _)| &n[..]).collect();
    names.sort_by_key(|n| std::cmp::Reverse(shared(n)));
    names[..3].join("”, “")
}

/// Builds the song `score` describes. Anything text doesn't cover comes from `base`, then `studio`.
pub fn assemble(
    score: &Score,
    base: &Project,
    studio: Option<&Project>,
    next_id: u64,
) -> Result<(Project, NoteIds)> {
    let written: HashSet<u64> = score
        .tracks
        .iter()
        .flat_map(|t| std::iter::once(t.id).chain(t.clips.iter().map(|c| c.id)))
        .collect();
    let mut song = base.clone();
    let mut clips: HashMap<u64, cadence_core::Clip> = HashMap::new();
    for source in studio.into_iter().chain([base]) {
        for c in source.tracks.iter().flat_map(|t| &t.clips) {
            clips.insert(c.id, c.clone());
        }
    }
    // Clips leave their tracks first: one may have moved out of a track that was deleted.
    for t in &mut song.tracks {
        t.clips.clear();
    }
    let removed: Vec<_> = base
        .tracks
        .iter()
        .filter(|t| !score.tracks.iter().any(|w| w.id == t.id))
        .map(|t| Edit::RemoveTrack { track: t.id })
        .collect();
    if song.midi.clip.is_some_and(|id| {
        let home = |tracks: &[cadence_core::Track]| {
            tracks
                .iter()
                .find(|t| t.clips.iter().any(|c| c.id == id))
                .map(|t| t.id)
        };
        let now = score
            .tracks
            .iter()
            .find(|t| t.clips.iter().any(|c| c.id == id));
        home(&base.tracks) != now.map(|t| t.id)
    }) {
        song.midi.clip = None;
    }
    let route = song.midi.clip.take();
    for batch in removed.chunks(MAX_EDITS) {
        song.media.clear();
        for t in &mut song.tracks {
            t.sample_source = None;
        }
        song = (*song.apply(batch, next_id, &[])?.project).clone();
    }
    song.midi.clip = route;

    song.name.clone_from(&score.name);
    song.length = score.length;
    song.bpm = score.bpm;
    let (mut tempos, mut meters) = (score.tempos.clone(), score.meters.clone());
    tempos.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    meters.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    song.conductor = Conductor::new(tempos, meters)?;
    song.loop_start = score.loop_start;
    song.loop_end = score.loop_end;
    song.looping = score.looping;
    song.master = score.master;
    song.swing = score.swing;
    song.metronome = score.click;

    let mut next = written
        .iter()
        .max()
        .map_or(0, |id| id + 1)
        .max(next_id)
        .max(base.next_id())
        .max(studio.map_or(0, Project::next_id));
    let mut fresh = || {
        next += 1;
        next - 1
    };
    let mut ids = NoteIds::new();
    let mut tracks = vec![];
    let mut regions = vec![];
    let paced = song.bpm != base.bpm || song.conductor.tempos() != base.conductor.tempos();
    let mut end = song.length;
    for (at, w) in score.tracks.iter().enumerate() {
        let kept = song.tracks.iter().find(|t| t.id == w.id);
        let stored = studio.and_then(|s| s.track(w.id));
        let mut t = kept
            .or(stored)
            .cloned()
            .unwrap_or_else(|| cadence_core::Track {
                id: w.id,
                color: (at % COLOR_COUNT as usize) as u8,
                ..Default::default()
            });
        if kept.is_some() {
            t.sample_source = base.track(w.id).and_then(|t| t.sample_source);
        } else if stored.is_some() {
            t.routing = Default::default();
            t.print_source = None;
        }
        t.name.clone_from(&w.name);
        t.gain = w.gain;
        t.pan = w.pan;
        t.reverb = w.reverb;
        t.delay = w.delay;
        t.muted = w.muted;
        t.solo = w.solo;
        if w.sound.is_empty() {
            if kept.is_none() && stored.is_none() {
                let was = studio.unwrap_or(base).tracks.iter().find(|t| {
                    t.name.trim().eq_ignore_ascii_case(w.name.trim())
                        && !score.tracks.iter().any(|w| w.id == t.id)
                });
                if let Some(was) = was {
                    bail!(
                        "line {}: “{}” was track {} and its sound is saved under that ID. Give it back ID {}",
                        w.line,
                        w.name,
                        was.id,
                        was.id
                    );
                }
                bail!(
                    "line {}: no studio sound is saved for “{}”. Name a built-in one, like \"Felt Piano\"",
                    w.line,
                    w.name
                );
            }
            tweak(&mut t.patch, &w.tweaks)?;
        } else {
            let (_, preset) = presets()
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(&w.sound))
                .with_context(|| {
                    format!(
                        "line {}: no sound “{}”. Try “{}”",
                        w.line,
                        w.sound,
                        suggest(&w.sound)
                    )
                })?;
            let mut patch = preset.clone();
            tweak(&mut patch, &w.tweaks)?;
            if t.patch != patch {
                t.patch = patch;
                if let Some(slot) = t.plugins.first_mut()
                    && slot.kind == PluginKind::Instrument
                {
                    slot.bypass = true;
                }
            }
        }
        t.patch
            .validate()
            .with_context(|| format!("line {}", w.line))?;
        t.clips.clear();
        for w in &w.clips {
            let mut c = clips.remove(&w.id).unwrap_or_else(|| cadence_core::Clip {
                id: w.id,
                ..Default::default()
            });
            c.name.clone_from(&w.name);
            c.muted = w.muted;
            ensure!(
                w.audio == c.audio.is_some(),
                "line {}: {}",
                w.line,
                if w.audio {
                    "no recording is saved for this clip. Record or import it in Cadence"
                } else {
                    "this clip is a recording. Keep the word audio, or give new notes a new ID"
                }
            );
            if c.audio.is_some() {
                if paced && (c.length - w.length).abs() <= BEAT {
                    // A recording lasts as long as it did, so a new tempo changes its beats.
                    let seconds = base.seconds_between(c.start, c.start + c.length);
                    c.start = w.start;
                    c.length = song.beat_span(c.start, seconds);
                    end = end.max(c.start + c.length);
                    ids.insert(c.id, vec![]);
                    t.clips.push(c);
                    continue;
                }
                let start = ((c.start - w.start).abs() > BEAT).then_some(w.start);
                let length = ((c.length - w.length).abs() > BEAT).then_some(w.length);
                if start.is_some() || length.is_some() {
                    regions.push((
                        w.line,
                        Edit::Clip {
                            clip: c.id,
                            track: None,
                            name: None,
                            start,
                            length,
                            muted: None,
                            audio: None,
                        },
                    ));
                }
                ids.insert(c.id, vec![]);
                t.clips.push(c);
                continue;
            }
            c.start = w.start;
            c.length = w.length;
            c.performance.retain(|p| p.beat < w.length);
            let pairs = pair(&c.notes, &w.notes);
            let mut order = vec![];
            let mut notes = vec![];
            for (n, old) in w.notes.iter().zip(pairs) {
                if n.pitch > 127 {
                    order.push(0);
                    continue;
                }
                let old = old.map(|k| c.notes[k]);
                let id = old
                    .map(|o| o.id)
                    .filter(|id| !written.contains(id))
                    .unwrap_or_else(&mut fresh);
                order.push(id);
                let mut note = cadence_core::Note {
                    id,
                    start: n.start.max(0.),
                    length: n.length,
                    pitch: n.pitch,
                    velocity: n.velocity,
                };
                if let Some(o) = old {
                    if (o.start - n.start).abs() < BEAT {
                        note.start = o.start;
                    }
                    if (o.length - n.length).abs() < BEAT {
                        note.length = o.length;
                    }
                    if (o.velocity - n.velocity).abs() < LEVEL {
                        note.velocity = o.velocity;
                    }
                }
                if note.start + note.length > c.length + 1e-8 {
                    note.length = c.length - note.start;
                }
                notes.push(note);
            }
            notes.sort_by(|a, b| {
                a.start
                    .total_cmp(&b.start)
                    .then(a.pitch.cmp(&b.pitch))
                    .then(a.id.cmp(&b.id))
            });
            c.notes = notes;
            ids.insert(c.id, order);
            t.clips.push(c);
        }
        t.clips
            .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
        tracks.push(t);
    }
    song.tracks = tracks;
    song.extend_to(end);
    song.media.clone_from(&base.media);
    for item in studio.into_iter().flat_map(|s| &s.media) {
        if !song.media.iter().any(|m| m.id == item.id) {
            song.media.push(item.clone());
        }
    }
    song.reconcile_sources(base);
    if let Some(m) = song.media.iter().find(|m| written.contains(&m.id)) {
        bail!(
            "ID {} belongs to a recording. Use {} or higher for new tracks and clips",
            m.id,
            fresh()
        );
    }
    for (line, edit) in regions {
        song = (*song
            .apply(&[edit], next, &[])
            .with_context(|| format!("line {line}"))?
            .project)
            .clone();
    }
    song.validate()?;
    Ok((song, ids))
}

/// The text's beats for a recording no longer fit the tempo it asks for.
pub fn outpaced(score: &Score, song: &Project) -> bool {
    score
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter(|w| w.audio)
        .any(|w| {
            song.clip(w.id)
                .is_some_and(|(_, c)| (c.length - w.length).abs() > BEAT)
        })
}

fn alike(a: &cadence_core::Clip, b: &cadence_core::Clip) -> bool {
    let bare = |c: &cadence_core::Clip| cadence_core::Clip {
        notes: vec![],
        start: 0.,
        length: 1.,
        ..c.clone()
    };
    let sorted = |c: &cadence_core::Clip| {
        let mut notes = c.notes.clone();
        notes.sort_by(|a, b| a.pitch.cmp(&b.pitch).then(a.start.total_cmp(&b.start)));
        notes
    };
    (a.start - b.start).abs() < BEAT
        && (a.length - b.length).abs() < BEAT
        && a.notes.len() == b.notes.len()
        && bare(a) == bare(b)
        && sorted(a).iter().zip(&sorted(b)).all(|(a, b)| {
            a.pitch == b.pitch
                && (a.start - b.start).abs() < BEAT * 1.5
                && (a.length - b.length).abs() < BEAT * 1.5
                && (a.velocity - b.velocity).abs() < LEVEL
        })
}

/// The same song, apart from note IDs and rounding nobody can hear.
pub fn same(a: &Project, b: &Project) -> bool {
    let shell = |p: &Project| Project {
        tracks: vec![],
        ..p.clone()
    };
    let strip = |t: &cadence_core::Track| cadence_core::Track {
        clips: vec![],
        ..t.clone()
    };
    shell(a) == shell(b)
        && a.tracks.len() == b.tracks.len()
        && a.tracks.iter().zip(&b.tracks).all(|(a, b)| {
            a.clips.len() == b.clips.len()
                && a.clips
                    .iter()
                    .zip(&b.clips)
                    .all(|(a, b)| a.id == b.id && alike(a, b))
                && strip(a) == strip(b)
        })
}

#[cfg(test)]
pub fn contrast(a: &Project, b: &Project) -> Option<String> {
    let shell = |p: &Project| {
        format!(
            "{:?}",
            Project {
                tracks: vec![],
                media: vec![],
                ..p.clone()
            }
        )
    };
    if shell(a) != shell(b) {
        return Some(format!("{}\n{}", shell(a), shell(b)));
    }
    if a.media != b.media {
        return Some(format!(
            "media {:?} {:?}",
            a.media.iter().map(|m| m.id).collect::<Vec<_>>(),
            b.media.iter().map(|m| m.id).collect::<Vec<_>>()
        ));
    }
    for (a, b) in a.tracks.iter().zip(&b.tracks) {
        for (a, b) in a.clips.iter().zip(&b.clips) {
            if a.id != b.id || !alike(a, b) {
                return Some(format!("{a:?}\n{b:?}"));
            }
        }
        let strip = |t: &cadence_core::Track| cadence_core::Track {
            clips: vec![],
            ..t.clone()
        };
        if strip(a) != strip(b) {
            return Some(format!("{:?}\n{:?}", strip(a), strip(b)));
        }
    }
    None
}

pub fn blank() -> Project {
    Project {
        tracks: vec![],
        ..Default::default()
    }
}

pub fn pitch_name(n: u8) -> String {
    let names = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", names[n as usize % 12], i32::from(n) / 12 - 1)
}
