use super::*;
use crate::{
    takes::Brush,
    ui::{audio::take_shape, music_grid},
};
use rune::{Cursor, Drag, Phase, canvas};

#[derive(Clone, Copy)]
struct Scale {
    start: f64,
    end: f64,
    width: f32,
}

impl Scale {
    fn x(self, beat: f64) -> f32 {
        ((beat - self.start) / (self.end - self.start)) as f32 * self.width
    }
    fn map(self, range: [f64; 2]) -> Option<([f64; 2], f32, f32)> {
        let a = range[0].max(self.start);
        let b = range[1].min(self.end);
        (b > a).then_some(([a, b], self.x(a), self.x(b) - self.x(a)))
    }
}

fn tint(i: usize) -> Color {
    if i == 0 {
        c(0xb4b8cd)
    } else {
        lane(((i - 1) % 10) as u8)
    }
}

fn segments(e: &Editor) -> Vec<(usize, [f64; 2])> {
    let axis = e.axis();
    let mut parts = vec![];
    if let Some(stack) = e.stack() {
        for p in &stack.picks {
            if let Some(span) = axis.visible(&e.doc, [p.from, p.to]) {
                parts.push((p.lane, span));
            }
        }
    }
    if axis.scale < 0. {
        parts.reverse();
    }
    let mut cursor = axis.start;
    let mut regions = Vec::with_capacity(2 * parts.len() + 1);
    for (i, [a, b]) in parts {
        if a - cursor > 1e-8 {
            regions.push((0, [cursor, a]));
        }
        regions.push((i, [a, b]));
        cursor = b;
    }
    if axis.end - cursor > 1e-8 {
        regions.push((0, [cursor, axis.end]));
    }
    regions
}

fn drag(s: &mut Studio, d: &mut Drag, lane: Option<usize>, comp: bool) {
    let grid = s.ui.grid;
    let e = state(s);
    let [start, end] = e.view;
    let beat = start + ((d.x / d.w).clamp(0., 1.) as f64) * (end - start);
    let snapped = if e.snap && !d.press_mods.shift && grid > 0. {
        ((beat / grid).round() * grid).clamp(start, end)
    } else {
        beat
    };
    if d.phase == Phase::Down {
        let mut brush = lane.map_or(Brush::Range, Brush::Lane);
        let mut from = snapped;
        if comp {
            let parts = segments(e);
            let mut nearest = (end - start) * 9. / d.w as f64;
            for pair in parts.windows(2) {
                let (left, [lo, edge]) = pair[0];
                let (right, [_, hi]) = pair[1];
                let diff = (beat - edge).abs();
                if diff < nearest {
                    brush = Brush::Seam {
                        left,
                        right,
                        lo,
                        hi,
                    };
                    from = edge;
                    nearest = diff;
                }
            }
        }
        e.paint = Some((brush, from, from));
        return;
    }
    let Some((brush, from, _)) = e.paint else {
        return;
    };
    let to = if let Brush::Seam { lo, hi, .. } = brush {
        snapped.clamp(lo, hi)
    } else {
        snapped
    };
    if d.phase != Phase::Up {
        e.paint = Some((brush, from, to));
        return;
    }
    e.paint = None;
    if d.cancelled() {
        return;
    }
    if d.dx.abs() < 3. {
        if let Some(i) = lane {
            s.hear(Listen::Lane(i));
        } else if comp {
            s.hear(Listen::Comp);
        } else {
            let m = e.doc.measure(beat);
            let range = [m.start.max(start), m.end.min(end)];
            if range[1] - range[0] >= 1. / 16. {
                change_range(s, range);
            }
        }
        return;
    }
    let range = [from.min(to), from.max(to)];
    let i = match brush {
        Brush::Lane(i) => i,
        Brush::Range => {
            if range[1] - range[0] >= 1. / 16. {
                change_range(s, range);
            } else {
                s.error("Drag a wider punch range");
            }
            return;
        }
        Brush::Seam { left, right, .. } => {
            if to < from {
                right
            } else {
                left
            }
        }
    };
    match e.phrase(i, range) {
        Ok(a) => s.revise_takes(Some(a)),
        Err(err) => s.error(err.to_string()),
    }
}

fn wave(e: &Editor, span: [f64; 2], i: usize, scale: Scale, h: f32, fg: Color) -> El {
    let Some((beats, x, w)) = scale.map(span) else {
        return el();
    };
    let shape = take_shape(&e.doc, e.lead(), i, beats, [w, h], fg);
    canvas(shape).size(w, h).absolute(x, 0.).inert()
}

fn left(e: &Editor, mode: Listen, w: f32, h: f32) -> El {
    let (name, color) = match mode {
        Listen::Comp => ("Comp".to_string(), mint()),
        Listen::Lane(0) => ("Lead".to_string(), tint(0)),
        Listen::Lane(i) => (
            {
                let name = &e.stack().unwrap().lanes[i - 1].name;
                if w < 136. && name.ends_with(" · partial") {
                    name.trim_start_matches("Pass ").to_string()
                } else if name.starts_with("Pass ") {
                    name.clone()
                } else {
                    format!("{i}  {name}")
                }
            },
            tint(i),
        ),
    };
    let active = e.listening == Some(mode);
    let selected = mode == Listen::Lane(e.selected);
    action(format!("listen-{mode:?}"), &name, w, h)
        .gap(6.)
        .fill(if active || selected {
            color.alpha(0.15)
        } else {
            base()
        })
        .child(glyph(if active { &STOP } else { &PLAY }, 13., color))
        .child(
            txt(
                &name,
                12.,
                600.,
                if selected || active { main() } else { color },
            )
            .w(w - 34.),
        )
        .on_press(move |s: &mut Studio| s.hear(mode))
        .help(format!("Hear {name} in the marked range"))
}

fn ruler(e: &Editor, scale: Scale) -> El {
    let w = scale.width;
    let [a, b] = match e.paint {
        Some((Brush::Range, x, y)) => [x.min(y), x.max(y)],
        _ => e.range,
    };
    let mut r = panel(w, 25., base())
        .radius(4.)
        .key("punch-ruler")
        .cursor(Cursor::Pointer)
        .on_drag(|s: &mut Studio, d, tx| {
            tx.instant();
            drag(s, d, None, false);
        })
        .help("Drag to mark a punch range · Click a bar");
    if let Some((_, x, len)) = scale.map([a, b]) {
        r = r
            .child(
                panel(len, 25., accent().alpha(0.18))
                    .absolute(x, 0.)
                    .inert(),
            )
            .child(rule(x, 0., len, 2.).fill(accent()))
            .child(rule(x, 0., 3., 22.).fill(accent()))
            .child(rule((x + len - 3.).max(x), 0., 3., 22.).fill(accent()));
    }
    let gap = (scale.end - scale.start) / w as f64;
    for t in music_grid::ticks(&e.doc, scale.start, scale.end - scale.start, 14. * gap) {
        let x = scale.x(t.beat);
        r = r.child(rule(x, 18., 1., 7.).fill(dim()));
        if t.pulse == 0 && x < w - 24. {
            r = r.child(
                txt(format!("{}", t.bar + 1), 10.5, 620., main())
                    .max_w(38.)
                    .absolute(x + 4., 4.)
                    .inert(),
            );
        }
    }
    r
}

fn lane_row(
    e: &Editor,
    scale: Scale,
    h: f32,
    lane: Option<usize>,
    parts: &[(usize, [f64; 2])],
) -> El {
    let w = scale.width;
    let mut band = panel(w, h, c(0x191920))
        .key(format!("take-wave-{lane:?}"))
        .radius(4.)
        .clip_rounded(4.)
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            drag(s, d, lane, lane.is_none());
        })
        .help(if lane.is_none() {
            "Slide a seam · Click to hear comp"
        } else {
            "Click to hear this take · Drag over a phrase to choose it"
        });
    if let Some(i) = lane
        && let Some(span) = e.visible(i)
        && let Some((_, x, len)) = scale.map(span)
    {
        band = band.child(rule(x, 0., len, h).fill(tint(i).alpha(0.055)));
    }
    for &(i, span) in parts {
        if lane.is_some_and(|j| j != i) {
            continue;
        }
        if let Some((_, x, len)) = scale.map(span) {
            let color = tint(i);
            band = band
                .child(rule(x, 0., len, h).fill(color.alpha(if lane.is_some() {
                    0.18
                } else {
                    0.32
                })))
                .child(rule(x, 0., len, 2.).fill(color));
            if lane.is_none() {
                band = band.child(wave(e, span, i, scale, h, color));
                if span[0] > scale.start {
                    band = band
                        .child(rule(x - 1., 0., 2., h).fill(main()))
                        .child(rule(x - 4., 1., 8., 6.).fill(main()).radius(2.));
                }
            }
        }
    }
    if let Some(i) = lane
        && let Some(span) = e.visible(i)
    {
        band = band.child(wave(e, span, i, scale, h, tint(i).alpha(0.86)));
    }
    if let Some((_, x, len)) = scale.map(e.range) {
        if x > 0. {
            band = band.child(rule(0., 0., x, h).fill(base().alpha(0.48)));
        }
        if w > x + len {
            band = band.child(rule(x + len, 0., w - x - len, h).fill(base().alpha(0.48)));
        }
        band = band
            .child(rule(x, 0., 1., h).fill(accent()))
            .child(rule(x + len - 1., 0., 1., h).fill(accent()));
    }
    if let Some((brush, from, to)) = e.paint {
        let show = match brush {
            Brush::Range => true,
            Brush::Lane(j) => lane == Some(j) || lane.is_none(),
            Brush::Seam { .. } => lane.is_none(),
        };
        if show {
            let x = scale.x(from.min(to));
            band = band
                .child(
                    rule(x, 0., (scale.x(to) - scale.x(from)).abs().max(1.), h)
                        .fill(mint().alpha(0.36)),
                )
                .child(rule(scale.x(to), 0., 2., h).fill(mint()));
        }
    }
    band
}

pub(super) fn view(s: &Studio, e: &Editor, w: f32, h: f32, rows: usize) -> El {
    let lw = if w < 536. { 88. } else { (w * 0.18).min(150.) };
    let start = e.scroll.min(e.count().saturating_sub(rows));
    let scale = Scale {
        width: w - lw - 5.,
        start: e.view[0],
        end: e.view[1],
    };
    let parts = segments(e);
    let mut view = col().gap(3.).w(w).child(
        bar(w)
            .child(txt("MARK", 10.5, 670., accent()).w(lw))
            .child(ruler(e, scale)),
    );
    let mut height = 25.;
    for mode in [Listen::Comp, Listen::Lane(0)]
        .into_iter()
        .chain((start + 1..=e.count().min(start + rows)).map(Listen::Lane))
    {
        let lane = match mode {
            Listen::Comp => None,
            Listen::Lane(i) => Some(i),
        };
        view = view.child(
            bar(w)
                .child(left(e, mode, lw, h))
                .child(lane_row(e, scale, h, lane, &parts)),
        );
        height += h + 3.;
    }
    s.ui.live.audition_width.set(scale.width);
    if s.status.playing {
        view = view.child(
            rule(lw + 5., 0., 1.6, height)
                .fill(main())
                .live_offset(&s.ui.live.audition),
        );
    }
    view
}
