use super::{Modal, icons::*, live, style::*};
use crate::Studio;
use cadence_core::*;
use rune::{Color, Cursor, Drag, El, Phase, Shape, canvas, el};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone)]
pub enum Gesture {
    Draw {
        id: u64,
        start: f64,
        pitch: u8,
    },
    Change {
        selected: Arc<HashSet<u64>>,
        at: u8,
        sounding: u8,
        resize: bool,
        copy: bool,
    },
    Velocity {
        ids: Vec<u64>,
    },
    Select,
    Key(u8),
}

pub(super) fn shifted(
    clip: &Clip,
    selected: &HashSet<u64>,
    mut delta: f64,
    mut shift: i16,
    resize: bool,
    copy: bool,
) -> (Edit, f64, i16) {
    let chosen = |n: &&Note| selected.contains(&n.id);
    if !resize {
        for n in clip.notes.iter().filter(chosen) {
            shift = shift.clamp(-(n.pitch as i16), 127 - n.pitch as i16);
            delta = delta.clamp(-n.start, (clip.length - n.start - n.length).max(0.));
        }
    }
    let move_note = |n: &Note| {
        let mut input: NoteInput = (*n).into();
        if resize {
            input.length =
                (n.length + delta).clamp(MIN_BEAT, (clip.length - n.start).max(MIN_BEAT));
        } else {
            input.start += delta;
            input.pitch = (n.pitch as i16 + shift) as u8;
        }
        input
    };
    let edit = if copy {
        let notes = clip
            .notes
            .iter()
            .filter(chosen)
            .map(|n| NoteInput {
                id: 0,
                ..move_note(n)
            })
            .collect();
        Edit::AddNotes {
            clip: clip.id,
            notes,
        }
    } else {
        let notes = clip
            .notes
            .iter()
            .map(|n| {
                if selected.contains(&n.id) {
                    move_note(n)
                } else {
                    (*n).into()
                }
            })
            .collect();
        Edit::ReplaceNotes {
            clip: clip.id,
            notes,
        }
    };
    (edit, delta, shift)
}

#[derive(Clone)]
struct Roll {
    w: f32,
    h: f32,
    keys: f32,
    ruler: f32,
    velocities: f32,
    pitches: Vec<u8>,
    clip: u64,
    length: f64,
    start: f64,
    span: f64,
    grid: f64,
    kit: bool,
}

impl Roll {
    fn new(s: &Studio, clip: &Clip, w: f32, h: f32) -> Self {
        let kit = s
            .track()
            .is_some_and(|t| t.patch.instrument == Instrument::Kit);
        let ruler = if h < 173. { 19. } else { 24. };
        let velocities = if h < 155. {
            0.
        } else {
            (h * 0.18).clamp(30., 59.).round()
        };
        let usable = h - ruler - velocities;
        let pitches = if kit {
            let mut rows = vec![49, 46, 42, 41, 39, 38, 37, 36];
            for n in &clip.notes {
                if !rows.contains(&n.pitch) {
                    rows.push(n.pitch);
                }
            }
            if usable > 156. {
                rows.extend([75, 70, 51]);
            }
            rows.sort_unstable_by(|a, b| b.cmp(a));
            rows.dedup();
            rows
        } else {
            let span = clip
                .notes
                .iter()
                .map(|n| n.pitch)
                .max()
                .unwrap_or(0)
                .saturating_sub(clip.notes.iter().map(|n| n.pitch).min().unwrap_or(0));
            let n = ((usable / 15.).floor() as i32)
                .clamp(8, 40)
                .max((span as i32 + 3).min((usable / 8.).floor() as i32));
            let low = (s.ui.center_pitch - n / 2).clamp(0, 128 - n);
            (low..low + n).rev().map(|p| p as u8).collect()
        };
        let span = s.ui.note_beats.min(clip.length).max(MIN_BEAT);
        Self {
            w,
            h,
            ruler,
            velocities,
            keys: if kit { 68. } else { 52. },
            pitches,
            clip: clip.id,
            length: clip.length,
            start: s.ui.note_start.min((clip.length - span).max(0.)).max(0.),
            span,
            grid: s.ui.grid.min(clip.length),
            kit,
        }
    }

    fn width(&self) -> f32 {
        self.w - self.keys
    }
    fn height(&self) -> f32 {
        self.h - self.ruler - self.velocities
    }
    fn row(&self) -> f32 {
        self.height() / self.pitches.len() as f32
    }
    fn x(&self, beat: f64) -> f32 {
        ((beat - self.start) / self.span) as f32 * self.width()
    }
    fn time(&self, x: f32) -> f64 {
        self.start + f64::from(x / self.width()) * self.span
    }
    fn pitch(&self, y: f32) -> u8 {
        self.pitches[((y / self.row()).floor().max(0.) as usize).min(self.pitches.len() - 1)]
    }
    fn y(&self, pitch: u8) -> Option<f32> {
        self.pitches
            .iter()
            .position(|p| *p == pitch)
            .map(|i| i as f32 * self.row())
    }
    fn hit(&self, c: &Clip, x: f32, y: f32) -> Option<Note> {
        let pitch = self.pitch(y);
        c.notes
            .iter()
            .rev()
            .find(|n| {
                n.pitch == pitch
                    && self.x(n.start) - 1. <= x
                    && self.x(n.start + n.length).max(self.x(n.start) + 3.) + 1. >= x
            })
            .copied()
    }

    fn update_drag(&self, s: &mut Studio, d: &Drag) {
        let pitch = self.pitch(d.y);
        let time = self.time(d.x);
        let at = (time / self.grid).floor() * self.grid;
        let at = at.clamp(0., (self.length - self.grid).max(0.));
        let id = self.clip;
        match d.phase {
            Phase::Down => {
                s.ui.clip_focus = false;
                let Some((_, clip)) = s.session.project().clip(id) else {
                    return;
                };
                if let Some(note) = self.hit(clip, d.x, d.y) {
                    if d.clicks >= 2 {
                        s.edit(
                            "Remove note",
                            vec![Edit::RemoveNotes {
                                clip: id,
                                notes: vec![note.id],
                            }],
                        );
                        return;
                    }
                    if d.press_mods.shift || d.press_mods.cmd {
                        if s.selection.notes.contains(&note.id) {
                            s.selection.notes.retain(|n| *n != note.id);
                            return;
                        }
                        s.selection.notes.push(note.id);
                    } else if !s.selection.notes.contains(&note.id) {
                        s.selection.notes = vec![note.id];
                    }
                    let width = self.x(note.start + note.length) - self.x(note.start);
                    let resize =
                        self.x(note.start + note.length) - d.x < (width * 0.33).clamp(2., 8.);
                    s.ui.piano_drag = Some(Gesture::Change {
                        selected: Arc::new(s.selection.notes.iter().copied().collect()),
                        at: note.pitch,
                        sounding: note.pitch,
                        resize,
                        copy: d.press_mods.alt && !resize,
                    });
                    s.audition(pitch);
                    s.ui.value_tip = Some(format!(
                        "{}   ·   {:.2} beats   ·   velocity {:.0}%",
                        pitch_name(pitch),
                        note.length,
                        note.velocity * 100.
                    ));
                } else if d.press_mods.shift || d.press_mods.cmd {
                    s.ui.piano_drag = Some(Gesture::Select);
                    s.selection.notes.clear();
                } else {
                    let next = s.session.next_id();
                    s.ui.piano_drag = Some(Gesture::Draw {
                        id: next,
                        start: at,
                        pitch,
                    });
                    let notes = vec![NoteInput {
                        id: next,
                        start: at,
                        length: self.grid,
                        pitch,
                        velocity: 0.82,
                    }];
                    s.trial(&[Edit::AddNotes { clip: id, notes }]);
                    if s.preview.is_some() {
                        s.selection.notes = vec![next];
                    }
                    s.audition(pitch);
                }
            }
            Phase::Move => {
                let Some(mode) = s.ui.piano_drag.clone() else {
                    return;
                };
                match mode {
                    Gesture::Draw {
                        id: note,
                        start,
                        pitch: first,
                    } => {
                        let end = ((time / self.grid).floor() + 1.) * self.grid;
                        let length = (end - start).max(self.grid).min(self.length - start);
                        let p = if d.dy.abs() > self.row() * 0.65 {
                            pitch
                        } else {
                            first
                        };
                        let note = NoteInput {
                            id: note,
                            start,
                            length,
                            pitch: p,
                            velocity: 0.82,
                        };
                        self.preview_pitch(s, p);
                        s.trial(&[Edit::AddNotes {
                            clip: id,
                            notes: vec![note],
                        }]);
                        s.ui.value_tip = Some(format!("{}   ·   {length:.2} beats", pitch_name(p)));
                    }
                    Gesture::Change {
                        selected,
                        at,
                        sounding,
                        resize,
                        copy,
                    } => {
                        if d.dx.abs().max(d.dy.abs()) < 2. {
                            s.cancel_preview();
                            return;
                        }
                        let delta = self.time(d.x) - self.time(d.start_x);
                        let delta = (delta / self.grid).round() * self.grid;
                        let Some((_, clip)) = s.session.project().clip(id) else {
                            return;
                        };
                        let (edit, offset, shift) = shifted(
                            clip,
                            &selected,
                            delta,
                            pitch as i16 - at as i16,
                            resize,
                            copy,
                        );
                        let pitch = (at as i16 + shift) as u8;
                        if !resize && sounding != pitch {
                            s.audition(pitch);
                            if let Some(Gesture::Change { sounding, .. }) = &mut s.ui.piano_drag {
                                *sounding = pitch;
                            }
                        }
                        s.trial(&[edit]);
                        s.ui.value_tip = Some(if resize {
                            format!("Length   {delta:+.2} beats")
                        } else {
                            format!("{}   ·   {offset:+.2} beats", pitch_name(pitch))
                        });
                    }
                    Gesture::Select => {
                        let (x0, x1) = (d.x.min(d.start_x), d.x.max(d.start_x));
                        let (y0, y1) = (d.y.min(d.start_y), d.y.max(d.start_y));
                        s.ui.marquee = Some([x0, y0, x1 - x0, y1 - y0]);
                        if let Some(c) = s.clip() {
                            s.selection.notes = c
                                .notes
                                .iter()
                                .filter(|n| {
                                    self.x(n.start) < x1
                                        && self.x(n.start + n.length) > x0
                                        && self
                                            .y(n.pitch)
                                            .is_some_and(|y| y < y1 && y + self.row() > y0)
                                })
                                .map(|n| n.id)
                                .collect();
                        }
                    }
                    _ => (),
                }
            }
            Phase::Up => {
                s.ui.marquee = None;
                let mode = s.ui.piano_drag.take();
                let label = match &mode {
                    Some(Gesture::Draw { .. }) => "Draw note",
                    Some(Gesture::Change { resize: true, .. }) => "Resize notes",
                    Some(Gesture::Change { copy: true, .. }) => "Copy notes",
                    _ => "Move notes",
                };
                let next = s.session.next_id();
                let changed = s.preview.is_some() && !d.cancelled();
                s.end_trial(label, d);
                if changed
                    && let Some(Gesture::Change {
                        copy: true,
                        selected,
                        ..
                    }) = mode
                {
                    s.selection.notes = (next..next + selected.len() as u64).collect();
                }
                s.normalize_selection();
            }
        }
    }

    fn preview_pitch(&self, s: &mut Studio, pitch: u8) {
        if let Some(id) = s.selection.notes.first()
            && s.clip()
                .and_then(|c| c.notes.iter().find(|n| n.id == *id))
                .is_some_and(|n| n.pitch != pitch)
        {
            s.audition(pitch);
        }
    }

    fn velocity(&self, s: &mut Studio, d: &Drag) {
        if d.phase == Phase::Down {
            let Some(c) = s.clip() else {
                return;
            };
            let Some(n) = c.notes.iter().min_by(|a, b| {
                (self.x(a.start) - d.x)
                    .abs()
                    .total_cmp(&(self.x(b.start) - d.x).abs())
            }) else {
                return;
            };
            let note = n.id;
            if !s.selection.notes.contains(&note) {
                s.selection.notes = vec![note];
            }
            s.ui.piano_drag = Some(Gesture::Velocity {
                ids: s.selection.notes.clone(),
            });
            s.ui.clip_focus = false;
        }
        if d.phase == Phase::Up {
            s.ui.piano_drag = None;
            s.end_trial("Change velocity", d);
        } else if let Some(Gesture::Velocity { ids }) = &s.ui.piano_drag {
            let velocity = (1. - d.y / d.h).clamp(0.01, 1.);
            s.trial(&[Edit::Velocity {
                clip: self.clip,
                notes: Some(ids.clone()),
                velocity,
            }]);
            s.ui.value_tip = Some(format!("Velocity   {:.0}%", velocity * 100.));
        }
    }

    fn keys(&self, s: &mut Studio, d: &Drag) {
        let pitch = self.pitch(d.y);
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

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let Some(clip) = s.clip() else {
        return empty(s, w, h);
    };
    let spec = Roll::new(s, clip, w, h);
    let color = accent_for(s);
    let width = spec.width();
    let height = spec.height();
    let mut roll = panel(w, h, c(0x1e1e23)).key("roll").clip_rounded(0.);
    s.ui.live.roll_width.set(width);
    let dr = spec.clone();
    let erase = spec.clone();
    let scroll = spec.clone();
    let mut area = el()
        .key("note-grid")
        .size(width, height)
        .clip_rounded(0.)
        .role("group")
        .label("Piano roll · Draw, drag and resize notes")
        .cursor(Cursor::Crosshair)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            dr.update_drag(s, d);
        })
        .on_secondary_press_local(move |s: &mut Studio, e, _| {
            if let Some(c) = s.clip()
                && let Some(n) = erase.hit(c, e.x, e.y)
            {
                s.edit(
                    "Erase note",
                    vec![Edit::RemoveNotes {
                        clip: c.id,
                        notes: vec![n.id],
                    }],
                );
            }
        })
        .on_wheel(move |s: &mut Studio, e, tx| {
            tx.instant();
            if e.mods.cmd || e.mods.ctrl {
                let span = (scroll.span * if e.dy > 0. { 0.8 } else { 1.25 })
                    .clamp(scroll.length.min(1.), scroll.length);
                s.ui.note_start = (scroll.start
                    + (scroll.span - span) * (e.x / scroll.width()) as f64)
                    .clamp(0., (scroll.length - span).max(0.));
                s.ui.note_beats = span;
            } else if e.mods.shift || e.dx.abs() > e.dy.abs() {
                let delta = if e.mods.shift { e.dy } else { e.dx };
                s.ui.note_start = (scroll.start - scroll.span * (delta / scroll.width()) as f64)
                    .clamp(0., (scroll.length - scroll.span).max(0.));
            } else if !scroll.kit {
                s.ui.center_pitch = (s.ui.center_pitch + e.dy.signum() as i32 * 2).clamp(0, 127);
            }
            true
        });
    let mut background = Shape::new();
    let rh = spec.row();
    for (i, &pitch) in spec.pitches.iter().enumerate() {
        let y = i as f32 * rh;
        let dark = if spec.kit { i % 2 == 1 } else { black(pitch) };
        let fill = if s
            .held
            .contains_key(&(s.selection.track.unwrap_or(0), pitch))
        {
            base().mix(color, 0.15)
        } else if dark {
            c(0x1b1b21)
        } else {
            c(0x232329)
        };
        background = background.rect([0., y, width, rh], fill).rect(
            [0., y + rh - 0.75, width, 0.75],
            if pitch % 12 == 0 && !spec.kit {
                c(0x47454c)
            } else {
                c(0x2d2d34)
            },
        );
    }
    let mut ticks = panel(width, spec.ruler, c(0x202026))
        .key("note-ruler")
        .clip_rounded(0.)
        .cursor(Cursor::Pointer)
        .on_drag({
            let r = spec.clone();
            move |s: &mut Studio, d, tx| {
                tx.instant();
                if d.phase == Phase::Up {
                    return;
                }
                if let Some(c) = s.clip() {
                    let beat =
                        c.start + ((r.time(d.x) / r.grid).round() * r.grid).clamp(0., c.length);
                    s.act(Command::Seek { beat });
                }
            }
        });
    let step = spec.grid.max(spec.span / 1024.);
    let from = (spec.start / step).floor() as usize;
    let to = ((spec.start + spec.span) / step).ceil() as usize;
    for i in from..=to {
        let b = i as f64 * step;
        let x = spec.x(b).round();
        if spec.x(spec.start + step) > 5. {
            background = background.rect([x, 0., 1., height], c(0x2d2d34));
        }
    }
    let mut last_label = -100.;
    for tick in super::music_grid::ticks(
        s.timeline(),
        clip.start + spec.start,
        spec.span,
        8. * spec.span / width as f64,
    ) {
        let x = spec.x(tick.beat - clip.start).round();
        let bar = tick.pulse == 0;
        background = background.rect(
            [x, 0., 1., height],
            if bar { c(0x55535a) } else { c(0x414148) },
        );
        let pulse = s.timeline().measure(tick.beat).pulse();
        if x >= 0.
            && x < width - 14.
            && x - last_label > 32.
            && (bar || spec.x(spec.start + pulse) > 43.)
        {
            last_label = x;
            let number = if bar {
                format!("{}", tick.bar + 1)
            } else {
                format!("{}.{}", tick.bar + 1, tick.pulse + 1)
            };
            ticks = ticks.child(
                txt(
                    number,
                    10.5,
                    if bar { 680. } else { 480. },
                    if bar { main() } else { dim() },
                )
                .absolute(x + 4., (spec.ruler - 14.) / 2.),
            );
        }
    }
    area = area.child(
        canvas(background)
            .size(width, height)
            .absolute(0., 0.)
            .inert(),
    );
    if let Some(v) = s.session.variation()
        && v.side == Side::B
        && let Some((_, baseline)) = s.session.original().clip(clip.id)
    {
        let mut ghost = Shape::new();
        let active: HashMap<_, _> = clip.notes.iter().map(|n| (n.id, n)).collect();
        for n in baseline
            .notes
            .iter()
            .filter(|n| active.get(&n.id).copied() != Some(*n))
        {
            if let Some(y) = spec.y(n.pitch) {
                let x = spec.x(n.start);
                ghost = ghost.rounded_rect(
                    [x, y + 1., spec.x(n.start + n.length) - x, rh - 2.],
                    2.,
                    lilac().alpha(0.24),
                );
            }
        }
        area = area.child(canvas(ghost).size(width, height).absolute(0., 0.).inert());
    }
    let mut velocities = Shape::new();
    let stems = spec.velocities;
    let selection: HashSet<_> = s.selection.notes.iter().copied().collect();
    let tentative = s
        .cue
        .as_ref()
        .filter(|c| !c.tentative.is_empty())
        .map(|c| &c.tentative);
    let mut notes = Shape::new();
    let mut names = Vec::new();
    for n in &clip.notes {
        if n.start + n.length < spec.start || n.start >= spec.start + spec.span {
            continue;
        }
        let chosen = selection.contains(&n.id);
        let check = tentative.is_some_and(|ids| ids.contains(&n.id));
        let x = spec.x(n.start).round();
        let note_w = (spec.x(n.start + n.length) - x - 1.5).max(2.5);
        let fill = if chosen {
            main()
        } else if check {
            accent()
        } else {
            base().mix(color, 0.36 + 0.64 * n.velocity)
        };
        if let Some(y) = spec.y(n.pitch) {
            let nh = (rh - 2.5).max(2.);
            notes = notes.rounded_rect([x + 1., y + 1.2, note_w, nh], 2.3, fill);
            if note_w >= 13.0 && (chosen || note_w > 32.) {
                notes = notes.rect(
                    [x + note_w - 2., y + rh * 0.29, 1.2, rh * 0.42],
                    ink().alpha(0.38),
                );
            }
            if check && note_w >= 10. && nh >= 8. {
                names.push(
                    txt("?", 10., 740., ink())
                        .absolute(x + 3., y + rh * 0.5 - 6.)
                        .inert(),
                );
            } else if check && note_w >= 7. {
                notes = notes.rounded_rect([x + 3., y + rh * 0.5 - 1.5, 3., 3.], 1.5, ink());
            } else if chosen && note_w >= 37. && nh >= 13. && names.len() < 256 {
                names.push(
                    txt(pitch_name(n.pitch), 10.5, 640., ink())
                        .absolute(x + 4., y + rh * 0.5 - 6.)
                        .inert(),
                );
            }
        }
        if stems > 0. {
            let vh = (stems - 8.) * n.velocity;
            velocities = velocities
                .rect([x + 2., stems - vh, 2., vh], fill.alpha(0.9))
                .rounded_rect([x, stems - vh - 2., 6., 4.], 2., fill);
        }
    }
    if let Some(take) = &s.recording
        && take.clip == clip.id
    {
        for n in &take.notes {
            if let Some(y) = spec.y(n.pitch) {
                notes = notes.rounded_rect(
                    [
                        spec.x(n.start),
                        y + 1.,
                        (spec.x(n.start + n.length) - spec.x(n.start)).max(2.),
                        rh - 2.,
                    ],
                    2.,
                    red(),
                );
            }
        }
    }
    area = area.child(canvas(notes).size(width, height).absolute(0., 0.).inert());
    for name in names {
        area = area.child(name);
    }
    if let Some([x, y, w, h]) = s.ui.marquee {
        area = area.child(
            panel(w, h, color.alpha(0.12))
                .border(1., color)
                .absolute(x, y)
                .inert(),
        );
    }
    if clip.notes.is_empty() && s.recording.is_none() {
        area = area.child(
            txt("Click anywhere to draw a note", 13.5, 560., sub())
                .absolute((width - 194.) * 0.5, (height - 17.) * 0.5)
                .inert(),
        );
    }
    let key_area = keyboard(s, &spec, color);
    roll = roll
        .child(area.absolute(spec.keys, spec.ruler))
        .child(ticks.absolute(spec.keys, 0.))
        .child(key_area.absolute(0., spec.ruler))
        .child(
            action("pitch-fit", "Center notes", spec.keys, spec.ruler)
                .child(glyph(&SCAN, 13., sub()))
                .on_press(|s: &mut Studio| s.ui.focus_clip(s.session.project(), &s.selection))
                .absolute(0., 0.),
        );
    if stems > 0. {
        let r = spec.clone();
        roll = roll
            .child(
                panel(width, stems, c(0x1b1b20))
                    .key("velocity")
                    .cursor(Cursor::ResizeNs)
                    .on_drag(move |s: &mut Studio, d, tx| {
                        tx.instant();
                        r.velocity(s, d);
                    })
                    .child(
                        canvas(velocities)
                            .size(width, stems)
                            .absolute(0., 0.)
                            .inert(),
                    )
                    .absolute(spec.keys, h - stems),
            )
            .child(rule(0., h - stems, w, 1.))
            .child(
                panel(spec.keys, stems, surface())
                    .center()
                    .child(label("Vel", 11., sub()))
                    .absolute(0., h - stems),
            );
    }
    roll.child(
        el().size(width, h)
            .absolute(spec.keys, 0.)
            .clip_rounded(0.)
            .inert()
            .child(live::cursor(h, &s.ui.live.piano, false)),
    )
}

fn black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

fn keyboard(s: &Studio, r: &Roll, color: Color) -> El {
    let h = r.height();
    let rh = r.row();
    let w = r.keys;
    let events = r.clone();
    let mut keys = panel(w, h, if r.kit { surface() } else { c(0xccc9c4) })
        .key("keys")
        .clip_rounded(0.)
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            events.keys(s, d)
        });
    for (i, &p) in r.pitches.iter().enumerate() {
        let y = i as f32 * rh;
        let held = s.held.contains_key(&(s.selection.track.unwrap_or(0), p));
        if r.kit {
            let fill = if held { color } else { raised() };
            keys = keys.child(
                panel(w, rh - 1., fill)
                    .center()
                    .child(txt(
                        kit_name(p),
                        11.,
                        600.,
                        if held { ink() } else { main() },
                    ))
                    .absolute(0., y),
            );
        } else if black(p) {
            keys = keys
                .child(
                    panel(w * 0.63, rh - 0.8, if held { color } else { c(0x2c2b30) })
                        .radius(1.)
                        .absolute(0., y + 0.4),
                )
                .child(panel(w * 0.37, 0.8, c(0x767478)).absolute(w * 0.63, y + rh * 0.5));
        } else {
            if held {
                keys = keys.child(panel(w, rh, color).absolute(0., y));
            }
            if matches!(p % 12, 0 | 5) {
                keys = keys.child(panel(w, 0.8, c(0x777679)).absolute(0., y + rh - 0.5));
            }
            if p % 12 == 0 || (rh >= 15. && p % 12 == 5) {
                keys = keys.child(
                    txt(pitch_name(p), 10., 660., c(0x333238))
                        .absolute(w - 20., y + (rh - 12.) * 0.5),
                );
            }
        }
    }
    keys
}

fn empty(s: &Studio, w: f32, h: f32) -> El {
    let track = s.selection.track;
    panel(w, h, surface()).center().child(
        titled(
            "empty-clip",
            if track.is_some() {
                "Create a four-bar clip"
            } else {
                "Add a track"
            },
            &PLUS,
            195.,
            ink(),
            move |s| {
                if let Some(id) = track {
                    s.edit(
                        "New phrase",
                        vec![Edit::AddClip {
                            track: id,
                            id: None,
                            name: None,
                            start: 0.,
                            length: 16.,
                            notes: vec![],
                        }],
                    );
                } else {
                    s.open(Modal::AddTrack);
                }
            },
        )
        .fill(accent()),
    )
}
