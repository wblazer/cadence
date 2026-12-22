use super::*;
use rune::{Color, Icon, Key};
use std::collections::{HashMap, HashSet};

pub(super) fn name(p: u8) -> String {
    match p {
        35 => "Deep kick".into(),
        40 => "High snare".into(),
        42 => "Hi-hat".into(),
        44 => "Pedal hat".into(),
        46 => "Open hat".into(),
        56 => "Cowbell".into(),
        75 => "Block".into(),
        43 | 45 | 47 | 48 | 50 => format!("Tom {p}"),
        52 | 55 | 57 => format!("Crash {p}"),
        53 | 59 => format!("Ride {p}"),
        54 | 69 | 82 => format!("Shaker {p}"),
        _ if kit_name(p) != "Drum" => kit_name(p).into(),
        _ => format!("Block {p}"),
    }
}

pub(super) fn color(p: u8) -> Color {
    match p {
        35 | 36 => accent(),
        38 | 40 => c(0xff8286),
        37 => c(0xf6c268),
        39 => c(0xfc9dbe),
        42 | 44 => c(0x61cfe5),
        46 | 54 | 69 | 70 | 82 => mint(),
        41 | 43 | 45 | 47 | 48 | 50 => lilac(),
        49 | 52 | 55 | 57 | 51 | 53 | 59 => c(0x94afff),
        _ => c(0xe6c088),
    }
}

fn symbol(p: u8) -> &'static Icon {
    macro_rules! path {
        ($id:literal, $path:literal) => {
            &Icon {
                name: concat!("beat-", $id),
                view: 24.,
                body: concat!(r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#, $path, r#""/>"#),
            }
        }
    }
    match p {
        35 | 36 => path!(
            "kick",
            "M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0ZM8 12a4 4 0 0 1 4-4M3 21l2-3m16 3-2-3"
        ),
        38 | 40 => path!(
            "snare",
            "M3 9h18v9H3ZM4 12h16M7 12v6m10-6v6M5 3l10 5m4-6-8 6"
        ),
        37 => path!(
            "rim",
            "M4 15q8-5 16 0M4 18q8-5 16 0M9 13 20 2M4 8l2 1m0-5 2 2"
        ),
        39 => path!("clap", "M3 12l3 4m1-9 3 8m2-12v11m5-8-2 9m6-3-3 5M8 20h8"),
        42 | 44 => path!("hat", "M3 10h18L12 6ZM4 14h16m-8 0v6m0-17v3"),
        46 => path!("open", "M3 10l18-4-10-2ZM3 15h18m-9 0v6"),
        54 | 69 | 70 | 82 => path!(
            "shaker",
            "M6 13 15 4q2-2 4 0l1 1q2 2 0 4l-9 9q-2 2-4 0l-1-1q-2-2 0-4ZM9 10l5 5M4 7l3-3m10 16 3-3"
        ),
        49 | 52 | 55 | 57 | 51 | 53 | 59 => {
            path!("ride", "M2 7l20 6-8-5-2-1ZM12 10v10m-5 1 5-3 5 3")
        }
        56 => path!("bell", "M7 18 10 5h4l4 13M5 18h15m-10 3h5"),
        _ => &icons::KIT,
    }
}

pub(super) fn rows(s: &Studio, g: Grid, nav: &Navigation) -> El {
    let mut bank = el().size(g.keys, g.height());
    for i in 0..g.rows {
        let lane = nav.top + i;
        let p = nav.pads[lane];
        let tint = color(p);
        let hot = s.held.contains_key(&(s.selection.track.unwrap_or(0), p));
        let selected = lane == nav.lane;
        let bg = if hot {
            tint
        } else if selected {
            surface().mix(tint, 0.12)
        } else {
            c(0x26262c)
        };
        let fg = if hot {
            ink()
        } else if selected {
            tint
        } else {
            main()
        };
        let caption = name(p);
        let h = g.row - 3.;
        let size = (h - 2.).clamp(11., 17.);
        let w = g.keys - 11.;
        let key = (i16::from(p) - (s.ui.octave as i16 + 1) * 12) as usize;
        let key = "AWSEDFTGYHUJKOLP"
            .chars()
            .nth(key)
            .filter(|_| g.keys >= 115.);
        let mut pad = action(
            format!("beat-pad-{p}"),
            &format!("Play {caption} · Choose row to fill"),
            w,
            h,
        )
        .fill(bg)
        .radius(4.)
        .child(glyph(symbol(p), size, if hot { ink() } else { tint }).absolute(6., (h - size) / 2.))
        .child(
            txt(caption, if g.keys < 115. { 10.5 } else { 11.5 }, 590., fg)
                .max_w(w - if key.is_some() { 47. } else { 30. })
                .absolute(27., (h - 14.) / 2.),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                s.ui.beat_editor.nav.get_mut().lane = lane;
                s.ui.clip_focus = false;
                if s.recording.is_some() {
                    s.key_down(p, 0.84);
                    d.data = 1.;
                } else {
                    s.audition(p);
                }
            } else if d.phase == Phase::Up && d.data == 1. {
                s.key_up(p);
            }
        })
        .on_key(move |s: &mut Studio, k, _| {
            if k.key != Key::Enter {
                return false;
            }
            s.ui.beat_editor.nav.get_mut().lane = lane;
            if s.recording.is_some() {
                s.key_down(p, 0.84);
                s.key_up(p);
            } else {
                s.audition(p);
            }
            true
        });
        if let Some(ch) = key {
            pad = pad.child(
                txt(ch.to_string(), 10., 620., if hot { ink() } else { dim() })
                    .absolute(w - 15., (h - 12.) / 2.),
            );
        }
        bank = bank.child(pad.absolute(6., i as f32 * g.row + 1.5));
    }
    bank
}

pub(super) fn scrollbar(g: Grid, nav: &Navigation) -> El {
    let h = g.height();
    let mut side = el().size(24., h);
    if g.rows == nav.pads.len() {
        return side;
    }
    let page = g.rows.saturating_sub(1) as isize;
    let limit = nav.pads.len() - g.rows;
    for (id, label, icon, y, by, enabled) in [
        (
            "beat-up",
            "Previous drum rows",
            &icons::UP,
            0.,
            -page,
            nav.top > 0,
        ),
        (
            "beat-down",
            "More drum rows",
            &icons::CHEVRON,
            h - 22.,
            page,
            nav.top < limit,
        ),
    ] {
        side = side.child(
            action(id, label, 22., 22.)
                .child(glyph(icon, 15., if enabled { sub() } else { line() }))
                .on_press(move |s: &mut Studio| s.ui.beat_editor.nav.get_mut().scroll(by, g.rows))
                .absolute(0., y),
        );
    }
    let track = (h - 46.).max(1.);
    let thumb = (track * g.rows as f32 / nav.pads.len() as f32)
        .max(5.)
        .min(track);
    let y = (track - thumb) * nav.top as f32 / limit as f32;
    side.child(
        el().key("beat-scroll")
            .size(22., track)
            .cursor(Cursor::ResizeNs)
            .child(panel(4., track, raised()).radius(2.).absolute(9., 0.))
            .child(panel(4., thumb, c(0x73727c)).radius(2.).absolute(9., y))
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                let nav = s.ui.beat_editor.nav.get_mut();
                if d.phase == Phase::Down {
                    d.data = if (y..y + thumb).contains(&d.y) {
                        d.y - y
                    } else {
                        thumb / 2.
                    };
                }
                nav.top = (((d.y - d.data) / (track - thumb).max(1.) * limit as f32).round()
                    as usize)
                    .min(limit);
                nav.scroll(0, g.rows);
            })
            .absolute(0., 23.),
    )
}

#[derive(Default)]
struct Slot {
    notes: Vec<Note>,
    ghost: bool,
    recording: bool,
    proposed: bool,
}

fn slots(s: &Studio, clip: &Clip, g: Grid, nav: &Navigation) -> Vec<Slot> {
    let mut slots: Vec<_> = (0..g.rows * g.columns).map(|_| Slot::default()).collect();
    let mut row = [None; 128];
    for (i, &pitch) in nav.pads[nav.top..nav.top + g.rows].iter().enumerate() {
        row[pitch as usize] = Some(i);
    }
    let index = |p: u8, t| Some(row[p as usize]? * g.columns + g.column(t)?);
    let comparing = s.session.variation().is_some_and(|v| v.side == Side::B);
    let mut baseline = HashMap::new();
    if comparing && let Some((_, before)) = s.session.original().clip(clip.id) {
        baseline.extend(before.notes.iter().map(|n| (n.id, n)));
    }
    for n in &clip.notes {
        let original = baseline.remove(&n.id);
        if let Some(i) = index(n.pitch, n.start) {
            slots[i].notes.push(*n);
            slots[i].proposed |= comparing && original != Some(n);
        }
        if let Some(old) = original
            && let Some(i) = index(old.pitch, old.start)
            && Some(i) != index(n.pitch, n.start)
        {
            slots[i].ghost = true;
        }
    }
    for old in baseline.into_values() {
        if let Some(i) = index(old.pitch, old.start) {
            slots[i].ghost = true;
        }
    }
    if let Some(take) = &s.recording
        && take.clip == clip.id
    {
        for n in &take.notes {
            if let Some(i) = index(n.pitch, n.start) {
                slots[i].recording = true;
                slots[i].notes.push(Note {
                    id: 0,
                    pitch: n.pitch,
                    length: n.length,
                    start: n.start,
                    velocity: n.velocity,
                });
            }
        }
    }
    slots
}

fn tile(mut shape: Shape, bounds: [f32; 4], tint: Color, note: &Note, chosen: bool) -> Shape {
    let [mut x, mut y, mut w, mut h] = bounds;
    let radius = (w / 3.).min(4.);
    if chosen {
        shape = shape.rounded_rect([x, y, w, h], radius, main());
        if w > 4. {
            x += 1.5;
            y += 1.5;
            w -= 3.;
            h -= 3.;
        }
    }
    let v = note.velocity;
    let fill = base().mix(tint, 0.34 + 0.66 * v);
    shape = shape.rounded_rect([x, y, w, h], radius.min(w / 2.), fill);
    if w >= 13. && h >= 9. {
        let inset = (w * 0.11).clamp(2., 6.);
        let track = w - 2. * inset;
        let y0 = y + h - 5.5;
        shape = shape
            .rounded_rect([x + inset, y0, track, 2.4], 1.2, ink().alpha(0.21))
            .rounded_rect([x + inset, y0, track * v, 2.4], 1.2, ink().alpha(0.76))
            .rect([x + 3., y, w - 6., 1.], main().alpha(0.29));
    }
    shape
}

pub(super) fn matrix(s: &Studio, clip: &Clip, g: Grid, nav: &Navigation) -> El {
    let selection: HashSet<_> = s.selection.notes.iter().copied().collect();
    let mut shape = Shape::new();
    let mut grid = touch::surface(g, s.ui.beat_editor.strength && g.head > 0.);
    let mut overlays = Vec::new();
    let cell = g.cell();
    let enabled: Vec<_> = (0..g.columns)
        .map(|i| g.new_hit(36, i, 1.).is_some())
        .collect();
    for (i, slot) in slots(s, clip, g, nav).iter().enumerate() {
        let col = i % g.columns;
        let lane = i / g.columns + nav.top;
        let group = g.columns / 4;
        let (x, w) = g.bounds(col);
        let y = ((i / g.columns) as f32 * g.row + 1.5).round();
        let h = g.row.round() - 3.;
        let tint = color(nav.pads[lane]);
        let active = col <= g.last() && g.heard(col) < g.start + g.length;
        let mut blank = if !active {
            surface()
        } else if !enabled[col] {
            c(0x25252b)
        } else if (col / group).is_multiple_of(2) {
            c(0x35353d)
        } else {
            c(0x2d2d35)
        };
        if lane == nav.lane && enabled[col] {
            blank = blank.mix(tint, 0.035);
        }
        let bounds = [x, y, w, h];
        if slot.notes.is_empty() {
            shape = shape.rounded_rect(bounds, (w / 3.).min(4.), blank);
            if col.is_multiple_of(group) && enabled[col] && w > 13. {
                shape = shape.rounded_rect(
                    [x + w / 2. - 1.5, y + h / 2. - 1.5, 3., 3.],
                    1.5,
                    main().alpha(0.18),
                );
            }
        } else {
            let count = slot.notes.len();
            let part = w / count as f32;
            if part < 3. {
                let focused = lane == nav.lane && col == nav.column;
                let hit = &slot.notes[if focused { nav.part.min(count - 1) } else { 0 }];
                let chosen = slot.notes.iter().any(|n| selection.contains(&n.id));
                shape = tile(shape, bounds, tint, hit, chosen);
                if w >= 14. {
                    overlays.push(
                        txt(format!("×{count}"), 10., 650., ink())
                            .absolute(x + 2., y)
                            .max_w(w - 3.)
                            .inert(),
                    );
                }
            } else {
                for (j, n) in slot.notes.iter().enumerate() {
                    let inset = if count > 1 { 0.85 } else { 0. };
                    let rect = [x + j as f32 * part + inset, y, part - inset * 2., h];
                    shape = tile(
                        shape,
                        rect,
                        if n.id == 0 { red() } else { tint },
                        n,
                        selection.contains(&n.id),
                    );
                    let slip = (n.start - g.beat(col)) / g.subdivision();
                    if slip.abs() > 0.025 && rect[2] > 12. && h > 13. {
                        let dx = (slip as f32).clamp(-0.5, 0.5) * (rect[2] - 8.);
                        shape = shape.rounded_rect(
                            [rect[0] + rect[2] / 2. + dx - 1.5, y + 3., 3., 3.],
                            1.5,
                            ink().alpha(0.6),
                        );
                    }
                }
            }
        }
        if slot.ghost {
            overlays.push(
                el().size(w, h)
                    .radius(4.)
                    .border(1.5, lilac().alpha(0.8))
                    .absolute(x, y)
                    .inert(),
            );
        }
        if slot.proposed || slot.recording {
            shape = shape.rounded_rect(
                [x, y, w, 3.],
                1.,
                if slot.recording { red() } else { lilac() },
            );
        }
        if s.ui.beat_editor.keyboard && lane == nav.lane && col == nav.column {
            let n = slot.notes.len().max(1);
            let span = w / n as f32;
            let dx = span * nav.part.min(n - 1) as f32;
            overlays.push(
                el().size(span + 2., h + 2.)
                    .radius(4.)
                    .border(1.5, main())
                    .absolute(x + dx - 1., y - 1.)
                    .inert(),
            );
        }
    }
    let hover = &s.ui.beat_editor.lights.hover;
    grid = grid.child(
        canvas(shape)
            .size(g.width, g.height())
            .absolute(0., 0.)
            .inert(),
    );
    for overlay in overlays {
        grid = grid.child(overlay);
    }
    grid.child(
        panel(cell - 2., g.row - 2., main().alpha(0.13))
            .radius(4.)
            .absolute(1., 1.)
            .live_offset(hover)
            .inert(),
    )
}
