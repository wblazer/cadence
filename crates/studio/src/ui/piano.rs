use super::{Modal, icons::*, live, style::*};
use crate::Studio;
use cadence_core::*;
use rune::{Color, Cursor, Drag, El, Phase, Shape, canvas, el};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

mod guide;
mod performance;
mod ruler;
mod touch;
mod viewport;

#[cfg(test)]
mod tests;

use guide::Guide;
pub(super) use guide::{guide_button, guides};
pub(crate) use touch::Gesture;
#[cfg(test)]
use viewport::follow;
pub(super) use viewport::poll;
use viewport::{Roll, Rows, Window};

pub(super) struct Settings {
    guide: Guide,
    rows: Option<Rows>,
    restore: Option<Window>,
    follow: bool,
    large_velocity: bool,
    pub(super) controller: Option<Controller>,
    edge: Option<(Drag, std::time::Instant)>,
    ramp: Option<[f32; 4]>,
    hover: Option<(u64, bool)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            guide: Guide::default(),
            rows: None,
            restore: None,
            follow: true,
            large_velocity: false,
            controller: None,
            edge: None,
            ramp: None,
            hover: None,
        }
    }
}

impl Settings {
    pub fn reset(&mut self) {
        *self = Self {
            large_velocity: self.large_velocity,
            controller: self.controller,
            ..Default::default()
        };
    }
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
    for n in clip.notes.iter().filter(chosen) {
        if resize {
            delta = delta.clamp(
                MIN_BEAT - n.length,
                (clip.length - n.start - n.length).max(0.),
            );
        } else {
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

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let Some(clip) = s.clip() else {
        return empty(s, w, h);
    };
    let spec = Roll::new(s, clip, w, h);
    let color = accent_for(s);
    let width = spec.width();
    let height = spec.height();
    s.ui.live.roll_width.set(width);
    let dr = spec.clone();
    let erase = spec.clone();
    let hover = spec.clone();
    let mut area = el()
        .key("note-grid")
        .size(width, height)
        .clip_rounded(0.)
        .role("group")
        .label("Piano roll · Draw, drag and resize notes")
        .help("Shift selects · Ctrl bypasses snap · Middle-drag to pan")
        .cursor(match s.ui.roll.hover {
            Some((_, true)) => Cursor::ResizeEw,
            Some(_) => Cursor::Grab,
            None => Cursor::Crosshair,
        })
        .on_hover_change(|s: &mut Studio, inside, _| {
            if !inside {
                s.ui.roll.hover = None
            }
        })
        .on_pointer_move_local(move |s: &mut Studio, e, tx| {
            if s.ui.piano_drag.is_some() {
                tx.live_only();
                return;
            }
            let hit = s
                .clip()
                .and_then(|c| hover.hit(c, e.x, e.y))
                .map(|n| (n.id, hover.resize_hit(&n, e.x)));
            if hit == s.ui.roll.hover {
                tx.live_only();
            } else {
                s.ui.roll.hover = hit;
            }
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            dr.drag(s, d, false);
            if s.ui.roll.edge.is_some() {
                tx.wake_after(touch::INTERVAL);
            }
        })
        .on_secondary_press_local(move |s: &mut Studio, e, _| erase.erase(s, e.x, e.y));
    let mut background = Shape::new();
    let rh = spec.row();
    let guide = s.ui.roll.guide;
    for (i, pitch, y) in spec.visible() {
        let dark = if spec.kit { i % 2 == 1 } else { black(pitch) };
        let degree = guide.degree(pitch);
        let fill = if s
            .held
            .contains_key(&(s.selection.track.unwrap_or(0), pitch))
        {
            base().mix(color, 0.22)
        } else if !spec.kit && guide.active() {
            match degree {
                Some(0) => base().mix(mint(), 0.15),
                Some(_) => c(0x25272c),
                None => c(0x18181e),
            }
        } else if dark {
            c(0x1b1b21)
        } else {
            c(0x232329)
        };
        background = background.rect([0., y, width, rh], fill);
        if rh >= 4. || pitch % 12 == 0 {
            background = background.rect(
                [0., y + rh - 0.75, width, 0.75],
                if degree == Some(0) {
                    mint().alpha(0.36)
                } else if pitch % 12 == 0 && !spec.kit {
                    c(0x47454c)
                } else {
                    c(0x2d2d34)
                },
            );
        }
    }
    let (ticks, background) = ruler::draw(s, &spec, clip, background);
    area = area.child(
        canvas(background)
            .size(width, height)
            .absolute(0., 0.)
            .inert(),
    );
    if let Some(t) = guide.reference.and_then(|id| s.project().track(id)) {
        let mut ghost = Shape::new();
        let tint = lane(t.color);
        for n in guide.ghosts(s, clip) {
            if n.start + n.length <= spec.start || n.start >= spec.start + spec.span {
                continue;
            }
            if let Some(y) = spec.y(n.pitch) {
                let x = spec.x(n.start).max(0.);
                let w = (spec.x(n.start + n.length).min(width) - x).max(1.);
                let h = (rh - 4.).max(1.);
                let y = y + (rh - h) * 0.5;
                ghost = ghost
                    .rect([x, y, w, h], tint.alpha(0.17))
                    .rect([x, y, w, 1.], tint.alpha(0.53))
                    .rect([x, y + h - 1., w, 1.], tint.alpha(0.53));
            }
        }
        area = area.child(canvas(ghost).size(width, height).absolute(0., 0.).inert());
    }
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
                    [
                        x,
                        y + 1.,
                        (spec.x(n.start + n.length) - x).max(1.),
                        (rh - 2.).max(1.),
                    ],
                    2.,
                    lilac().alpha(0.24),
                );
            }
        }
        area = area.child(canvas(ghost).size(width, height).absolute(0., 0.).inert());
    }
    let mut velocities = Shape::new();
    let mut selected_stems = Shape::new();
    let stems = spec.velocities;
    let selection: HashSet<_> = s.selection.notes.iter().copied().collect();
    let tentative = s
        .cue
        .as_ref()
        .filter(|c| !c.tentative.is_empty())
        .map(|c| &c.tentative);
    let mut notes = Shape::new();
    let mut names = Vec::new();
    let mut label_end = [0.; 128];
    let mut in_view = false;
    for n in &clip.notes {
        if n.start + n.length <= spec.start || n.start >= spec.start + spec.span {
            continue;
        }
        let chosen = selection.contains(&n.id);
        let check = tentative.is_some_and(|ids| ids.contains(&n.id));
        let origin = spec.x(n.start).round();
        let x = origin.max(0.);
        let note_w = (spec.x(n.start + n.length).min(width) - x - 1.5).max(2.5);
        let fill = if chosen {
            main()
        } else if check {
            accent()
        } else {
            base().mix(color, 0.36 + 0.64 * n.velocity)
        };
        if let Some(y) = spec.y(n.pitch) {
            in_view = true;
            let nh = (rh - 2.5).max(1.);
            let hover = s.ui.roll.hover.is_some_and(|(id, _)| id == n.id);
            notes = notes.rounded_rect(
                [x + 0.7, y + (rh - nh) * 0.5, note_w, nh],
                2.3f32.min(nh * 0.3),
                if hover { fill.mix(main(), 0.21) } else { fill },
            );
            if spec.x(n.start + n.length) <= width
                && note_w >= 8.
                && (chosen || hover || note_w > 32.)
            {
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
            } else if (chosen || hover || note_w >= 55.)
                && note_w >= 34.
                && nh >= 12.
                && x >= label_end[n.pitch as usize]
            {
                label_end[n.pitch as usize] = x + 34.;
                names.push(
                    txt(pitch_name(n.pitch), 10.5, 640., ink())
                        .absolute(x + 4., y + rh * 0.5 - 6.)
                        .inert(),
                );
            }
        }
        if origin >= 0. && s.ui.roll.controller.is_none() {
            let top = spec.velocity_y(n.velocity);
            let stem = |st: Shape| {
                st.rect([origin + 1., top, 2., stems - top], fill.alpha(0.85))
                    .rounded_rect([origin - 1., top - 2., 6., 5.], 2., fill)
            };
            if chosen {
                selected_stems = stem(selected_stems);
            } else {
                velocities = stem(velocities);
            }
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
                        (rh - 2.).max(1.),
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
    if clip.notes.is_empty() && s.recording.is_none() && guide.reference.is_none() {
        area = area.child(
            txt("Click anywhere to draw a note", 13.5, 560., sub())
                .absolute((width - 194.) * 0.5, (height - 17.) * 0.5)
                .inert(),
        );
    } else if !in_view
        && !clip.notes.is_empty()
        && s.ui.piano_drag.is_none()
        && s.recording.is_none()
    {
        area = area.child(
            panel(274., 26., base().alpha(0.9))
                .radius(6.)
                .center()
                .child(txt(
                    "Notes outside view · Fit or middle-drag",
                    12.,
                    560.,
                    sub(),
                ))
                .absolute((width - 274.) / 2., (height - 26.) / 2.)
                .inert(),
        );
    }
    let mut roll = panel(w, h, c(0x1e1e23))
        .key("roll")
        .clip_rounded(0.)
        .child(area.absolute(spec.keys, spec.ruler))
        .child(ticks.absolute(spec.keys, 0.))
        .child(keyboard(s, &spec, color).absolute(0., spec.ruler))
        .child(
            action(
                "pitch-fit",
                "Fit clip and pitches · Click again to restore",
                spec.keys,
                spec.ruler,
            )
            .gap(3.)
            .child(glyph(&FIT, 13., sub()))
            .child(txt(
                if s.ui.roll.restore.is_some() {
                    "Back"
                } else {
                    "Fit"
                },
                11.,
                620.,
                main(),
            ))
            .on_press(Studio::fit_roll)
            .absolute(0., 0.),
        );
    let (lane, button) = if let Some(cc) = s.ui.roll.controller {
        (spec.curve(s).unwrap().graph(s, color), spec.scale(cc))
    } else {
        velocity_lane(s, &spec, velocities, selected_stems)
    };
    roll = roll
        .child(lane.absolute(spec.keys, h - stems))
        .child(button.absolute(0., h - stems))
        .child(rule(0., h - stems, w, 1.));
    roll = roll.child(
        el().size(width, h)
            .absolute(spec.keys, 0.)
            .clip_rounded(0.)
            .inert()
            .child(live::cursor(h, &s.ui.live.piano, true)),
    );
    if spec.tabs > 0. {
        roll = roll.child(spec.tabs(s, clip).absolute(0., h - stems - spec.tabs));
    }
    spec.navigable(roll)
}

fn velocity_lane(
    s: &Studio,
    spec: &Roll,
    velocities: Shape,
    mut selected_stems: Shape,
) -> (El, El) {
    let width = spec.width();
    let stems = spec.velocities;
    let velocity = spec.clone();
    if let Some([ax, ay, bx, by]) = s.ui.roll.ramp {
        selected_stems = selected_stems.stroke(vec![[ax, ay], [bx, by]], 1.5, mint());
    }
    let mut lane = panel(width, stems, c(0x1b1b20))
        .key("velocity")
        .clip_rounded(0.)
        .help("Drag a stem for velocity · Shift-drag draws a ramp · Ctrl for fine control")
        .cursor(Cursor::ResizeNs)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            velocity.drag(s, d, true);
        });
    for level in [0.25, 0.5, 0.75] {
        if stems >= 55. || level == 0.5 {
            lane = lane.child(
                panel(width, 1., c(0x303037))
                    .absolute(0., spec.velocity_y(level))
                    .inert(),
            );
        }
    }
    for part in [velocities, selected_stems] {
        lane = lane.child(canvas(part).size(width, stems).absolute(0., 0.).inert());
    }
    let compact = spec.tabs == 0.;
    let size = if compact { (stems * 0.56).ceil() } else { 30. };
    let expand = action(
        "velocity-size",
        "Expand or reduce velocity lane",
        spec.keys,
        size,
    )
    .fill(surface())
    .gap(3.)
    .child(label("Vel", 11., sub()))
    .child(glyph(
        if s.ui.roll.large_velocity { &DOWN } else { &UP },
        12.,
        sub(),
    ))
    .on_press(|s: &mut Studio| s.ui.roll.large_velocity = !s.ui.roll.large_velocity);
    let mut button = panel(spec.keys, stems, surface())
        .child(expand.absolute(0., if compact { 0. } else { (stems - 30.) * 0.5 }));
    if compact {
        button = button.child(
            action(
                "open-performance",
                "MIDI · Pitch bend, CC and pressure for this clip",
                spec.keys,
                stems - size,
            )
            .gap(3.)
            .child(txt("MIDI", 10., 650., accent_for(s)))
            .child(glyph(&NEXT, 10., accent_for(s)))
            .on_press(|s: &mut Studio| s.show_performance(Controller::Bend))
            .absolute(0., size),
        );
    }
    if s.ui.roll.large_velocity && stems > 68. {
        for (value, y) in [("100%", 5.), ("0%", stems - 18.)] {
            button = button.child(txt(value, 10., 510., dim()).absolute(10., y));
        }
    }
    (lane, button)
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
        .help("Play a key · Shift-click selects its row · Wheel pans pitch · Ctrl + wheel zooms")
        .clip_rounded(0.)
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            events.keys(s, d)
        });
    for (_, p, y) in r.visible() {
        let held = s.held.contains_key(&(s.selection.track.unwrap_or(0), p));
        if r.kit && rh >= 12. {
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
        } else if r.kit || s.ui.roll.guide.folded() {
            let scale = s.ui.roll.guide.degree(p);
            let tint = if held {
                color
            } else if scale == Some(0) {
                mint()
            } else if scale.is_some() {
                c(0xc3c3c9)
            } else {
                c(0x787681)
            };
            let mut key = panel(w, (rh - 1.).max(0.5), tint);
            if rh >= 11. || (scale == Some(0) && rh >= 2.) {
                key = key.center().child(txt(pitch_name(p), 10.5, 630., ink()));
            }
            keys = keys.child(key.absolute(0., y));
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
            if (p % 12 == 0 && rh >= 1.2) || (rh >= 15. && p % 12 == 5) {
                keys = keys.child(
                    txt(pitch_name(p), 10., 660., c(0x333238))
                        .absolute(w - 20., y + (rh - 12.) * 0.5),
                );
            }
        }
        if !r.kit && !s.ui.roll.guide.folded() && s.ui.roll.guide.degree(p) == Some(0) {
            keys = keys.child(panel(4., rh, mint()).absolute(w - 4., y));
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
                            length: s.project().bar_start(4),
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
