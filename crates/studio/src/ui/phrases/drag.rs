use super::*;
use crate::{
    studio::Selection,
    ui::{arrange::clip_at, controls::clip_move, layout::Layout},
};
use rune::{Drag, El, Mods, Phase, Tx};
use std::time::{Duration, Instant};

enum Tool {
    Clips {
        id: u64,
        ids: Vec<u64>,
        bounds: Bounds,
        copy: bool,
        trim: bool,
    },
    Marquee {
        hit: Option<u64>,
        add: bool,
    },
    Draw {
        track: u64,
        at: f64,
    },
    Reorder {
        track: u64,
        from: usize,
    },
}

pub struct Gesture {
    tool: Tool,
    before: Selection,
    focus: bool,
    editor: (f64, f64, i32, i8, bool),
    start: f64,
    offset: usize,
    follow: bool,
    beat: f64,
    row: usize,
    origin_y: f32,
    layout: Layout,
    dx: f32,
    dy: f32,
    quantum: f64,
    fine: bool,
    bypass: bool,
    pointer: [f32; 2],
    moved: bool,
    last_scroll: Instant,
    scroll_rows: f32,
    action: Option<ClipAction>,
    targets: Vec<u64>,
    highlight: BTreeSet<u64>,
}

impl Gesture {
    fn new(s: &Studio, tool: Tool, d: &Drag, l: Layout, row: usize) -> Self {
        let fine = d.press_mods.shift;
        let scale = s.ui.beats / l.timeline() as f64;
        let beat = s.ui.start + f64::from(d.x) * scale;
        Self {
            tool,
            before: s.selection.clone(),
            focus: s.ui.clip_focus,
            editor: (
                s.ui.note_start,
                s.ui.note_beats,
                s.ui.center_pitch,
                s.ui.octave,
                s.ui.audio_focus,
            ),
            start: s.ui.start,
            offset: l.offset(s),
            follow: s.ui.follow,
            beat,
            row,
            origin_y: d.y,
            layout: l,
            dx: 0.,
            dy: 0.,
            quantum: if fine {
                s.ui.grid
            } else if scale > 0.25 {
                4.
            } else {
                1.
            },
            fine,
            bypass: s.ui.phrases.free,
            pointer: [d.x, d.y],
            moved: false,
            last_scroll: Instant::now(),
            scroll_rows: 0.,
            action: None,
            targets: vec![],
            highlight: BTreeSet::new(),
        }
    }

    fn snap(&self, delta: f64) -> f64 {
        if self.bypass {
            delta
        } else {
            (delta / self.quantum).round() * self.quantum
        }
    }

    fn beat_at(&self, s: &Studio) -> f64 {
        s.ui.start + (self.pointer[0] / self.layout.timeline()).clamp(0., 1.) as f64 * s.ui.beats
    }

    fn row_at(&self, s: &Studio) -> usize {
        let local = (self.pointer[1] / self.layout.track_h).floor().max(0.) as usize;
        (self.layout.offset(s) + local.min(self.layout.visible - 1))
            .min(s.project().tracks.len() - 1)
    }

    pub(super) fn preview_ids(&self) -> Option<&BTreeSet<u64>> {
        (self.moved && (matches!(self.tool, Tool::Marquee { .. }) || !self.targets.is_empty()))
            .then_some(&self.highlight)
    }

    fn hover_rows(&self, s: &Studio) -> isize {
        let rows = (self.dy / self.layout.track_h).round() as isize;
        let top = self.layout.offset(s) as isize - self.row as isize;
        (self.layout.offset(s) as isize - self.offset as isize + rows)
            .clamp(top, top + self.layout.visible as isize - 1)
    }

    fn edge(&self) -> [f32; 2] {
        fn axis(value: f32, extent: f32, margin: f32) -> f32 {
            ((value - extent + margin) / margin).clamp(0., 1.) - (1. - value / margin).clamp(0., 1.)
        }
        let x = if matches!(self.tool, Tool::Reorder { .. }) || self.dx.abs() < 4. {
            0.
        } else {
            axis(self.pointer[0], self.layout.timeline(), 26.)
        };
        let y = if matches!(
            self.tool,
            Tool::Draw { .. } | Tool::Clips { trim: true, .. }
        ) || self.dy.abs() < 4.
        {
            0.
        } else {
            axis(self.pointer[1], self.layout.tracks_h, 16.)
        };
        [x, y]
    }

    fn update(&mut self, s: &mut Studio) {
        let p = s.session.project();
        if !matches!(self.tool, Tool::Marquee { .. })
            && (s.recording.is_some() || s.input.take.is_some() || s.session.variation().is_some())
        {
            s.ui.value_tip = Some("Finish the take before arranging".into());
            return;
        }
        let delta = s.ui.start - self.start
            + f64::from(self.dx) * s.ui.beats / f64::from(self.layout.timeline());
        match &self.tool {
            Tool::Marquee { add, .. } => {
                let end = self.beat_at(s);
                let row = self.row_at(s);
                self.highlight = if *add {
                    s.clip_ids().into_iter().collect()
                } else {
                    BTreeSet::new()
                };
                let hits = intersect(p, self.row, row, self.beat.min(end), self.beat.max(end));
                self.highlight.extend(hits);
                s.ui.value_tip = Some(format!(
                    "{} clips   ·   {} – {}   ·   Esc cancels",
                    self.highlight.len(),
                    p.stamp(self.beat.min(end)),
                    p.stamp(self.beat.max(end))
                ));
            }
            Tool::Reorder { from, .. } => {
                let to = self.row_at(s);
                s.ui.value_tip = Some(format!(
                    "Move {}   ·   Track {} → {}",
                    p.tracks[*from].name,
                    from + 1,
                    to + 1
                ));
            }
            Tool::Draw { track, at } => {
                let end = self.snap((self.beat + delta).max(0.));
                let start = at.min(end);
                let length =
                    (at - end)
                        .abs()
                        .max(if self.bypass { MIN_BEAT } else { self.quantum });
                s.trial(&[Edit::AddClip {
                    track: *track,
                    id: None,
                    name: None,
                    start,
                    length,
                    notes: vec![],
                }]);
            }
            Tool::Clips {
                id,
                ids,
                bounds,
                copy,
                trim,
            } => {
                if *trim {
                    let length = self.trim_length(p, *id, delta);
                    s.trial(&[clip_move(*id, None, None, Some(length))]);
                    return;
                }
                let action =
                    bounds.motion(p.tracks.len(), self.snap(delta), self.hover_rows(s), *copy);
                if self.action == Some(action) {
                    return;
                }
                self.action = Some(action);
                let result = s.session.stage(
                    &[Edit::Arrange {
                        clips: ids.clone(),
                        action,
                    }],
                    &[],
                );
                match result {
                    Ok(change) => {
                        self.targets = if *copy {
                            change.created.clips
                        } else {
                            ids.clone()
                        };
                        self.highlight = self.targets.iter().copied().collect();
                        let verb = if *copy { "Copy" } else { "Move" };
                        let timing = if self.bypass {
                            "Free".into()
                        } else if self.fine {
                            grid_name(self.quantum)
                        } else {
                            "Snap".into()
                        };
                        let (track, clip) = change.project.clip(self.targets[0]).unwrap();
                        s.ui.value_tip = Some(format!(
                            "{verb} {}   ·   {}   ·   {}   ·   {timing}   ·   Esc cancels",
                            ids.len(),
                            track.name,
                            change.project.stamp(clip.start)
                        ));
                        if ids.len() == 1 {
                            s.install_preview(change.project);
                        } else {
                            s.preview = Some(change.project);
                        }
                    }
                    Err(e) => {
                        s.cancel_preview();
                        s.ui.value_tip = None;
                        s.error(format!("{e:#}"));
                    }
                }
            }
        }
    }

    fn trim_length(&self, p: &Project, id: u64, delta: f64) -> f64 {
        let (_, c) = p.clip(id).unwrap();
        if let Some(a) = c.audio
            && let Some(sample) = p.sample(a.source)
        {
            let max = if a.reverse {
                a.offset / a.speed + p.duration(c.start, c.length)
            } else {
                (sample.seconds() - a.offset) / a.speed
            };
            let max = p.beat_span(c.start, max);
            let min =
                MIN_BEAT.max(p.beat_span(c.start, 1. / (a.speed * sample.sample_rate as f64)));
            let target = if self.fine {
                self.snap(c.length + delta)
            } else {
                c.length + delta
            };
            target.clamp(min.min(max), max)
        } else {
            (c.length + self.snap(delta)).max(if self.bypass { MIN_BEAT } else { self.quantum })
        }
    }

    fn finish(self, s: &mut Studio, d: &Drag) {
        s.ui.value_tip = None;
        match self.tool {
            Tool::Marquee { hit, .. } => {
                let mut chosen = self.highlight;
                if !self.moved
                    && let Some(id) = hit
                {
                    chosen = s.clip_ids().into_iter().collect();
                    if !chosen.remove(&id) {
                        chosen.insert(id);
                    }
                }
                let anchor = s
                    .selection
                    .clip
                    .filter(|id| self.focus && chosen.contains(id))
                    .or_else(|| hit.filter(|id| chosen.contains(id)))
                    .or_else(|| {
                        s.project()
                            .tracks
                            .iter()
                            .flat_map(|t| &t.clips)
                            .find(|c| chosen.contains(&c.id))
                            .map(|c| c.id)
                    });
                s.select_here(&chosen.into_iter().collect::<Vec<_>>(), anchor);
            }
            Tool::Clips {
                id,
                ref ids,
                trim,
                copy,
                ..
            } => {
                if !self.moved {
                    if self.fine
                        && let Some(anchor) = self.before.clip
                        && self.focus
                        && let Ok(pair) = s.project().selected_clips(&[anchor, id])
                    {
                        let [(a, left), (b, right)] = pair[..] else {
                            return;
                        };
                        let hits = intersect(
                            s.project(),
                            a,
                            b,
                            left.start.min(right.start),
                            (left.start + left.length).max(right.start + right.length),
                        );
                        s.select_here(&hits, Some(anchor));
                    } else {
                        s.select_here(&[id], None);
                    }
                    if d.clicks >= 2
                        && !self.fine
                        && let Some(c) = s.clip()
                    {
                        s.act(Command::Seek { beat: c.start });
                        s.ui.split = 0.43;
                    }
                    return;
                }
                if s.preview.is_some() {
                    let label = match (trim, copy, ids.len()) {
                        (true, _, _) => "Resize clip",
                        (_, true, 1) => "Duplicate clip",
                        (_, false, 1) => "Move clip",
                        (_, true, _) => "Duplicate clips",
                        _ => "Move clips",
                    };
                    let rev = s.session.revision();
                    s.end_trial(label, d);
                    if !trim && s.session.revision() != rev {
                        s.select_here(&self.targets, None);
                        if ids.len() > 1 {
                            s.reveal_anchor();
                            s.remember_phrase(ids.clone());
                        }
                    }
                }
            }
            Tool::Draw { track, at } => {
                if self.moved {
                    let id = s.session.next_id();
                    let rev = s.session.revision();
                    s.end_trial("Draw clip", d);
                    if s.session.revision() != rev {
                        s.select_here(&[id], None);
                    }
                } else if d.clicks >= 2 && s.session.variation().is_none() {
                    let rev = s.session.revision();
                    s.edit(
                        "New clip",
                        vec![Edit::AddClip {
                            track,
                            id: None,
                            name: None,
                            start: at,
                            length: 4.,
                            notes: vec![],
                        }],
                    );
                    s.ui.clip_focus = rev != s.session.revision();
                } else {
                    s.act(Command::Seek { beat: at });
                }
            }
            Tool::Reorder { track, from } => {
                let index = self.row_at(s);
                if self.moved && index != from && s.session.variation().is_none() {
                    s.edit("Move track", vec![Edit::MoveTrack { track, index }]);
                    s.select_lane(track, None);
                }
            }
        }
    }
}

fn intersect(p: &Project, a: usize, b: usize, start: f64, end: f64) -> Vec<u64> {
    p.tracks[a.min(b)..=a.max(b)]
        .iter()
        .flat_map(|t| &t.clips)
        .filter(|c| c.start < end && c.start + c.length > start)
        .map(|c| c.id)
        .collect()
}

impl Studio {
    pub(in crate::ui) fn moving_track(&self, l: Layout) -> Option<(usize, f32)> {
        let g = self.ui.arrange_drag.as_ref()?;
        if let Tool::Reorder { from, .. } = g.tool
            && g.moved
        {
            let y = (from - g.offset) as f32 * g.layout.track_h + g.dy;
            return Some((from, y.clamp(0., l.tracks_h - l.track_h)));
        }
        None
    }

    pub(in crate::ui) fn clip_highlight(&self, id: u64) -> bool {
        if let Some(g) = &self.ui.arrange_drag
            && g.moved
            && (matches!(g.tool, Tool::Marquee { .. })
                || !g.targets.is_empty() && self.preview.is_some())
        {
            return g.highlight.contains(&id);
        }
        self.selection.clip == Some(id)
            || self.multiple_clips() && self.selection.clips.contains(&id)
    }

    pub(in crate::ui) fn target_lane(&self) -> Option<u64> {
        if let Some(g) = &self.ui.arrange_drag
            && let Some(id) = g.targets.first()
            && let Some((t, _)) = self.timeline().clip(*id)
        {
            return Some(t.id);
        }
        self.selection.track
    }

    pub(in crate::ui) fn cancel_arrangement(&mut self) {
        if let Some(g) = self.ui.arrange_drag.take() {
            self.cancel_preview();
            self.ui.value_tip = None;
            self.selection = g.before;
            self.ui.clip_focus = g.focus;
            (
                self.ui.note_start,
                self.ui.note_beats,
                self.ui.center_pitch,
                self.ui.octave,
                self.ui.audio_focus,
            ) = g.editor;
            (self.ui.start, self.ui.follow) = (g.start, g.follow);
            self.ui.track_offset.set(g.offset);
        }
    }

    pub(in crate::ui) fn arrange_drag(&mut self, d: &Drag, l: Layout, mods: Mods) {
        if d.phase == Phase::Down {
            if self.hand_editing() {
                return;
            }
            let scale = self.ui.beats / l.timeline() as f64;
            let beat = self.ui.start + f64::from(d.x) * scale;
            let row = l.offset(self) + (d.y / l.track_h).floor() as usize;
            let Some(t) = self.project().tracks.get(row) else {
                return;
            };
            let track = t.id;
            let hit = clip_at(self, t, beat);
            let g = if d.press_mods.ctrl || d.press_mods.cmd {
                Gesture::new(
                    self,
                    Tool::Marquee {
                        hit: hit.map(|c| c.id),
                        add: d.press_mods.shift,
                    },
                    d,
                    l,
                    row,
                )
            } else if let Some(c) = hit {
                let id = c.id;
                let ids = if self.multiple_clips() && self.selection.clips.contains(&id) {
                    self.clip_ids()
                } else {
                    vec![id]
                };
                let trim = ids.len() == 1
                    && (c.start + c.length - beat) < scale * 8.
                    && c.length > scale * 12.;
                let Ok(bounds) = Bounds::new(self.project(), &ids) else {
                    return;
                };
                let g = Gesture::new(
                    self,
                    Tool::Clips {
                        id,
                        ids: ids.clone(),
                        bounds,
                        copy: d.press_mods.alt,
                        trim,
                    },
                    d,
                    l,
                    row,
                );
                self.select_here(&ids, None);
                g
            } else {
                let mut g = Gesture::new(self, Tool::Draw { track, at: beat }, d, l, row);
                if !g.bypass {
                    g.tool = Tool::Draw {
                        track,
                        at: (beat / g.quantum).floor() * g.quantum,
                    };
                }
                self.select_lane(track, None);
                g
            };
            self.ui.arrange_drag = Some(g);
        }
        self.drag_event(d, mods);
    }

    pub(in crate::ui) fn track_drag(&mut self, d: &Drag, track: u64, from: usize, l: Layout) {
        if d.phase == Phase::Down && !self.hand_editing() {
            let mut g = Gesture::new(self, Tool::Reorder { track, from }, d, l, from);
            g.origin_y += (from - l.offset(self)) as f32 * l.track_h;
            self.ui.arrange_drag = Some(g);
        }
        self.drag_event(d, d.press_mods);
    }

    fn drag_event(&mut self, d: &Drag, mods: Mods) {
        if d.cancelled() {
            self.cancel_arrangement();
            return;
        }
        let Some(mut g) = self.ui.arrange_drag.take() else {
            return;
        };
        if d.phase == Phase::Move && (g.moved || d.dx.abs().max(d.dy.abs()) >= 4.) {
            if !g.moved {
                g.last_scroll = Instant::now();
            }
            g.moved = true;
            (g.dx, g.dy) = (d.dx, d.dy);
            g.bypass = self.ui.phrases.free || mods.ctrl || mods.cmd;
            g.pointer = [d.x, g.origin_y + d.dy];
            g.update(self);
        }
        if d.phase == Phase::Up {
            g.finish(self, d);
        } else {
            self.ui.arrange_drag = Some(g);
        }
    }
}

pub(in crate::ui) fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    let Some(g) = &s.ui.arrange_drag else {
        return false;
    };
    let [x, y] = g.edge();
    if !g.moved || [x, y] == [0., 0.] {
        return false;
    }
    let mut g = s.ui.arrange_drag.take().unwrap();
    let now = Instant::now();
    let dt = now.duration_since(g.last_scroll).as_secs_f32().min(0.06);
    g.last_scroll = now;
    let old = (s.ui.start, g.layout.offset(s));
    let max = (s.session.project().length - s.ui.beats).max(0.);
    s.ui.start = (old.0 + f64::from(x * dt * 0.72) * s.ui.beats).clamp(0., max);
    g.scroll_rows += y * dt * 9.;
    let rows = g.scroll_rows.trunc() as isize;
    g.scroll_rows -= rows as f32;
    s.ui.track_offset.set(
        old.1
            .saturating_add_signed(rows)
            .min(s.project().tracks.len().saturating_sub(g.layout.visible)),
    );
    let changed = old != (s.ui.start, s.ui.track_offset.get());
    if changed {
        if old.0 != s.ui.start {
            s.ui.follow = false;
        }
        g.update(s);
    }
    s.ui.arrange_drag = Some(g);
    tx.wake_after(Duration::from_millis(16));
    changed
}

pub(in crate::ui) fn overlay(s: &Studio, l: Layout, area: El) -> El {
    let Some(g) = &s.ui.arrange_drag else {
        return area;
    };
    if !g.moved {
        return area;
    }
    match g.tool {
        Tool::Marquee { .. } => {
            let a = (((g.beat - s.ui.start) / s.ui.beats) as f32 * l.timeline())
                .clamp(0., l.timeline());
            let b = (g.origin_y + (g.offset as f32 - l.offset(s) as f32) * l.track_h)
                .clamp(0., l.tracks_h);
            let x = g.pointer[0].clamp(0., l.timeline());
            let y = g.pointer[1].clamp(0., l.tracks_h);
            area.child(
                panel(
                    (a - x).abs().max(2.),
                    (b - y).abs().max(2.),
                    accent().alpha(0.1),
                )
                .border(1.5, accent())
                .radius(3.)
                .absolute(a.min(x), b.min(y))
                .inert(),
            )
        }
        Tool::Reorder { from, .. } => {
            let to = g.row_at(s);
            let y = (to - l.offset(s) + usize::from(to > from)) as f32 * l.track_h;
            area.child(
                panel(l.timeline(), 3., accent())
                    .absolute(0., (y - 1.5).clamp(0., l.tracks_h - 3.))
                    .inert(),
            )
        }
        _ => area,
    }
}
