mod drag;
mod menu;
mod range;
#[cfg(test)]
mod tests;

pub use drag::Gesture;
pub(super) use drag::{overlay, poll};
pub(super) use menu::{menu, toolbar};

use super::{Copied, Modal, Studio, style::*};
use anyhow::{Context, Result, ensure};
use cadence_core::*;
use rune::{Key, KeyEvent};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct State {
    free: bool,
    history: BTreeMap<u64, (Vec<u64>, Vec<u64>)>,
}

pub(crate) struct Clipboard {
    bundle: ClipBundle,
    anchor_track: u64,
    top_track: u64,
    document: u64,
}

struct Bounds {
    first: usize,
    last: usize,
    start: f64,
    end: f64,
    shortest: f64,
}

impl Bounds {
    fn new(p: &Project, clips: &[u64]) -> Result<Self> {
        let mut b = Self {
            first: usize::MAX,
            last: 0,
            start: p.length,
            end: 0.,
            shortest: p.length,
        };
        for (row, c) in p.selected_clips(clips)? {
            b.first = b.first.min(row);
            b.last = b.last.max(row);
            b.start = b.start.min(c.start);
            b.end = b.end.max(c.start + c.length);
            b.shortest = b.shortest.min(c.length);
        }
        Ok(b)
    }

    fn motion(&self, total: usize, beats: f64, rows: isize, copy: bool) -> ClipAction {
        let beats = beats.max(-self.start);
        let rows = rows.clamp(-(self.first as isize), (total - 1 - self.last) as isize);
        if copy {
            ClipAction::Duplicate { beats, rows }
        } else {
            ClipAction::Move { beats, rows }
        }
    }
}

impl Studio {
    pub(crate) fn multiple_clips(&self) -> bool {
        self.ui.clip_focus
            && self.selection.panel == Panel::Notes
            && self.selection.notes.is_empty()
            && self.selection.clips.len() > 1
            && self
                .selection
                .clip
                .is_some_and(|id| self.selection.clips.contains(&id))
    }

    pub(crate) fn clip_ids(&self) -> Vec<u64> {
        if !self.ui.clip_focus
            || self.selection.panel != Panel::Notes
            || !self.selection.notes.is_empty()
        {
            return vec![];
        }
        let mut ids: Vec<_> = self.selection.clip.into_iter().collect();
        if self.multiple_clips() {
            ids.extend(
                self.selection
                    .clips
                    .iter()
                    .copied()
                    .filter(|id| Some(*id) != self.selection.clip),
            );
        }
        ids
    }

    pub(crate) fn select_clips(&mut self, ids: &[u64], anchor: Option<u64>) -> Result<()> {
        if ids.is_empty() {
            ensure!(anchor.is_none(), "An empty selection has no anchor");
            self.selection.clips.clear();
            self.selection.notes.clear();
            self.ui.clip_focus = false;
            return Ok(());
        }
        let anchor = anchor.unwrap_or(ids[0]);
        ensure!(ids.contains(&anchor), "Choose an anchor in the selection");
        self.session.project().selected_clips(ids)?;
        self.select(None, Some(anchor), Some(vec![]), Some(Panel::Notes))?;
        self.selection.clips = ids.iter().copied().collect();
        self.ui.clip_focus = true;
        self.reveal_anchor();
        Ok(())
    }

    fn select_here(&mut self, ids: &[u64], anchor: Option<u64>) {
        let viewport = (self.ui.start, self.ui.track_offset.get());
        if let Err(e) = self.select_clips(ids, anchor) {
            self.error(format!("{e:#}"));
        }
        self.ui.start = viewport.0;
        self.ui.track_offset.set(viewport.1);
    }

    fn select_matching(&mut self, ids: Vec<u64>) {
        if ids.is_empty() {
            self.select_here(&[], None);
            self.message("No clips in this range");
            return;
        }
        self.select_here(&ids, self.selection.clip.filter(|c| ids.contains(c)));
        self.message(format!(
            "{} clips selected · Drag to move · Right-click for actions",
            ids.len()
        ));
    }

    pub(crate) fn select_all_clips(&mut self) {
        let ids = self
            .project()
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.id))
            .collect();
        self.select_matching(ids);
    }

    fn remember_phrase(&mut self, before: Vec<u64>) {
        let Some(entry) = self.session.undoable() else {
            return;
        };
        let after = self.clip_ids();
        let history = &mut self.ui.phrases.history;
        let live: BTreeSet<_> = self.session.history().map(|e| e.revision).collect();
        history.retain(|rev, _| live.contains(rev));
        history.insert(entry.revision, (before, after));
    }

    pub(crate) fn restore_phrase(&mut self, undo: bool) {
        let entry = if undo {
            self.session.redoable()
        } else {
            self.session.undoable()
        };
        if let Some(entry) = entry
            && let Some((before, after)) = self.ui.phrases.history.get(&entry.revision)
        {
            let ids = if undo { before.clone() } else { after.clone() };
            self.select_here(&ids, None);
            self.reveal_anchor();
        }
    }

    fn reveal_anchor(&mut self) {
        if !self.ui.clip_focus {
            return;
        }
        let p = self.session.project();
        let Some((t, c)) = self.selection.clip.and_then(|id| p.clip(id)) else {
            return;
        };
        let visible = self.ui.live.layout.get().visible.max(1);
        if let Ok(b) = Bounds::new(p, &self.clip_ids())
            && b.last - b.first < visible
        {
            self.ui.track_offset.set(
                self.ui
                    .track_offset
                    .get()
                    .clamp((b.last + 1).saturating_sub(visible), b.first),
            );
        } else if let Some(row) = p.tracks.iter().position(|track| track.id == t.id) {
            self.ui.track_offset.set(
                self.ui
                    .track_offset
                    .get()
                    .clamp((row + 1).saturating_sub(visible), row),
            );
        }
        if c.start >= self.ui.start + self.ui.beats || c.start + c.length <= self.ui.start {
            self.ui.start =
                (c.start - self.ui.beats * 0.1).clamp(0., (p.length - self.ui.beats).max(0.));
        }
    }

    fn check_phrase_edit(&self) -> Result<()> {
        ensure!(
            self.recording.is_none() && self.input.take.is_none(),
            "Finish recording before arranging clips"
        );
        ensure!(!self.hand_editing(), "Finish the current gesture first");
        ensure!(
            self.session.variation().is_none(),
            "Keep or discard the take before arranging"
        );
        Ok(())
    }

    fn apply_phrase(&mut self, label: &str, action: ClipAction) -> Result<()> {
        self.check_phrase_edit()?;
        let ids = self.clip_ids();
        let change = self.session.stage(
            &[Edit::Arrange {
                clips: ids.clone(),
                action,
            }],
            &[],
        )?;
        let target = match action {
            ClipAction::Delete => vec![],
            ClipAction::Duplicate { .. } | ClipAction::Split { .. } => change.created.clips,
            _ => ids.clone(),
        };
        if self.session.commit(label, Author::You, change.project)? {
            self.changed();
            self.select_here(&target, None);
            self.reveal_anchor();
            self.remember_phrase(ids);
        }
        Ok(())
    }

    fn run_phrase(&mut self, label: &str, action: ClipAction) {
        if let Err(e) = self.apply_phrase(label, action) {
            self.error(format!("{e:#}"));
        }
    }

    fn copy_phrase(&mut self, cut: bool) -> Result<()> {
        let ids = self.clip_ids();
        let p = self.project();
        let b = Bounds::new(p, &ids)?;
        let copy = Clipboard {
            bundle: ClipBundle::capture(p, &ids)?,
            anchor_track: self.selection.track.context("Select a clip first")?,
            top_track: p.tracks[b.first].id,
            document: self.opened_at,
        };
        if cut {
            self.apply_phrase("Cut clips", ClipAction::Delete)?;
        }
        self.clipboard = Some(Copied::Phrase(copy));
        let verb = if cut { "Cut" } else { "Copied" };
        self.message(format!(
            "{verb} {} clips · Ctrl V pastes at the playhead",
            ids.len()
        ));
        Ok(())
    }

    pub(super) fn paste_phrase(&mut self) -> Result<()> {
        self.check_phrase_edit()?;
        let Some(Copied::Phrase(copy)) = &self.clipboard else {
            return Ok(());
        };
        let mut track = self.selection.track.context("Select a destination track")?;
        if copy.document == self.opened_at
            && copy.anchor_track == track
            && self.project().track(copy.top_track).is_some()
        {
            track = copy.top_track;
        }
        let before = self.clip_ids();
        let change = copy.bundle.paste(&self.session, self.status.beat, track)?;
        self.session
            .commit("Paste clips", Author::You, change.project)?;
        self.changed();
        self.select_clips(&change.created.clips, None)?;
        self.remember_phrase(before);
        Ok(())
    }

    pub(super) fn duplicate_phrase(&mut self) {
        if let Ok(b) = Bounds::new(self.project(), &self.clip_ids()) {
            self.run_phrase(
                "Duplicate clips",
                ClipAction::Duplicate {
                    beats: b.end - b.start,
                    rows: 0,
                },
            );
        }
    }

    pub(super) fn split_phrase(&mut self) {
        self.run_phrase(
            "Split clips",
            ClipAction::Split {
                beat: self.status.beat,
            },
        );
    }

    pub(super) fn loop_phrase(&mut self) {
        if let Err(e) = self.check_phrase_edit() {
            self.error(format!("{e:#}"));
            return;
        }
        if let Ok(b) = Bounds::new(self.project(), &self.clip_ids()) {
            self.edit(
                "Loop selection",
                vec![Edit::Loop {
                    start: Some(b.start),
                    end: Some(b.end),
                    enabled: Some(true),
                }],
            );
            if self.project().loop_start == b.start && self.project().loop_end == b.end {
                self.seek(b.start);
            }
        }
    }

    fn will_mute(&self) -> bool {
        self.project()
            .selected_clips(&self.clip_ids())
            .is_ok_and(|clips| clips.iter().any(|(_, c)| !c.muted))
    }

    fn mute_phrase(&mut self) {
        let muted = self.will_mute();
        self.run_phrase(
            if muted { "Mute clips" } else { "Unmute clips" },
            ClipAction::Mute { muted },
        );
    }

    fn nudge_phrase(&mut self, k: &KeyEvent) {
        let Ok(b) = Bounds::new(self.project(), &self.clip_ids()) else {
            return;
        };
        let sign = if matches!(k.key, Key::Left | Key::Up) {
            -1
        } else {
            1
        };
        let beats = self.ui.grid * sign as f64 / if k.mods.alt { 8. } else { 1. };
        let n = self.project().tracks.len();
        if matches!(k.key, Key::Up | Key::Down) {
            self.run_phrase("Move clips to tracks", b.motion(n, 0., sign, false));
        } else if k.mods.shift {
            self.run_phrase(
                "Resize clips",
                ClipAction::Resize {
                    beats: beats.max(MIN_BEAT - b.shortest),
                },
            );
        } else {
            self.run_phrase("Nudge clips", b.motion(n, beats, 0, false));
        }
    }

    pub(crate) fn toggle_clip_snap(&mut self) {
        self.ui.phrases.free = !self.ui.phrases.free;
        self.message(if self.ui.phrases.free {
            "Free clip timing · N to snap again"
        } else {
            "Clip snap on · Shift for fine grid"
        });
    }
}

pub(super) fn key(s: &mut Studio, k: &KeyEvent) -> bool {
    if s.ui.modal.is_some() {
        return false;
    }
    if s.ui.arrange_drag.is_some() {
        return !matches!(k.key, Key::Escape);
    }
    if !s.ui.clip_focus
        || s.selection.panel != Panel::Notes
        || s.hand_editing()
        || s.recording.is_some()
        || s.input.take.is_some()
        || !s.selection.notes.is_empty()
    {
        return false;
    }
    if k.key == Key::Command('a') && !k.mods.shift {
        s.select_all_clips();
        return true;
    }
    if let Key::Text(t) = &k.key
        && !k.mods.ctrl
        && !k.mods.cmd
        && !k.mods.alt
    {
        if t.eq_ignore_ascii_case("m") {
            s.mute_phrase();
            return true;
        }
        if t.eq_ignore_ascii_case("n") {
            s.toggle_clip_snap();
            return true;
        }
    }
    if !s.multiple_clips() {
        return false;
    }
    match k.key {
        Key::Command('c' | 'x') => {
            if let Err(e) = s.copy_phrase(k.key == Key::Command('x')) {
                s.error(format!("{e:#}"));
            }
        }
        Key::Delete | Key::Backspace => s.run_phrase("Delete clips", ClipAction::Delete),
        Key::Left | Key::Right | Key::Up | Key::Down if !k.mods.ctrl && !k.mods.cmd => {
            s.nudge_phrase(k)
        }
        Key::Escape => {
            s.ui.clip_focus = false;
            s.selection.clips.clear();
        }
        _ => return false,
    }
    true
}
