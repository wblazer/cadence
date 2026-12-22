use crate::*;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

mod arrange;
mod launch;
pub use arrange::{ClipAction, ClipBundle};

pub const MAX_EDITS: usize = 1024;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Created {
    pub tracks: Vec<u64>,
    pub clips: Vec<u64>,
    pub notes: Vec<u64>,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub project: Arc<Project>,
    pub created: Created,
}

struct Allocator {
    next: u64,
    created: Created,
}

impl Allocator {
    fn new(next: u64, batch: &[Edit]) -> Self {
        let mut next = next;
        for edit in batch {
            use Edit::*;
            let reserved = match edit {
                AddTrack { id, .. }
                | AddBus { id, .. }
                | DuplicateTrack { id, .. }
                | AddClip { id, .. }
                | DuplicateClip { id, .. }
                | Split { id, .. } => *id,
                _ => None,
            };
            next = next.max(reserved.unwrap_or(0).saturating_add(1));
            if let AddClip { notes, .. } | AddNotes { notes, .. } | ReplaceNotes { notes, .. } =
                edit
            {
                for note in notes {
                    next = next.max(note.id.saturating_add(1));
                }
            }
        }
        Self {
            next,
            created: Created::default(),
        }
    }

    fn id(&mut self, requested: Option<u64>) -> Result<u64> {
        let id = requested.unwrap_or_else(|| {
            let id = self.next;
            self.next = self.next.saturating_add(1);
            id
        });
        ensure!((1..=MAX_ID).contains(&id), "Invalid ID {id}");
        Ok(id)
    }

    fn track(&mut self, id: Option<u64>) -> Result<u64> {
        let id = self.id(id)?;
        self.created.tracks.push(id);
        Ok(id)
    }

    fn clip(&mut self, id: Option<u64>) -> Result<u64> {
        let id = self.id(id)?;
        self.created.clips.push(id);
        Ok(id)
    }

    fn note(&mut self, note: NoteInput) -> Result<Note> {
        let id = self.id((note.id > 0).then_some(note.id))?;
        self.created.notes.push(id);
        Ok(Note {
            id,
            start: note.start,
            length: note.length,
            pitch: note.pitch,
            velocity: note.velocity,
        })
    }

    fn notes(&mut self, notes: &[NoteInput]) -> Result<Vec<Note>> {
        ensure!(notes.len() <= MAX_NOTES, "Too many notes");
        notes.iter().map(|n| self.note(*n)).collect()
    }

    fn copy_clip(&mut self, clip: &mut Clip, id: Option<u64>) -> Result<()> {
        clip.id = self.clip(id)?;
        for n in &mut clip.notes {
            n.id = self.id(None)?;
            self.created.notes.push(n.id);
        }
        Ok(())
    }
}

impl Project {
    pub fn track_mut(&mut self, id: u64) -> Result<&mut Track> {
        self.tracks
            .iter_mut()
            .find(|t| t.id == id)
            .with_context(|| format!("No track {id}"))
    }

    pub fn clip_mut(&mut self, id: u64) -> Result<&mut Clip> {
        self.tracks
            .iter_mut()
            .flat_map(|t| &mut t.clips)
            .find(|c| c.id == id)
            .with_context(|| format!("No clip {id}"))
    }

    fn take_clip(&mut self, id: u64) -> Result<(u64, Clip)> {
        for track in &mut self.tracks {
            if let Some(i) = track.clips.iter().position(|c| c.id == id) {
                return Ok((track.id, track.clips.remove(i)));
            }
        }
        anyhow::bail!("No clip {id}")
    }

    pub fn extend_to(&mut self, end: f64) {
        if end > self.length + 1e-8 {
            let whole_song = self.loop_start == 0. && self.loop_end == self.length;
            self.length = self.bar_start(self.bars_until(end)).min(MAX_BEATS);
            if whole_song {
                self.loop_end = self.length;
            }
        }
    }

    fn add_clip(&mut self, track: u64, clip: Clip) -> Result<()> {
        self.extend_to(clip.start + clip.length);
        self.track_mut(track)?.clips.push(clip);
        Ok(())
    }

    pub fn apply(
        &self,
        batch: &[Edit],
        next_id: u64,
        presets: &[(String, Patch)],
    ) -> Result<Change> {
        ensure!(
            (1..=MAX_EDITS).contains(&batch.len()),
            "Use 1–{MAX_EDITS} edits per change"
        );
        let mut new = self.clone();
        ensure!(
            batch.len() == 1 || !batch.iter().any(|e| matches!(e, Edit::LaunchTake { .. })),
            "Apply a launcher take on its own"
        );
        let mut ids = Allocator::new(next_id.max(self.next_id()), batch);
        for (i, edit) in batch.iter().enumerate() {
            new.apply_one(edit, &mut ids, presets)
                .with_context(|| format!("Edit {}", i + 1))?;
            if !matches!(edit, Edit::AddTrack { .. }) {
                new.check_size()?;
            }
        }
        self.finish_change(new, ids)
    }

    fn finish_change(&self, mut new: Project, ids: Allocator) -> Result<Change> {
        let before: HashMap<_, _> = self.tracks.iter().map(|t| (t.id, t)).collect();
        for t in &mut new.tracks {
            if t.clips.is_empty() || before.get(&t.id).is_some_and(|old| old.clips == t.clips) {
                continue;
            }
            t.clips
                .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
            for c in &mut t.clips {
                c.notes.sort_by(|a, b| {
                    a.start
                        .total_cmp(&b.start)
                        .then(a.pitch.cmp(&b.pitch))
                        .then(a.id.cmp(&b.id))
                });
            }
        }
        new.reconcile_sources(self);
        new.validate()?;
        Ok(Change {
            project: Arc::new(new),
            created: ids.created,
        })
    }

    pub fn reconcile_sources(&mut self, previous: &Project) {
        if self.media.is_empty() {
            return;
        }
        let mut used = HashSet::new();
        for t in &mut self.tracks {
            for stack in t.clips.iter().filter_map(|c| c.takes.as_ref()) {
                used.extend(stack.sources());
            }
            let mut regions = t.clips.iter().filter_map(|c| c.audio.map(|a| a.source));
            let first = regions.next();
            used.extend(first);
            used.extend(regions);
            used.extend(
                t.clips
                    .iter()
                    .filter_map(|c| Some(c.audio?.original?.source)),
            );
            if !t.plays_samples() || t.patch.sample.is_some() {
                t.sample_source = None;
                continue;
            }
            let prior = t.sample_source.or_else(|| {
                previous
                    .track(t.id)
                    .filter(|old| old.plays_samples())
                    .and_then(Track::key_source)
            });
            t.sample_source = prior.filter(|&id| {
                Some(id) != first
                    && t.clips
                        .iter()
                        .any(|c| !c.notes.is_empty() || c.audio.is_some_and(|a| a.source == id))
            });
            used.extend(t.sample_source);
        }
        self.media.retain(|source| used.contains(&source.id));
    }

    fn apply_one(
        &mut self,
        edit: &Edit,
        ids: &mut Allocator,
        presets: &[(String, Patch)],
    ) -> Result<()> {
        match edit {
            Edit::Tempo { .. }
            | Edit::TimeMap { .. }
            | Edit::TempoPoint { .. }
            | Edit::RemoveTempo { .. }
            | Edit::Meter { .. }
            | Edit::RemoveMeter { .. } => self.edit_conductor(edit)?,
            Edit::Rename { name } => self.name = name.clone(),
            Edit::Length { beats } => {
                self.length = *beats;
                self.loop_end = self.loop_end.min(*beats);
                if self.loop_start >= self.loop_end {
                    self.loop_start = 0.;
                }
            }
            Edit::Loop {
                start,
                end,
                enabled,
            } => {
                set(&mut self.loop_start, start);
                set(&mut self.loop_end, end);
                set(&mut self.looping, enabled);
            }
            Edit::Swing { amount } => self.swing = *amount,
            Edit::Metronome { enabled } => self.metronome = *enabled,
            Edit::Master { gain } => self.master = *gain,
            Edit::AddTrack {
                id,
                name,
                instrument,
                color,
            } => {
                let instrument = instrument.unwrap_or_default();
                self.tracks.push(Track {
                    id: ids.track(*id)?,
                    name: name.clone().unwrap_or_else(|| instrument.name().into()),
                    color: color.unwrap_or((self.tracks.len() % COLOR_COUNT as usize) as u8),
                    patch: Patch {
                        instrument,
                        ..Patch::default()
                    },
                    ..Track::default()
                });
            }
            Edit::RemoveTrack { track } => {
                let index = self.track_index(*track)?;
                let removed = self.tracks.remove(index);
                for t in &mut self.tracks {
                    t.routing.disconnect(&removed);
                    if t.print_source == Some(*track) {
                        t.print_source = None;
                    }
                }
                self.midi.remove_track(*track);
            }
            Edit::AddBus {
                id,
                name,
                tracks,
                return_fx,
            } => {
                self.add_bus(ids.track(*id)?, name.as_deref(), tracks, *return_fx)?;
            }
            Edit::Output { track, target } => self.track_mut(*track)?.routing.output = *target,
            Edit::Send {
                track,
                target,
                db,
                pre,
            } => {
                self.track_mut(*track)?.routing.send(*target, *db, *pre)?;
            }
            Edit::Duck { track, sidechain } => self.track_mut(*track)?.routing.duck = *sidechain,
            Edit::DuplicateTrack { track, id } => {
                let index = self.track_index(*track)?;
                let mut t = self.tracks[index].clone();
                t.name = format!("{} copy", t.name.chars().take(59).collect::<String>());
                t.id = ids.track(*id)?;
                t.print_source = None;
                t.color = t.color.wrapping_add(1) % COLOR_COUNT;
                for c in &mut t.clips {
                    ids.copy_clip(c, None)?;
                }
                self.tracks.insert(index + 1, t);
            }
            Edit::MoveTrack { track, index } => {
                ensure!(*index < self.tracks.len(), "Track index out of range");
                let from = self.track_index(*track)?;
                let t = self.tracks.remove(from);
                self.tracks.insert(*index, t);
            }
            Edit::Track {
                track,
                name,
                color,
                muted,
                solo,
                gain,
                pan,
                reverb,
                delay,
            } => {
                let t = self.track_mut(*track)?;
                set(&mut t.name, name);
                set(&mut t.color, color);
                set(&mut t.muted, muted);
                set(&mut t.solo, solo);
                set(&mut t.gain, gain);
                set(&mut t.pan, pan);
                set(&mut t.reverb, reverb);
                set(&mut t.delay, delay);
            }
            Edit::Patch { track, patch } => {
                let t = self.track_mut(*track)?;
                patch.apply_to(&mut t.patch)?;
                if patch.instrument.is_some() || patch.graph.is_some() {
                    t.use_builtin_voice();
                }
                if let Some(id) = patch.sample_source {
                    ensure!(
                        t.plays_samples(),
                        "Choose Sampler as the instrument or layer first"
                    );
                    ensure!(
                        t.sample_source == Some(id)
                            || t.clips
                                .iter()
                                .any(|c| c.audio.is_some_and(|a| a.source == id)),
                        "Choose the source of an audio clip on this track"
                    );
                    t.patch.sample = None;
                    t.sample_source = Some(id);
                }
            }
            Edit::Preset { track, name } => {
                let (_, p) = presets
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(name))
                    .with_context(|| format!("Unknown preset “{name}”"))?;
                let t = self.track_mut(*track)?;
                t.patch = p.clone();
                t.use_builtin_voice();
            }
            Edit::PluginRack { track, plugins } => {
                validate_plugins(plugins)?;
                self.track_mut(*track)?.plugins.clone_from(plugins);
            }
            Edit::Inserts { track, effects } => {
                if let Some(id) = track {
                    self.track_mut(*id)?.inserts = effects.clone();
                } else {
                    self.inserts = effects.clone();
                }
            }
            Edit::Automate {
                track,
                param,
                points,
            } => {
                let t = self.track_mut(*track)?;
                t.automation.retain(|a| a.param != *param);
                if !points.is_empty() {
                    t.automation.push(Automation {
                        param: *param,
                        points: points.clone(),
                    });
                }
            }
            Edit::MidiRoute {
                channel,
                track,
                clip,
            } => {
                self.midi.channel = *channel;
                self.midi.track = *track;
                self.midi.clip = *clip;
            }
            Edit::MidiLearn {
                channel,
                cc,
                track,
                param,
            } => {
                self.midi.assign(*channel, *cc, *track, *param)?;
            }
            Edit::Performance { clip, points } => {
                self.clip_mut(*clip)?.performance.clone_from(points);
            }
            Edit::PerformanceRange {
                clip,
                controller,
                start,
                end,
                points,
            } => self
                .clip_mut(*clip)?
                .write_controller(*controller, *start, *end, points)?,
            Edit::AddClip {
                track,
                id,
                name,
                start,
                length,
                notes,
            } => {
                let name = name
                    .clone()
                    .unwrap_or_else(|| format!("Phrase {}", self.clip_count() + 1));
                self.add_clip(
                    *track,
                    Clip {
                        id: ids.clip(*id)?,
                        name,
                        start: *start,
                        length: *length,
                        muted: false,
                        audio: None,
                        performance: vec![],
                        takes: None,
                        notes: ids.notes(notes)?,
                    },
                )?;
            }
            Edit::Comp { clip, action } => self.comp(*clip, *action)?,
            Edit::Arrange { clips, action } => self.arrange(clips, *action, ids)?,
            Edit::LaunchTake { runs, end } => self.launch_take(runs, *end, ids)?,
            Edit::RemoveClip { clip } => {
                self.take_clip(*clip)?;
                self.midi.forget_clip(*clip);
            }
            Edit::DuplicateClip {
                clip,
                id,
                start,
                track,
            } => {
                let (source, c) = self
                    .clip(*clip)
                    .with_context(|| format!("No clip {clip}"))?;
                let mut copy = c.clone();
                ids.copy_clip(&mut copy, *id)?;
                copy.start = start.unwrap_or(c.start + c.length);
                if copy.audio.is_some() && !self.conductor.tempos().is_empty() {
                    copy.length = self.beat_span(copy.start, self.duration(c.start, c.length));
                }
                self.add_clip(track.unwrap_or(source.id), copy)?;
            }
            Edit::Clip {
                clip,
                track,
                name,
                start,
                length,
                muted,
                audio,
            } => {
                let (prev, mut c) = self.take_clip(*clip)?;
                let original_seconds = self.duration(c.start, c.length);
                if track.is_some_and(|id| id != prev) || audio.is_some() {
                    self.midi.forget_clip(*clip);
                }
                set(&mut c.name, name);
                set(&mut c.start, start);
                set(&mut c.muted, muted);
                if c.audio.is_some() || audio.is_some() {
                    let update = audio.unwrap_or_default();
                    let existing = c.audio.is_some();
                    let info = c.audio.get_or_insert_with(AudioRegion::default);
                    let original = info.offset + original_seconds * info.speed;
                    ensure!(
                        c.takes.is_none() || update.source.is_none_or(|id| id == info.source),
                        "Print the comp first to replace its lead source"
                    );
                    if update.source.is_some_and(|id| id != info.source) {
                        info.original = update.original;
                        info.print_end = update.print_end;
                    }
                    set(&mut info.source, &update.source);
                    set(&mut info.speed, &update.speed);
                    set(&mut info.gain, &update.gain);
                    set(&mut info.reverse, &update.reverse);
                    ensure!(
                        (0.25..=4.).contains(&info.speed),
                        "Audio speed must be 0.25–4"
                    );
                    if let Some(length) = length {
                        c.length = *length;
                        if info.reverse && update.offset.is_none() {
                            info.offset = original - self.duration(c.start, c.length) * info.speed;
                            if info.offset.abs() < 1e-9 {
                                info.offset = 0.;
                            }
                        }
                    } else if existing && update.speed.is_some() {
                        c.length = self.beat_span(c.start, (original - info.offset) / info.speed);
                    } else if existing && start.is_some() && !self.conductor.tempos().is_empty() {
                        c.length = self.beat_span(c.start, original_seconds);
                    }
                    set(&mut info.offset, &update.offset);
                    let seconds = self.duration(c.start, c.length);
                    info.fade_in = update.fade_in.unwrap_or_else(|| info.fade_in.min(seconds));
                    info.fade_out = update
                        .fade_out
                        .unwrap_or_else(|| info.fade_out.min(seconds));
                    if update.fade_in.is_some() {
                        info.fade_in_range = [0., 1.];
                    }
                    if update.fade_out.is_some() {
                        info.fade_out_range = [0., 1.];
                    }
                    set(&mut info.fade_in_range, &update.fade_in_range);
                    set(&mut info.fade_out_range, &update.fade_out_range);
                } else if let Some(length) = length {
                    c.length = *length;
                    c.performance.retain(|point| point.beat < c.length);
                    c.notes.retain(|n| n.start + MIN_BEAT <= c.length);
                    for n in &mut c.notes {
                        n.length = n.length.min(c.length - n.start);
                    }
                }
                self.add_clip(track.unwrap_or(prev), c)?;
            }
            Edit::Split { clip, beat, id } => {
                let (track, mut left) = self.take_clip(*clip)?;
                let split = beat - left.start;
                ensure!(
                    split >= MIN_BEAT && left.length - split >= MIN_BEAT,
                    "Split inside a clip"
                );
                let mut right = Clip {
                    id: ids.clip(*id)?,
                    start: *beat,
                    length: left.length - split,
                    muted: left.muted,
                    name: left.name.clone(),
                    audio: left.audio,
                    performance: left.split_performance(split),
                    takes: left.takes.clone(),
                    notes: vec![],
                };
                left.length = split;
                if let Some(a) = left.audio {
                    let left_seconds = self.duration(left.start, left.length);
                    let seconds = self.duration(left.start, left.length + right.length);
                    left.audio = Some(a.slice(0., left_seconds, seconds));
                    right.audio = Some(a.slice(left_seconds, seconds, seconds));
                }
                for mut n in std::mem::take(&mut left.notes) {
                    let end = n.start + n.length;
                    if n.start + MIN_BEAT <= split {
                        left.notes.push(Note {
                            length: n.length.min(split - n.start),
                            ..n
                        });
                        if end - split < MIN_BEAT {
                            continue;
                        }
                        n.id = ids.id(None)?;
                        ids.created.notes.push(n.id);
                    }
                    n.start = (n.start - split).max(0.);
                    n.length = end - split - n.start;
                    if n.length >= MIN_BEAT {
                        right.notes.push(n);
                    }
                }
                self.add_clip(track, left)?;
                self.add_clip(track, right)?;
            }
            Edit::AddNotes { clip, notes } | Edit::ReplaceNotes { clip, notes } => {
                let c = self.clip_mut(*clip)?;
                ensure!(
                    c.audio.is_none(),
                    "Draw notes in a separate MIDI clip, not an audio region"
                );
                if matches!(edit, Edit::ReplaceNotes { .. }) {
                    c.notes.clear();
                }
                c.notes.extend(ids.notes(notes)?);
            }
            Edit::RemoveNotes { clip, notes } => {
                let c = self.clip_mut(*clip)?;
                let remove = check_selection(c, notes)?;
                c.notes.retain(|n| !remove.contains(&n.id));
            }
            Edit::Note {
                clip,
                note,
                start,
                length,
                pitch,
                velocity,
            } => {
                let n = self
                    .clip_mut(*clip)?
                    .notes
                    .iter_mut()
                    .find(|n| n.id == *note)
                    .with_context(|| format!("No note {note} in clip {clip}"))?;
                set(&mut n.start, start);
                set(&mut n.length, length);
                set(&mut n.pitch, pitch);
                set(&mut n.velocity, velocity);
            }
            Edit::Transpose {
                clip,
                notes,
                semitones,
            } => {
                self.transform(*clip, notes, |n, _| {
                    let p = n.pitch as i32 + *semitones as i32;
                    ensure!((0..=127).contains(&p), "Transpose would leave MIDI range");
                    n.pitch = p as u8;
                    Ok(())
                })?;
            }
            Edit::Quantize {
                clip,
                notes,
                grid,
                strength,
            } => {
                ensure!((MIN_BEAT..=16.).contains(grid), "Invalid quantization grid");
                let strength = strength.unwrap_or(1.);
                ensure!(
                    (0. ..=1.).contains(&strength),
                    "Strength must be between 0 and 1"
                );
                self.transform(*clip, notes, |n, length| {
                    let target = (n.start / grid).round() * grid;
                    n.start = (n.start + (target - n.start) * strength)
                        .clamp(0., (length - n.length).max(0.));
                    Ok(())
                })?;
            }
            Edit::Humanize {
                clip,
                notes,
                timing,
                velocity,
                seed,
            } => {
                ensure!(
                    (0. ..=1.).contains(timing),
                    "Humanize timing must be 0–1 beats"
                );
                check_unit(*velocity, "Velocity variation")?;
                let mut seed = seed.unwrap_or(41);
                let mut noise = || {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (seed >> 32) as f64 / (u32::MAX as f64) * 2. - 1.
                };
                self.transform(*clip, notes, |n, length| {
                    n.start = (n.start + noise() * timing).clamp(0., (length - n.length).max(0.));
                    n.velocity = (n.velocity + noise() as f32 * velocity).clamp(0.01, 1.);
                    Ok(())
                })?;
            }
            Edit::Reverse { clip, notes } => self.transform(*clip, notes, |n, length| {
                n.start = (length - n.start - n.length).max(0.);
                Ok(())
            })?,
            Edit::Velocity {
                clip,
                notes,
                velocity,
            } => self.transform(*clip, notes, |n, _| {
                n.velocity = *velocity;
                Ok(())
            })?,
        }
        Ok(())
    }

    fn transform(
        &mut self,
        clip: u64,
        notes: &Option<Vec<u64>>,
        mut f: impl FnMut(&mut Note, f64) -> Result<()>,
    ) -> Result<()> {
        let c = self.clip_mut(clip)?;
        ensure!(c.audio.is_none(), "Use a MIDI clip for note edits");
        let selection = notes
            .as_ref()
            .map(|ids| check_selection(c, ids))
            .transpose()?;
        for n in &mut c.notes {
            if selection.as_ref().is_none_or(|ids| ids.contains(&n.id)) {
                f(n, c.length)?;
            }
        }
        Ok(())
    }

    fn track_index(&self, id: u64) -> Result<usize> {
        self.tracks
            .iter()
            .position(|t| t.id == id)
            .with_context(|| format!("No track {id}"))
    }
}

fn check_selection(c: &Clip, notes: &[u64]) -> Result<HashSet<u64>> {
    ensure!(c.audio.is_none(), "Use a MIDI clip for note edits");
    let ids: HashSet<_> = notes.iter().copied().collect();
    ensure!(ids.len() == notes.len(), "A note ID was repeated");
    ensure!(
        c.notes.iter().filter(|n| ids.contains(&n.id)).count() == ids.len(),
        "Some notes aren't in clip {}",
        c.id
    );
    Ok(ids)
}

fn set<T: Clone>(dest: &mut T, value: &Option<T>) {
    if let Some(value) = value {
        dest.clone_from(value);
    }
}

impl PatchUpdate {
    fn apply_to(&self, p: &mut Patch) -> Result<()> {
        if self.clear_graph == Some(true) {
            ensure!(
                self.graph.is_none(),
                "Choose a graph or clear one, not both"
            );
            p.graph = None;
        } else if let Some(graph) = &self.graph {
            p.graph = Some(Arc::new(graph.clone()));
        }
        if self.clear_fx_graph == Some(true) {
            ensure!(
                self.fx_graph.is_none(),
                "Choose an effect graph or clear one, not both"
            );
            p.fx_graph = None;
        } else if let Some(graph) = &self.fx_graph {
            p.fx_graph = Some(Arc::new(graph.clone()));
        }
        macro_rules! merge {
            ($($field:ident),+) => { $(set(&mut p.$field, &self.$field);)+ };
        }
        merge!(
            instrument,
            fx_wet,
            layer_mix,
            sample_start,
            sample_end,
            layer_semitones,
            wave_a,
            wave_b,
            detune,
            interval,
            morph,
            fm,
            tone,
            resonance,
            motion,
            width,
            attack,
            decay,
            sustain,
            release,
            lfo_rate,
            mods
        );
        if self.clear_layer == Some(true) {
            ensure!(
                self.layer.is_none(),
                "Choose a layer or clear one, not both"
            );
            p.layer = None;
        } else if self.layer.is_some() {
            p.layer = self.layer;
        }
        Ok(())
    }
}
