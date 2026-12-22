use super::{Modal, controls::Control, icons::*, layout::Layout, live, style::*};
use crate::Studio;
use cadence_core::*;
use rune::{Cursor, Drag, El, Phase, ScrollSpec, Shape, canvas, col, row};

#[derive(Clone, Copy)]
struct Canvas {
    track: u64,
    param: Param,
    start: f64,
    span: f64,
    w: f32,
    h: f32,
}

pub struct Gesture {
    view: Canvas,
    original: Vec<Point>,
    index: Option<usize>,
}

fn points(t: &Track, param: Param) -> &[Point] {
    t.automation
        .iter()
        .find(|a| a.param == param)
        .map_or(&[], |a| a.points.as_slice())
}

impl Canvas {
    fn ctrl(self) -> Control {
        Control::Track(self.track, self.param)
    }
    fn x(self, beat: f64) -> f32 {
        ((beat - self.start) / self.span) as f32 * self.w
    }
    fn y(self, value: f32) -> f32 {
        11. + (1. - self.ctrl().position(value)) * (self.h - 22.)
    }
    fn nearest(self, line: &[Point], x: f32, y: f32) -> Option<usize> {
        line.iter()
            .enumerate()
            .map(|(i, p)| (i, (self.x(p.beat) - x).hypot(self.y(p.value) - y)))
            .filter(|(_, d)| *d < 11.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn erase(self, s: &mut Studio, x: f32, y: f32) {
        let Some(track) = s.track() else {
            return;
        };
        let mut list = points(track, self.param).to_vec();
        if let Some(i) = self.nearest(&list, x, y) {
            list.remove(i);
            s.edit(
                "Remove automation point",
                vec![Edit::Automate {
                    track: self.track,
                    param: self.param,
                    points: list,
                }],
            );
        }
    }

    fn drag(self, s: &mut Studio, d: &Drag) {
        if d.phase == Phase::Down {
            let Some(t) = s.track() else {
                return;
            };
            let original = points(t, self.param).to_owned();
            let index = self.nearest(&original, d.x, d.y);
            s.ui.auto_drag = Some(Gesture {
                view: self,
                original,
                index,
            });
        }
        if d.phase == Phase::Up {
            s.ui.auto_drag = None;
            s.end_trial(&format!("Automate {}", self.param.name()), d);
            return;
        }
        let Some(g) = &s.ui.auto_drag else {
            return;
        };
        let view = g.view;
        let mut list = g.original.clone();
        let (x, y) = if let Some(i) = g.index {
            if d.phase == Phase::Down {
                return;
            }
            let p = list.remove(i);
            (view.x(p.beat) + d.dx, view.y(p.value) + d.dy)
        } else {
            (d.x, d.y)
        };
        let raw = view.start + view.span * f64::from(x / view.w);
        let time = if d.press_mods.alt {
            raw
        } else {
            (raw / s.ui.grid).round() * s.ui.grid
        };
        let beat = time.clamp(0., s.session.project().length);
        let value = view.ctrl().value(1. - (y - 11.) / (view.h - 22.));
        list.retain(|p| (p.beat - beat).abs() > 1e-6);
        let pos = list.partition_point(|p| p.beat < beat);
        list.insert(pos, Point { beat, value });
        let label = format!(
            "{}    {}    ·    {}",
            view.ctrl().name(),
            view.ctrl().format(value),
            stamp(beat)
        );
        s.ui.value_tip = Some(label);
        s.trial(&[Edit::Automate {
            track: view.track,
            param: view.param,
            points: list,
        }]);
    }
}

fn rail(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let color = lane(t.color);
    let mut list = col()
        .w(w - 12.)
        .gap(5.)
        .child(txt(&t.name, 14., 650., color).max_w(w - 26.));
    let half = (w - 31.) * 0.5;
    for pair in Param::ALL.chunks(2) {
        let mut line = row().gap(5.);
        for &param in pair {
            let label = match param {
                Param::Resonance => "Reso",
                Param::Reverb => "Space",
                Param::Gain => "Volume",
                _ => param.name(),
            };
            let active = param == s.ui.param;
            let automated = !points(t, param).is_empty();
            let mut choose = action(format!("auto-{param:?}"), param.name(), half, 24.)
                .fill(if active { color.alpha(0.16) } else { raised() })
                .child(txt(
                    label,
                    if w < 175. { 10.5 } else { 11.5 },
                    590.,
                    if active { color } else { sub() },
                ));
            if automated {
                choose = choose.child(panel(4., 4., color).radius(2.).absolute(half - 8., 4.));
            }
            line = line.child(choose.on_press(move |s: &mut Studio| s.ui.param = param));
        }
        list = list.child(line);
    }
    let count = points(t, s.ui.param).len();
    if count > 0 {
        list = list.child(
            action(
                "auto-clear",
                "Clear automation for this parameter",
                w - 28.,
                27.,
            )
            .gap(6.)
            .child(glyph(&TRASH, 12., sub()))
            .child(txt(format!("Clear {count} points"), 11., 550., sub()))
            .on_press(|s: &mut Studio| {
                if let Some(track) = s.selection.track {
                    s.edit(
                        "Clear automation",
                        vec![Edit::Automate {
                            track,
                            param: s.ui.param,
                            points: vec![],
                        }],
                    );
                }
            }),
        );
    }
    col()
        .key("automation-controls")
        .size(w, h)
        .fill(surface())
        .padding(10.)
        .scroll(ScrollSpec::default())
        .child(list)
}

pub fn view(s: &Studio, l: Layout) -> El {
    let h = l.dock_body();
    let Some(t) = s.track() else {
        return panel(l.w, h, surface()).center().child(
            titled("add-auto-track", "Add a track", &PLUS, 130., main(), |s| {
                s.open(Modal::AddTrack)
            })
            .fill(raised()),
        );
    };
    let color = lane(t.color);
    let w = l.timeline();
    let height = (h - 26.).max(60.);
    let view = Canvas {
        track: t.id,
        param: s.ui.param,
        start: s.ui.start,
        span: s.ui.beats,
        w,
        h: height,
    };
    s.ui.live.motion_width.set(w);
    let line = points(t, s.ui.param);
    let mut graph = panel(w, height, c(0x1b1b20))
        .key("automation-canvas")
        .clip_rounded(0.)
        .role("group")
        .label(format!("{} automation", view.ctrl().name()))
        .help("Click to add · Alt for free timing · Drag to move · Right-click to remove")
        .cursor(Cursor::Crosshair)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            view.drag(s, d);
        })
        .on_secondary_press_local(move |s: &mut Studio, e, _| view.erase(s, e.x, e.y));
    let mut shape = Shape::new();
    for i in 0..=4 {
        let y = view.y(view.ctrl().value(i as f32 * 0.25));
        shape = shape.rect(
            [0., y, w, 1.],
            main().alpha(if i == 2 { 0.13 } else { 0.062 }),
        );
    }
    let mut time = panel(w, 25., surface())
        .key("auto-time")
        .clip_rounded(0.)
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d, _| {
            if !d.cancelled() {
                s.act(Command::Seek {
                    beat: view.start + view.span * (d.x / w).clamp(0., 1.) as f64,
                });
            }
        });
    let beat_w = w / view.span as f32;
    let grid = if beat_w > 11. {
        1.
    } else {
        4. * (14. / (4. * beat_w)).ceil() as f64
    };
    let mut b = (view.start / grid).ceil() * grid;
    let mut last_label = -100.;
    while b < view.start + view.span {
        let x = view.x(b);
        let bar = b.rem_euclid(4.) < 1e-6;
        shape = shape.rect(
            [x.round(), 0., 1., height],
            main().alpha(if bar { 0.12 } else { 0.04 }),
        );
        if bar && x - last_label > 42. {
            time = time.child(
                txt(format!("{}", (b / 4.) as u32 + 1), 11., 570., sub()).absolute(x + 5., 6.),
            );
            last_label = x;
        }
        b += grid;
    }
    let mut path = vec![[0., view.y(t.value_at(view.param, view.start))]];
    for p in line {
        if p.beat >= view.start && p.beat <= view.start + view.span {
            path.push([view.x(p.beat), view.y(p.value)]);
        }
    }
    path.push([w, view.y(t.value_at(view.param, view.start + view.span))]);
    for pair in path.windows(2) {
        let ([xa, ya], [xb, yb]) = (pair[0], pair[1]);
        for i in 0..((xb - xa) / 2.).floor().max(0.) as usize {
            let x = xa + i as f32 * 2.;
            let y = ya + (yb - ya) * (x - xa) / (xb - xa);
            shape = shape.rect(
                [x, y, 2., height - y],
                color.alpha(if line.is_empty() { 0.025 } else { 0.082 }),
            );
        }
    }
    shape = shape.stroke(
        path.clone(),
        1.9,
        if line.is_empty() {
            color.alpha(0.53)
        } else {
            color
        },
    );
    let dense = path.len() > 240;
    if dense {
        for p in path.iter().skip(1).take(path.len() - 2) {
            shape = shape.rect([p[0] - 2., p[1] - 2., 4., 4.], color);
        }
    }
    graph = graph.child(canvas(shape).size(w, height).absolute(0., 0.).inert());
    if !dense {
        for p in path.iter().skip(1).take(path.len() - 2) {
            graph = graph.child(
                panel(9., 9., color)
                    .radius(4.5)
                    .border(1.5, base())
                    .absolute(p[0] - 4.5, p[1] - 4.5)
                    .inert(),
            );
        }
    }
    if line.is_empty() {
        let width = 238f32.min(w - 8.);
        graph = graph.child(
            panel(width, 27., base().alpha(0.82))
                .radius(6.)
                .center()
                .child(txt(
                    format!("Click to automate {}", view.ctrl().name().to_lowercase()),
                    12.,
                    580.,
                    sub(),
                ))
                .absolute((w - width) / 2., height * 0.53 - 14.)
                .inert(),
        );
    }
    for v in [0., 1.] {
        let y = if v == 0. { height - 20. } else { 4. };
        graph = graph.child(
            txt(view.ctrl().format(view.ctrl().value(v)), 10.5, 600., sub())
                .absolute(7., y)
                .inert(),
        );
    }
    let box_ = panel(w, h, base())
        .clip_rounded(0.)
        .child(time.absolute(0., 0.))
        .child(graph.absolute(0., 25.))
        .child(live::cursor(h, &s.ui.live.motion, false));
    panel(l.w, h, base())
        .child(rail(s, t, l.rail, h).absolute(0., 0.))
        .child(box_.absolute(l.rail, 0.))
}
