use super::*;
use rune::{Drag, Key, KeyEvent};

fn editable(s: &mut Studio) -> bool {
    if s.recording.is_some() {
        s.message("Tap the drum names to record · Stop recording to edit");
        false
    } else if s.session.variation().is_some() {
        s.message("Keep or discard the take before editing steps");
        false
    } else {
        true
    }
}

fn hits(s: &Studio, g: Grid, pitch: u8) -> Vec<Vec<Note>> {
    let mut row = vec![Vec::new(); g.columns];
    if let Some((_, c)) = s.session.project().clip(g.id) {
        for &n in &c.notes {
            if n.pitch == pitch
                && let Some(i) = g.column(n.start)
            {
                row[i].push(n);
            }
        }
    }
    row
}

fn choose(s: &mut Studio, g: Grid, x: f32, y: f32) -> u8 {
    let nav = s.ui.beat_editor.nav.get_mut();
    nav.lane = nav.top + ((y / g.row) as usize).min(g.rows - 1);
    nav.column = g.at(x);
    nav.part = 0;
    s.ui.beat_editor.keyboard = false;
    s.ui.clip_focus = false;
    nav.pads[nav.lane]
}

pub(super) fn fill(s: &mut Studio, g: Grid, pitch: u8, n: usize) {
    if !editable(s) {
        return;
    }
    let row = hits(s, g, pitch);
    let notes: Vec<_> = (0..g.columns)
        .step_by(g.columns / n)
        .filter(|&i| row[i].is_empty())
        .filter_map(|i| {
            let level = if i.is_multiple_of(g.group) {
                0.88
            } else if (i * 2).is_multiple_of(g.group) {
                0.66
            } else {
                0.46
            };
            g.new_hit(pitch, i, level)
        })
        .collect();
    if notes.is_empty() {
        s.message("Those steps are already filled");
        return;
    }
    s.ui.clip_focus = false;
    s.edit(
        format!("Fill {}", pads::name(pitch)),
        vec![Edit::AddNotes { clip: g.id, notes }],
    );
}

#[derive(PartialEq)]
enum Tool {
    Paint,
    Tap,
    Erase,
    Lift,
    Strength,
    Select(bool),
}

#[derive(Clone, Copy, PartialEq)]
struct Mark {
    id: u64,
    level: f32,
}

pub(super) struct Stroke {
    revision: u64,
    grid: Grid,
    pitch: u8,
    row: Vec<Vec<Note>>,
    tool: Tool,
    marks: Vec<Option<Mark>>,
    previous: usize,
    previous_level: f32,
    first: Option<Note>,
    before: Vec<u64>,
}

impl Stroke {
    fn start(s: &mut Studio, g: Grid, d: &Drag) -> Option<Self> {
        if d.x >= (g.last() + 1) as f32 * g.cell() || s.preview.is_some() {
            return None;
        }
        let pitch = choose(s, g, d.x, d.y);
        let row = hits(s, g, pitch);
        let i = g.at(d.x);
        let index = g.part(d.x, row[i].len());
        let first = row[i].get(index).copied();
        s.ui.beat_editor.nav.get_mut().part = index;
        let tool = if d.press_mods.shift {
            Tool::Select(!first.is_some_and(|n| s.selection.notes.contains(&n.id)))
        } else if !editable(s) {
            return None;
        } else if s.ui.beat_editor.strength && g.head > 0. || d.press_mods.alt {
            Tool::Strength
        } else if let Some(n) = first {
            let delta = s
                .project()
                .seconds_between(g.start + g.beat(i), g.start + n.start)
                * 1000.;
            s.ui.value_tip = Some(format!(
                "{}  ·  {:.0}%  ·  {delta:+.0} ms  ·  Drag up or down for strength",
                pads::name(pitch),
                n.velocity * 100.
            ));
            Tool::Tap
        } else {
            Tool::Paint
        };
        Some(Self {
            revision: s.session.revision(),
            grid: g,
            pitch,
            row,
            tool,
            marks: vec![None; g.columns],
            previous: i,
            previous_level: 0.,
            first,
            before: s.selection.notes.clone(),
        })
    }

    fn apply(&mut self, s: &mut Studio, g: Grid, d: &Drag) {
        let tap = self.tool == Tool::Tap && d.dx.abs() < 4.;
        if self.tool == Tool::Tap {
            if d.dy.abs() >= 4. && d.dy.abs() > d.dx.abs() {
                self.tool = Tool::Lift;
            } else if d.dx.abs() >= 4. || d.phase == Phase::Up {
                self.tool = Tool::Erase;
            } else {
                return;
            }
        }
        let end = if tap || self.tool == Tool::Lift {
            self.previous
        } else {
            g.at(d.x)
        };
        let level = match self.tool {
            Tool::Lift => (self.first.unwrap().velocity - d.dy.round() / 100.).clamp(0., 1.),
            Tool::Strength => {
                let y = d.y - (d.start_y / g.row).floor() * g.row;
                (1. - (y - 2.) / (g.row - 4.)).clamp(0.01, 1.)
            }
            _ => 0.84,
        };
        let mut changed = false;
        let span = self.previous.abs_diff(end);
        for i in self.previous.min(end)..=self.previous.max(end) {
            let column = if self.tool == Tool::Paint {
                i - i % g.stride
            } else {
                i
            };
            let id = if self.tool == Tool::Paint {
                if !self.row[column].is_empty() || g.new_hit(self.pitch, column, level).is_none() {
                    continue;
                }
                0
            } else if let Some(mark) = self.marks[column] {
                mark.id
            } else if let Some(n) = if column == g.at(d.start_x) {
                self.first
            } else if column == end {
                self.row[column]
                    .get(g.part(d.x, self.row[column].len()))
                    .copied()
            } else {
                self.row[column].first().copied()
            } {
                n.id
            } else {
                continue;
            };
            let v = if span == 0 || i == end {
                level
            } else {
                self.previous_level
                    + (level - self.previous_level) * self.previous.abs_diff(i) as f32 / span as f32
            };
            let mark = Some(Mark {
                id,
                level: if self.tool == Tool::Strength {
                    (v * 100.).round() / 100.
                } else {
                    v
                },
            });
            changed |= self.marks[column] != mark;
            self.marks[column] = mark;
        }
        self.previous = end;
        self.previous_level = level;
        if !changed {
            return;
        }
        let mut ids: Vec<_> = self.marks.iter().flatten().map(|m| m.id).collect();
        let clip = g.id;
        let count = ids.len();
        let edits = match self.tool {
            Tool::Paint => {
                let notes = self
                    .marks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, mark)| g.new_hit(self.pitch, i, mark.as_ref()?.level))
                    .collect();
                ids = (s.session.next_id()..s.session.next_id() + count as u64).collect();
                vec![Edit::AddNotes { clip, notes }]
            }
            Tool::Erase => vec![Edit::RemoveNotes {
                clip,
                notes: ids.clone(),
            }],
            Tool::Lift | Tool::Strength => self
                .marks
                .iter()
                .flatten()
                .map(|m| controls::note_edit(clip, m.id, None, None, None, Some(m.level)))
                .collect(),
            Tool::Select(add) => {
                s.selection.notes = self.before.clone();
                if add {
                    s.selection.notes.extend(ids);
                    s.selection.notes.sort_unstable();
                    s.selection.notes.dedup();
                } else {
                    s.selection.notes.retain(|id| !ids.contains(id));
                }
                return;
            }
            Tool::Tap => unreachable!(),
        };
        s.trial(&edits);
        if s.preview.is_none() {
            return;
        }
        if self.tool != Tool::Erase {
            s.selection.notes = ids;
        }
        if self.tool == Tool::Paint && d.phase == Phase::Down {
            s.audition(self.pitch);
        }
        let name = pads::name(self.pitch);
        s.ui.value_tip = Some(match self.tool {
            Tool::Lift | Tool::Strength => format!("{name}  ·  Strength {:.0}%", level * 100.),
            Tool::Paint => {
                format!("{name}  ·  Paint {count}  ·  Drag a hit up or down for strength")
            }
            _ => format!("{name}  ·  Erase {count}"),
        });
    }
}

fn drag(s: &mut Studio, g: Grid, d: &Drag) {
    let Some(mut stroke) = (if d.phase == Phase::Down {
        Stroke::start(s, g, d)
    } else {
        s.ui.beat_editor.stroke.take()
    }) else {
        return;
    };
    if Some(stroke.grid.id) != s.selection.clip
        || stroke.revision != s.session.revision()
        || stroke.grid.snap != s.ui.grid
        || stroke.grid.bar != g.bar
        || (s.session.variation().is_some() || s.recording.is_some())
            && !matches!(stroke.tool, Tool::Select(_))
    {
        s.ui.value_tip = None;
        s.cancel_preview();
        if Some(stroke.grid.id) == s.selection.clip && stroke.revision == s.session.revision() {
            s.selection.notes = stroke.before;
        }
        s.normalize_selection();
        return;
    }
    if !d.cancelled() {
        stroke.apply(s, g, d);
    }
    if d.phase == Phase::Up {
        let label = match stroke.tool {
            Tool::Paint => "Paint drum hits",
            Tool::Lift | Tool::Strength => "Shape drum strength",
            _ => "Erase drum hits",
        };
        if d.cancelled() || s.preview.is_none() && !matches!(stroke.tool, Tool::Select(_)) {
            s.selection.notes = stroke.before;
        }
        s.end_trial(label, d);
        s.normalize_selection();
    } else {
        s.ui.beat_editor.stroke = Some(stroke);
    }
}

fn erase(s: &mut Studio, g: Grid, id: u64) {
    if editable(s) {
        s.edit(
            "Erase drum hit",
            vec![Edit::RemoveNotes {
                clip: g.id,
                notes: vec![id],
            }],
        );
    }
}

fn key(s: &mut Studio, g: Grid, k: &KeyEvent) -> bool {
    if s.ui.beat_editor.stroke.is_some() {
        return false;
    }
    let nav = s.ui.beat_editor.nav.get_mut();
    let pitch = nav.pads[nav.lane];
    let (column, part) = (nav.column, nav.part);
    let row = hits(s, g, pitch);
    let part = part.min(row[column].len().saturating_sub(1));
    let hit = row[column].get(part).copied();
    let nav = s.ui.beat_editor.nav.get_mut();
    nav.part = part;
    match &k.key {
        Key::Left if part > 0 => nav.part -= 1,
        Key::Right if part + 1 < row[column].len() => nav.part += 1,
        Key::Left | Key::Right => {
            let left = k.key == Key::Left;
            nav.column = if left {
                column.saturating_sub(1)
            } else {
                (column + 1).min(g.last())
            };
            nav.part = if left {
                row[nav.column].len().saturating_sub(1)
            } else {
                0
            };
        }
        Key::Up | Key::Down => {
            let lane = if k.key == Key::Up {
                nav.lane.saturating_sub(1)
            } else {
                (nav.lane + 1).min(nav.pads.len() - 1)
            };
            nav.show_lane(lane, g.rows);
            nav.part = 0;
        }
        Key::PageUp | Key::PageDown => {
            nav.bar = if k.key == Key::PageUp {
                g.bar.saturating_sub(1)
            } else {
                (g.bar + 1).min(g.bars - 1)
            };
            nav.part = 0;
        }
        Key::Enter if k.mods.shift => {
            if let Some(n) = hit {
                if s.selection.notes.contains(&n.id) {
                    s.selection.notes.retain(|id| *id != n.id);
                } else {
                    s.selection.notes.push(n.id);
                }
            }
        }
        Key::Enter | Key::Delete | Key::Backspace => {
            if let Some(n) = hit {
                erase(s, g, n.id);
            } else if k.key == Key::Enter && editable(s) {
                let snapped = column - column % g.stride;
                if row[snapped].is_empty()
                    && let Some(note) = g.new_hit(pitch, snapped, 0.84)
                {
                    s.edit(
                        "Add drum hit",
                        vec![Edit::AddNotes {
                            clip: g.id,
                            notes: vec![note],
                        }],
                    );
                    s.audition(pitch);
                }
            }
        }
        Key::Text(t) if matches!(t.as_str(), "+" | "=" | "-") => {
            if let Some(n) = hit
                && editable(s)
            {
                let delta = if t == "-" { -0.05 } else { 0.05 };
                let v = (n.velocity + delta).clamp(0.01, 1.);
                s.edit(
                    "Shape drum strength",
                    vec![controls::note_edit(g.id, n.id, None, None, None, Some(v))],
                );
            }
        }
        _ => return false,
    }
    s.ui.beat_editor.keyboard = true;
    s.ui.clip_focus = false;
    true
}

pub(super) fn surface(g: Grid, strength: bool) -> El {
    el().key("beat-grid")
        .size(g.width, g.height())
        .clip_rounded(0.)
        .role("group")
        .label("Drum steps")
        .focusable(true)
        .help("Click to toggle · Drag to paint or erase · Drag up for strength · Shift to select")
        .cursor(if strength {
            Cursor::ResizeNs
        } else {
            Cursor::Crosshair
        })
        .on_focus_change(|s: &mut Studio, focused, tx| {
            s.ui.beat_editor.keyboard = focused && tx.by_keys();
            s.ui.focus_tip = focused.then(|| {
                "Arrows to move · Enter toggles · + / − strength · Page Up / Down for bars".into()
            });
        })
        .on_pointer_move_local(move |s: &mut Studio, e, tx| {
            let y = if let Some(stroke) = &s.ui.beat_editor.stroke {
                let nav = s.ui.beat_editor.nav.borrow();
                nav.pads
                    .iter()
                    .position(|p| *p == stroke.pitch)
                    .unwrap_or(nav.top)
                    .saturating_sub(nav.top)
            } else {
                (e.y / g.row).floor() as usize
            };
            let mut x = (e.x / g.cell()).floor() as usize;
            if g.stride > 1
                && !strength
                && !tx.mods().shift
                && !tx.mods().alt
                && !x.is_multiple_of(g.stride)
                && x <= g.last()
            {
                let nav = s.ui.beat_editor.nav.borrow();
                if let Some(&pitch) = nav.pads.get(nav.top + y)
                    && s.clip().is_some_and(|c| {
                        !c.notes
                            .iter()
                            .any(|n| n.pitch == pitch && g.column(n.start) == Some(x))
                    })
                {
                    x -= x % g.stride;
                }
            }
            let offset = if x > g.last() {
                HIDDEN
            } else {
                [x as f32 * g.cell(), y as f32 * g.row]
            };
            s.ui.beat_editor.lights.hover.set(offset);
            tx.live_only();
        })
        .on_hover_change(|s: &mut Studio, over, tx| {
            if !over {
                s.ui.beat_editor.lights.hover.set(HIDDEN);
            }
            tx.live_only();
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                tx.focus("beat-grid", false);
            }
            drag(s, g, d);
        })
        .on_secondary_press_local(move |s: &mut Studio, e, tx| {
            tx.instant();
            if e.x < (g.last() + 1) as f32 * g.cell() {
                let pitch = choose(s, g, e.x, e.y);
                let row = hits(s, g, pitch);
                let slot = &row[g.at(e.x)];
                if let Some(n) = slot.get(g.part(e.x, slot.len())) {
                    erase(s, g, n.id);
                }
            }
        })
        .on_key(move |s: &mut Studio, k, tx| {
            tx.instant();
            key(s, g, k)
        })
}
