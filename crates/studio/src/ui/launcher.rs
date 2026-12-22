use super::{Studio, icons::*, style::*};
use crate::launcher::{Jam, Step};
use cadence_core::{Author, Clip, LaunchAction as Act, LaunchGrid as Grid, Project, Track};
use rune::{Color, El, Icon, Key, KeyEvent, Shape, Tx, canvas, col, el, row};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

mod matrix;
mod ribbon;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct View {
    row: usize,
    scene: usize,
    top: Cell<usize>,
    left: Cell<usize>,
    wheel: f32,
    once: bool,
    exiting: bool,
    restart: bool,
    end: Option<f64>,
    last: Option<Instant>,
}

pub fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    if let Some(delay) = s.next_poll() {
        tx.wake_after(delay);
    }
    let redraw = s.launcher.waiting()
        && s.ui
            .launch
            .last
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(32));
    if redraw {
        s.ui.launch.last = Some(Instant::now());
    }
    redraw
}

pub fn back(s: &mut Studio) {
    s.launcher.claim();
    if s.launcher.jam.as_ref().is_some_and(|j| j.started) || s.launcher.waiting() {
        s.ui.launch.exiting = true;
        s.ui.launch.restart = false;
    } else {
        s.perform(Act::Back { discard: false });
    }
}

fn confirm(s: &mut Studio) {
    if s.ui.launch.exiting {
        s.perform(Act::Back { discard: true });
    } else if s.ui.launch.restart {
        s.ui.launch.restart = false;
        s.ui.launch.end = None;
        s.perform(Act::Restart);
    }
}

fn select(s: &mut Studio, dx: isize, dy: isize) {
    let Some(j) = &s.launcher.jam else { return };
    let v = &mut s.ui.launch;
    v.row = v.row.saturating_add_signed(dy).min(j.board.rows.len() - 1);
    v.scene = v
        .scene
        .saturating_add_signed(dx)
        .min(j.board.scenes.len() - 1);
}

fn pad(s: &mut Studio, row: usize, scene: usize, now: bool) {
    let Some(j) = &s.launcher.jam else { return };
    let Some(&track) = j.board.rows.get(row) else {
        return;
    };
    let Some(col) = j.board.scenes.get(scene) else {
        return;
    };
    let t = &s.session.project().tracks[track];
    let clip = col.pad(track);
    let (_, queued) = j.state(s.session.project(), t.id, s.status.beat);
    let v = &mut s.ui.launch;
    v.row = row;
    v.scene = scene;
    let grid = now.then_some(Grid::Now);
    let action = if !now && queued.is_some_and(|q| q.clip == clip) {
        Act::Cancel { track: Some(t.id) }
    } else if let Some(clip) = clip {
        Act::Fire {
            clips: vec![clip],
            replace: false,
            once: v.once,
            grid,
        }
    } else {
        Act::Stop {
            track: Some(t.id),
            grid,
        }
    };
    s.perform(action);
}

fn scene(s: &mut Studio, index: usize, now: bool) {
    if s.launcher
        .jam
        .as_ref()
        .is_some_and(|j| index < j.board.scenes.len())
    {
        s.ui.launch.scene = index;
        s.perform(Act::Scene {
            scene: index + 1,
            once: s.ui.launch.once,
            grid: now.then_some(Grid::Now),
        });
    }
}

fn snapshot(s: &mut Studio) {
    s.launcher.claim();
    let generation = s.launcher.generation;
    s.perform(Act::Snapshot);
    if generation != s.launcher.generation {
        select(s, isize::MAX, 0);
        s.message("Mix pinned for this jam · Click its scene to recall it");
    }
}

fn next_grid(s: &mut Studio) {
    let Some(j) = &s.launcher.jam else { return };
    let grid = match j.grid {
        Grid::Now => Grid::HalfPulse,
        Grid::HalfPulse => Grid::Pulse,
        Grid::Pulse => Grid::Bar,
        Grid::Bar => Grid::TwoBars,
        Grid::TwoBars => Grid::Now,
    };
    s.perform(Act::Grid { grid });
}

fn key_text(k: &KeyEvent) -> &str {
    match &k.key {
        Key::Text(t) => t,
        _ => "",
    }
}

pub fn key(s: &mut Studio, k: &KeyEvent, tx: &mut Tx) -> bool {
    s.launcher.claim();
    if tx.key_repeat() && !matches!(k.key, Key::Left | Key::Right | Key::Up | Key::Down) {
        return true;
    }
    if s.ui.launch.exiting || s.ui.launch.restart {
        match k.key {
            Key::Escape => {
                s.ui.launch.exiting = false;
                s.ui.launch.restart = false;
            }
            Key::Enter => confirm(s),
            _ => {}
        }
        return true;
    }
    let Some(j) = s.launcher.jam.as_ref() else {
        return false;
    };
    let (scene_index, row) = (s.ui.launch.scene, s.ui.launch.row);
    let text = key_text(k);
    match k.key {
        Key::Escape => back(s),
        Key::Left => select(s, -1, 0),
        Key::Right => select(s, 1, 0),
        Key::Up => select(s, 0, -1),
        Key::Down => select(s, 0, 1),
        _ if k.mods.cmd || k.mods.ctrl || j.stopped || j.finishing => (),
        Key::Enter if k.mods.shift => scene(s, scene_index, k.mods.alt),
        Key::Enter => pad(s, row, scene_index, k.mods.alt),
        Key::Delete | Key::Backspace => s.perform(Act::Stop {
            track: Some(s.session.project().tracks[j.board.rows[row]].id),
            grid: k.mods.shift.then_some(Grid::Now),
        }),
        _ if text == " " && j.started => s.perform(Act::Finish {
            grid: k.mods.shift.then_some(Grid::Now),
        }),
        _ if text.eq_ignore_ascii_case("q") => next_grid(s),
        _ if text.eq_ignore_ascii_case("o") => s.ui.launch.once = !s.ui.launch.once,
        _ if text.eq_ignore_ascii_case("c") => s.perform(Act::Cancel { track: None }),
        _ if text.eq_ignore_ascii_case("m") => snapshot(s),
        _ if text == "0" => s.perform(Act::Stop {
            track: None,
            grid: None,
        }),
        _ => {
            if let Ok(n @ 1..=9) = text.parse::<usize>() {
                scene(s, n - 1, k.mods.alt)
            }
        }
    }
    true
}

fn button(
    key: &str,
    name: &str,
    icon: &'static Icon,
    w: f32,
    highlight: Option<Color>,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    let fg = if highlight.is_some() { ink() } else { main() };
    action(format!("launch-{key}"), name, w, 32.)
        .fill(highlight.unwrap_or_else(raised))
        .gap(6.)
        .child(glyph(icon, 14., fg))
        .child(txt(name, 12.5, 640., fg))
        .on_press(f)
}

fn header(s: &Studio, j: &Jam, w: f32, h: f32) -> El {
    let p = s.session.project();
    let beat = s.status.beat;
    let m = p.measure(beat);
    let status = if j.stopped {
        "Review"
    } else if j.finishing {
        "Ending"
    } else if j.started {
        "Live"
    } else {
        "Ready"
    };
    let active = if j.started && !j.stopped {
        mint()
    } else {
        sub()
    };
    let mut r = row()
        .size(w, h)
        .center_y()
        .gap(if w < 640. { 6. } else { 12. })
        .child(button("timeline", "Timeline", &BACK, 95., None, back));
    if w >= 670. {
        r = r.child(txt("Clip launcher", 17., 680., main()));
    }
    if w >= 940. {
        r = r.child(txt(&p.name, 13., 520., sub()).max_w(w - 850.));
    }
    r = r
        .child(el().grow(1.))
        .child(glyph(&DOT, 10., active))
        .child(txt(
            if j.author == Author::Agent {
                format!("Agent · {status}")
            } else {
                status.into()
            },
            12.,
            640.,
            active,
        ))
        .child(txt(p.stamp(beat), 16., 680., main()));
    if w >= 560. {
        r = r.child(txt(
            format!(
                "{:.0} BPM   {}/{}",
                p.bpm_at(beat),
                m.numerator,
                m.denominator
            ),
            12.,
            580.,
            sub(),
        ));
    }
    if j.stopped {
        r.child(button(
            "take",
            "Make take B",
            &CHECK,
            119.,
            Some(mint()),
            |s| {
                s.perform(Act::Take {
                    end: s.ui.launch.end,
                })
            },
        ))
    } else if j.started {
        let title = if j.finishing { "End now" } else { "Finish" };
        r.child(button(
            "finish",
            title,
            &STOP,
            99.,
            Some(accent()),
            move |s| {
                let grid = s
                    .launcher
                    .jam
                    .as_ref()
                    .is_some_and(|j| j.finishing)
                    .then_some(Grid::Now);
                s.perform(Act::Finish { grid })
            },
        ))
    } else {
        r.child(txt("Tap a pad", 11.5, 570., dim()))
    }
}

fn pulses(s: &Studio, j: &Jam) -> El {
    let p = s.session.project();
    let beat = s.status.beat;
    let m = p.measure(beat);
    let pos = (beat - m.start) / m.pulse();
    let width = 154.;
    let stride = width / m.numerator as f32;
    let mut shape = Shape::new();
    for i in 0..m.numerator {
        let passed = f64::from(i) < pos;
        let level = if !passed {
            line()
        } else if j.finishing {
            accent()
        } else {
            mint()
        };
        let lit = passed && pos < f64::from(i) + 1.;
        let h = if lit { 12. } else { 6. };
        let w = (stride * 0.8).min(30.);
        shape = shape.rounded_rect([f32::from(i) * stride, 8. - h / 2., w, h], 2., level);
    }
    row()
        .center_y()
        .gap(8.)
        .child(canvas(shape).size(width, 16.))
        .child(txt(
            format!("{}/{}", pos.floor() as usize + 1, m.numerator),
            12.,
            620.,
            sub(),
        ))
}

fn controls(s: &Studio, j: &Jam, w: f32) -> El {
    let tiny = w < 690.;
    let mut r = row()
        .size(w, 41.)
        .center_y()
        .gap(if tiny { 4. } else { 7. });
    if j.stopped {
        let end = j.end.unwrap_or_default();
        let trim = s.ui.launch.end.unwrap_or(end);
        let position = s.session.project().measure((trim - 1e-6).max(0.));
        r = r
            .child(button("again", "Restart", &REPEAT, 94., None, |s| {
                s.launcher.claim();
                s.ui.launch.restart = true
            }))
            .child(el().grow(1.))
            .child(txt(
                if tiny { "End" } else { "Take ends at" },
                12.,
                540.,
                sub(),
            ))
            .child(
                tool(
                    "launch-trim",
                    "Shorten by a bar",
                    &MINUS,
                    main(),
                    move |s| {
                        s.launcher.claim();
                        if position.start >= 0.25 {
                            s.ui.launch.end = Some(position.start);
                        }
                    },
                )
                .fill(raised()),
            )
            .child(txt(format!("{trim:.2} beats"), 12., 600., main()))
            .child(
                tool(
                    "launch-extend",
                    "Extend by a bar",
                    &PLUS,
                    main(),
                    move |s| {
                        s.launcher.claim();
                        s.ui.launch.end = Some(s.session.project().measure(trim).end.min(end));
                    },
                )
                .fill(raised()),
            )
            .child(chip("launch-reset", "Full", 50., raised(), sub(), |s| {
                s.launcher.claim();
                s.ui.launch.end = None
            }));
        return r;
    }
    let label = match j.grid {
        Grid::Bar => "1 bar",
        Grid::Now => "Now",
        Grid::TwoBars => "2 bars",
        Grid::Pulse => "Pulse",
        Grid::HalfPulse => "½ pulse",
    };
    if !tiny {
        r = r.child(txt("Launch on", 12., 550., sub()));
    }
    r = r
        .child(button("grid", label, &CLOCK, 92., Some(lilac()), next_grid))
        .child(button(
            "mode",
            if s.ui.launch.once { "Once" } else { "Loop" },
            if s.ui.launch.once { &PLAY } else { &REPEAT },
            82.,
            None,
            |s| {
                s.launcher.claim();
                s.ui.launch.once = !s.ui.launch.once;
            },
        ))
        .child(button(
            "mix",
            if tiny { "Pin" } else { "Pin mix" },
            &PLUS,
            if tiny { 59. } else { 90. },
            None,
            snapshot,
        ))
        .child(el().grow(1.));
    if w >= 880. {
        r = r.child(if j.started {
            pulses(s, j)
        } else {
            txt("First launch starts on beat one", 12., 540., sub())
        });
        r = r.child(el().grow(1.));
    }
    r.child(button(
        "cancel",
        if tiny { "Cancel" } else { "Cancel cues" },
        &UNDO,
        if tiny { 79. } else { 117. },
        None,
        |s| s.perform(Act::Cancel { track: None }),
    ))
    .child(button("all", "Stop all", &STOP, 87., None, |s| {
        s.perform(Act::Stop {
            track: None,
            grid: None,
        })
    }))
}

fn prompt(s: &Studio, w: f32, h: f32) -> El {
    let width = w.min(442.) - 24.;
    let restart = s.ui.launch.restart;
    let title = if restart {
        "Start another jam?"
    } else {
        "Back to the timeline?"
    };
    let label = if restart {
        "Discard & restart"
    } else {
        "Discard jam"
    };
    panel(w, h, c(0x0a0a0d).alpha(0.76))
        .center()
        .on_press(|_: &mut Studio| {})
        .child(
            col()
                .w(width)
                .gap(14.)
                .px(20.)
                .py(20.)
                .radius(12.)
                .fill(surface())
                .child(txt(title, 18., 660., main()))
                .child(txt(
                    "These cues will be lost. The original clips stay intact.",
                    13.,
                    500.,
                    sub(),
                ))
                .child(
                    row()
                        .gap(8.)
                        .child(el().grow(1.))
                        .child(button("stay", "Stay", &BACK, 85., None, |s| {
                            s.ui.launch.exiting = false;
                            s.ui.launch.restart = false;
                        }))
                        .child(button("discard", label, &TRASH, 156., Some(red()), confirm)),
                ),
        )
}

pub fn view(s: &Studio, j: &Jam, w: f32, h: f32) -> El {
    let margin = if w < 700. { 9. } else { 18. };
    let width = w - 2. * margin;
    let header_h = if h < 540. { 46. } else { 60. };
    let ribbon_h = (h * 0.18).clamp(58., 168.);
    let matrix_h = h - header_h - 41. - ribbon_h - 36.;
    let mut page = col()
        .key("launch-page")
        .size(w, h)
        .px(margin)
        .fill(base())
        .clip_rounded(0.)
        .instant_changes()
        .child(header(s, j, width, header_h))
        .child(controls(s, j, width))
        .child(matrix::grid(s, j, width, matrix_h))
        .child(ribbon::view(s, j, width, ribbon_h));
    let tip = if j.stopped {
        "Take B replaces the timeline only if kept · Undo restores the original"
    } else if w < 700. {
        "Arrows + Enter · 1–9 scenes · Space finishes · Esc returns"
    } else {
        "Arrows + Enter  Pad     Shift Enter  Scene     1–9  Scenes     Q  Grid     O  Once     C  Cancel     Space  Finish     Esc  Timeline"
    };
    let (text, color) = if let Some((message, _, true)) = &s.notice {
        (message.as_str(), red())
    } else {
        (tip, sub())
    };
    page = page.child(
        row()
            .size(width, 36.)
            .center_y()
            .gap(8.)
            .child(txt(text, if w < 700. { 11. } else { 12. }, 530., color).shrink())
            .child(el().grow(1.))
            .child(txt(
                if s.silent {
                    "Silent"
                } else if s.missing_output() {
                    "No output"
                } else {
                    ""
                },
                11.,
                600.,
                accent(),
            )),
    );
    if s.ui.launch.exiting || s.ui.launch.restart {
        page = page.child(prompt(s, w, h).absolute(0., 0.));
    }
    page
}
