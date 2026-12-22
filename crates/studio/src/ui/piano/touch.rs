use super::*;
use std::time::{Duration, Instant};

pub(super) const INTERVAL: Duration = Duration::from_millis(32);

#[derive(Clone)]
pub(crate) enum Gesture {
    Pan(Window),
    Key(u8),
    Edit {
        origin: f64,
        follow: bool,
        before: Arc<[u64]>,
        clip_focus: bool,
        clip: u64,
        revision: u64,
        kind: Kind,
    },
}

#[derive(Clone)]
pub(crate) enum Kind {
    Draw {
        id: u64,
        pitch: u8,
    },
    Change {
        note: Note,
        last: (f64, i16),
        resize: bool,
        copy: bool,
        ids: Arc<HashSet<u64>>,
    },
    Select,
    Velocity {
        anchor: Option<Note>,
        ids: Arc<HashSet<u64>>,
    },
}

impl Kind {
    fn label(&self) -> &'static str {
        match self {
            Self::Draw { .. } => "Draw note",
            Self::Change { resize: true, .. } => "Resize notes",
            Self::Change { copy: true, .. } => "Copy notes",
            Self::Change { .. } => "Move notes",
            Self::Velocity {
                anchor: Some(_), ..
            } => "Change velocity",
            Self::Velocity { .. } => "Ramp velocity",
            Self::Select => "Select notes",
        }
    }
}

impl Studio {
    pub(in crate::ui) fn add_note_group(&mut self, label: &str, notes: Vec<NoteInput>) {
        let Some(c) = self.clip() else { return };
        let end = notes.iter().map(|n| n.start + n.length).fold(0., f64::max);
        let mut edits = vec![];
        if end > c.length + 1e-8 {
            let m = self.project().measure(c.start + end - 1e-9);
            let bar = m.numerator as f64 * m.pulse();
            let length = ((end / bar - 1e-9).ceil() * bar)
                .max(end)
                .min(MAX_BEATS - c.start);
            edits.push(crate::ui::controls::clip_move(
                c.id,
                None,
                None,
                Some(length),
            ));
        }
        edits.push(Edit::AddNotes { clip: c.id, notes });
        let before = self.session.revision();
        self.edit(label, edits);
        if self.session.revision() != before {
            self.ui.clip_focus = false;
            self.reveal_notes();
        }
    }

    fn editable_notes(&mut self) -> bool {
        if self.recording.is_some() || self.input.take.is_some() {
            self.error("Finish recording before editing notes");
            false
        } else if self.session.variation().is_some_and(|v| v.side == Side::B) {
            self.error("Keep or discard take B before editing");
            false
        } else {
            true
        }
    }
}

impl Roll {
    pub fn hit(&self, c: &Clip, x: f32, y: f32) -> Option<Note> {
        let pitch = self.pitch(y);
        c.notes
            .iter()
            .rev()
            .find(|n| {
                if n.pitch != pitch {
                    return false;
                }
                let start = self.x(n.start);
                start <= x && x < (self.x(n.start + n.length)).max(start + 2.5)
            })
            .copied()
    }

    pub fn resize_hit(&self, n: &Note, x: f32) -> bool {
        let right = self.x(n.start + n.length);
        let width = right - self.x(n.start);
        width >= 7. && right - x < (width * 0.33).min(8.)
    }

    pub fn erase(&self, s: &mut Studio, x: f32, y: f32) {
        if let Some(n) = s.clip().and_then(|c| self.hit(c, x, y))
            && s.editable_notes()
        {
            s.ui.clip_focus = false;
            s.edit(
                "Erase note",
                vec![Edit::RemoveNotes {
                    clip: self.clip,
                    notes: vec![n.id],
                }],
            );
        }
    }

    fn begin(&self, s: &mut Studio, d: &Drag, velocity: bool) -> Option<Kind> {
        let c = s.clip()?;
        let mods = d.press_mods;
        if velocity {
            let anchor = if mods.shift {
                None
            } else {
                Some(self.stem(s, c, d.x, d.y)?)
            };
            if let Some(n) = anchor
                && !s.selection.notes.contains(&n.id)
            {
                s.selection.notes = vec![n.id];
            }
            return Some(Kind::Velocity {
                anchor,
                ids: Arc::new(s.selection.notes.iter().copied().collect()),
            });
        }
        if let Some(n) = self.hit(c, d.x, d.y) {
            if mods.shift {
                if s.selection.notes.contains(&n.id) {
                    s.selection.notes.retain(|id| *id != n.id);
                    return None;
                }
                s.selection.notes.push(n.id);
            } else if d.clicks == 2 && !mods.alt && !mods.ctrl && !mods.cmd {
                self.erase(s, d.x, d.y);
                return None;
            } else if !s.selection.notes.contains(&n.id) {
                s.selection.notes = vec![n.id];
            }
            let resize = self.resize_hit(&n, d.x) && !mods.alt;
            let ids = Arc::new(s.selection.notes.iter().copied().collect());
            s.audition(n.pitch);
            s.ui.value_tip = Some(note_tip(s, &n));
            Some(Kind::Change {
                note: n,
                last: (0., 0),
                resize,
                copy: mods.alt,
                ids,
            })
        } else if mods.shift {
            if !mods.alt {
                s.selection.notes.clear();
            }
            Some(Kind::Select)
        } else {
            let pitch = self.pitch(d.y);
            s.audition(pitch);
            Some(Kind::Draw {
                id: s.session.next_id(),
                pitch,
            })
        }
    }

    pub fn drag(&self, s: &mut Studio, d: &Drag, velocity: bool) {
        if d.phase == Phase::Down {
            if s.hand_editing() || !s.editable_notes() {
                return;
            }
            let before = s.selection.notes.clone().into();
            let clip_focus = s.ui.clip_focus;
            let Some(kind) = self.begin(s, d, velocity) else {
                return;
            };
            s.ui.clip_focus = false;
            s.ui.piano_drag = Some(Gesture::Edit {
                origin: self.start,
                follow: s.ui.roll.follow,
                before,
                clip_focus,
                clip: self.clip,
                revision: s.session.revision(),
                kind,
            });
        }
        let Some(Gesture::Edit {
            origin,
            follow,
            before,
            clip_focus,
            clip,
            revision,
            kind,
        }) = s.ui.piano_drag.clone()
        else {
            return;
        };
        let stale = clip != self.clip
            || s.selection.clip != Some(clip)
            || revision != s.session.revision()
            || s.recording.is_some()
            || s.ui.modal.is_some()
            || s.input.take.is_some();
        if stale || d.cancelled() || d.phase == Phase::Up {
            s.ui.marquee = None;
            s.ui.roll.ramp = None;
            s.ui.roll.edge = None;
            s.ui.piano_drag = None;
            if stale || d.cancelled() {
                s.ui.value_tip = None;
                s.cancel_preview();
                if !stale {
                    s.selection.notes = before.to_vec();
                    s.ui.clip_focus = clip_focus;
                    s.ui.note_start = origin;
                    s.ui.roll.follow = follow;
                }
            } else {
                let next = s.session.next_id();
                s.end_trial(kind.label(), d);
                if revision != s.session.revision()
                    && let Kind::Change {
                        copy: true, ids, ..
                    } = kind
                {
                    s.selection.notes = (next..next + ids.len() as u64).collect();
                }
            }
            s.normalize_selection();
            return;
        }

        let mut d = *d;
        if !velocity && d.phase == Phase::Move {
            if self.edge_speed(&d) != 0. {
                let since = s.ui.roll.edge.map_or_else(Instant::now, |(_, at)| at);
                s.ui.roll.edge = Some((d, since));
            } else {
                s.ui.roll.edge = None;
            }
            d.start_x += self.x(origin);
            d.dx = d.x - d.start_x;
        }
        let free = d.press_mods.ctrl || d.press_mods.cmd;
        match kind {
            Kind::Draw { id, pitch } => {
                let at = self.time(d.start_x);
                let cursor = self.time(d.x);
                let live = d.dx.abs() > 2.;
                let (start, end) = if free {
                    if live {
                        (at.min(cursor), at.max(cursor))
                    } else {
                        (at, at + self.grid)
                    }
                } else {
                    let first = (at / self.grid).floor();
                    let other = if live {
                        (cursor / self.grid).floor()
                    } else {
                        first
                    };
                    (
                        first.min(other) * self.grid,
                        (first.max(other) + 1.) * self.grid,
                    )
                };
                let start = start.clamp(0., self.length - MIN_BEAT);
                let length = (end.min(self.length) - start).max(MIN_BEAT);
                let pitch = if d.dy.abs() > self.row() * 0.6 {
                    self.pitch(d.y)
                } else {
                    pitch
                };
                let n = Note {
                    id,
                    pitch,
                    start,
                    length,
                    velocity: 0.82,
                };
                if let Some(prev) = s.clip().and_then(|c| c.notes.iter().find(|n| n.id == id)) {
                    if prev == &n {
                        return;
                    }
                    if prev.pitch != pitch {
                        s.audition(pitch);
                    }
                }
                s.trial(&[Edit::AddNotes {
                    clip,
                    notes: vec![n.into()],
                }]);
                if s.preview.is_some() {
                    s.selection.notes = vec![id];
                    s.ui.value_tip = Some(note_tip(s, &n));
                }
            }
            Kind::Change {
                note,
                last,
                resize,
                copy,
                ids,
            } => {
                if d.phase == Phase::Down {
                    return;
                }
                let raw = f64::from(d.dx / self.width()) * self.span;
                let delta = if d.dx.abs() < 2. {
                    0.
                } else if free {
                    raw
                } else {
                    (raw / self.grid).round() * self.grid
                };
                let semitones = if resize || d.dy.abs() < 2. {
                    0
                } else {
                    self.pitch(d.y) as i16 - note.pitch as i16
                };
                let Some((_, c)) = s.session.project().clip(clip) else {
                    return;
                };
                if (delta, semitones) == last {
                    return;
                }
                if let Some(Gesture::Edit {
                    kind: Kind::Change { last, .. },
                    ..
                }) = &mut s.ui.piano_drag
                {
                    *last = (delta, semitones);
                }
                let (edit, offset, shift) = shifted(c, &ids, delta, semitones, resize, copy);
                if offset == 0. && shift == 0 {
                    s.cancel_preview();
                    s.ui.value_tip = Some(note_tip(s, &note));
                    return;
                }
                let pitch = (note.pitch as i16 + shift) as u8;
                if !resize && last.1 != shift {
                    s.audition(pitch);
                }
                let n = Note {
                    start: if resize {
                        note.start
                    } else {
                        note.start + offset
                    },
                    length: if resize {
                        note.length + offset
                    } else {
                        note.length
                    },
                    pitch,
                    ..note
                };
                s.trial(&[edit]);
                s.ui.value_tip = Some(format!(
                    "{}  ·  {}",
                    kind_label(resize, copy, ids.len()),
                    note_tip(s, &n)
                ));
            }
            Kind::Select => {
                let (x0, x1) = (d.x.min(d.start_x), d.x.max(d.start_x));
                let (y0, y1) = (d.y.min(d.start_y), d.y.max(d.start_y));
                s.ui.marquee = Some([x0, y0, x1 - x0, y1 - y0]);
                if let Some(c) = s.clip() {
                    let keep: HashSet<_> = if d.press_mods.alt {
                        before.iter().copied().collect()
                    } else {
                        HashSet::new()
                    };
                    s.selection.notes = c
                        .notes
                        .iter()
                        .filter(|n| {
                            keep.contains(&n.id)
                                || (self.x(n.start) < x1
                                    && self.x(n.start + n.length) > x0
                                    && self
                                        .y(n.pitch)
                                        .is_some_and(|y| y < y1 && y + self.row() > y0))
                        })
                        .map(|n| n.id)
                        .collect();
                    s.ui.value_tip =
                        Some(format!("{} selected", note_count(s.selection.notes.len())));
                }
            }
            Kind::Velocity { anchor, ids } => self.velocity(s, &d, anchor, &ids),
        }
    }

    fn edge_speed(&self, d: &Drag) -> f64 {
        if d.dx.abs() < 8. {
            return 0.;
        }
        let pixels = if d.x < 10. && self.start > 0. {
            d.x - 10.
        } else if d.x > self.width() - 10. && self.start + self.span < self.length {
            d.x - self.width() + 10.
        } else {
            0.
        };
        f64::from(pixels.clamp(-30., 30.) / self.width()) * self.span
    }

    pub(super) fn scroll_drag(&self, s: &mut Studio, d: &Drag) -> bool {
        let delta = self.edge_speed(d);
        if delta == 0. || !matches!(s.ui.piano_drag, Some(Gesture::Edit { .. })) {
            s.ui.roll.edge = None;
            return false;
        }
        s.ui.note_start = (self.start + delta).clamp(0., self.length - self.span);
        s.ui.roll.follow = false;
        let mut moved = self.clone();
        moved.start = s.ui.note_start;
        moved.drag(s, d, false);
        true
    }

    pub fn velocity_y(&self, velocity: f32) -> f32 {
        self.velocities - 4. - velocity * (self.velocities - 9.)
    }

    fn stem(&self, s: &Studio, c: &Clip, x: f32, y: f32) -> Option<Note> {
        let selected: HashSet<_> = s.selection.notes.iter().copied().collect();
        c.notes
            .iter()
            .filter_map(|n| {
                let dx = (self.x(n.start) + 2. - x).abs();
                let dy = (self.velocity_y(n.velocity) - y).abs();
                (dx <= 6. && self.x(n.start) >= 0. && self.x(n.start) < self.width())
                    .then_some((n, (dx * dx + dy * dy, !selected.contains(&n.id))))
            })
            .min_by(|a, b| a.1.0.total_cmp(&b.1.0).then(a.1.1.cmp(&b.1.1)))
            .map(|(n, _)| *n)
    }

    fn velocity(&self, s: &mut Studio, d: &Drag, anchor: Option<Note>, ids: &HashSet<u64>) {
        let Some((_, c)) = s.session.project().clip(self.clip) else {
            return;
        };
        let val = |y: f32| ((self.velocities - 4. - y) / (self.velocities - 9.)).clamp(0.01, 1.);
        let mut first = val(d.start_y);
        let mut last = val(d.y);
        if let Some(n) = anchor {
            if d.press_mods.ctrl || d.press_mods.cmd {
                last = (n.velocity - d.dy / 500.).clamp(0.01, 1.);
            }
            first = n.velocity;
        } else {
            s.ui.roll.ramp = Some([
                d.start_x,
                self.velocity_y(first),
                d.x,
                self.velocity_y(last),
            ]);
            if d.dx.abs() < 2. {
                s.cancel_preview();
                s.ui.value_tip = Some("Drag across notes to draw a velocity ramp".into());
                return;
            }
        }
        let mut count = 0;
        let notes = c
            .notes
            .iter()
            .map(|n| {
                let mut out: NoteInput = (*n).into();
                if !ids.is_empty() && !ids.contains(&n.id) {
                    return out;
                }
                if anchor.is_some() {
                    out.velocity = if d.press_mods.alt {
                        last
                    } else {
                        (n.velocity + (last - first)).clamp(0.01, 1.)
                    };
                } else {
                    let x = self.x(n.start) + 2.;
                    if x < d.x.min(d.start_x) - 3. || x > d.x.max(d.start_x) + 3. {
                        return out;
                    }
                    out.velocity = first + (last - first) * ((x - d.start_x) / d.dx).clamp(0., 1.);
                }
                count += 1;
                out
            })
            .collect();
        if count == 0 {
            s.cancel_preview();
        } else {
            s.trial(&[Edit::ReplaceNotes {
                clip: self.clip,
                notes,
            }]);
        }
        s.ui.value_tip = Some(format!(
            "Velocity   {:.0}% → {:.0}%   ·   {}",
            first * 100.,
            last * 100.,
            note_count(count)
        ));
    }

    pub fn keys(&self, s: &mut Studio, d: &Drag) {
        let pitch = self.pitch(d.y);
        if d.press_mods.shift {
            if d.phase == Phase::Down
                && let Some(c) = s.clip()
            {
                let notes: Vec<_> = c
                    .notes
                    .iter()
                    .filter(|n| n.pitch == pitch)
                    .map(|n| n.id)
                    .collect();
                s.ui.clip_focus = false;
                if d.press_mods.alt {
                    s.selection.notes.extend(notes);
                    s.selection.notes.sort_unstable();
                    s.selection.notes.dedup();
                } else {
                    s.selection.notes = notes;
                }
                s.message(format!(
                    "{}  ·  {} selected",
                    pitch_name(pitch),
                    note_count(s.selection.notes.len())
                ));
            }
            return;
        }
        if let Some(Gesture::Key(prev)) = s.ui.piano_drag {
            if prev == pitch && d.phase != Phase::Up {
                return;
            }
            s.key_up(prev);
        }
        if d.phase == Phase::Up {
            s.ui.piano_drag = None;
        } else {
            s.key_down(pitch, 0.82);
            s.ui.piano_drag = Some(Gesture::Key(pitch));
        }
    }
}

fn kind_label(resize: bool, copy: bool, count: usize) -> String {
    let action = if resize {
        "Resize"
    } else if copy {
        "Copy"
    } else {
        "Move"
    };
    format!("{action} {count}")
}

fn note_tip(s: &Studio, n: &Note) -> String {
    let start = s.clip().map_or(0., |c| c.start) + n.start;
    format!(
        "{}  ·  {}  ·  at {:.4}  ·  {:.4} beats  ·  {:.0}%",
        pitch_name(n.pitch),
        s.project().stamp(start),
        n.start,
        n.length,
        n.velocity * 100.
    )
}
