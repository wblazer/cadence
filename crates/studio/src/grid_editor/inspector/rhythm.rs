use super::*;
use cadence_grid::{PhaseSync, pulse_hit};

#[derive(Clone, Copy)]
struct Count {
    name: &'static str,
    value: u8,
    min: u8,
    max: u8,
}

fn counts(unit: Unit) -> Vec<Count> {
    let field = |name, value, min, max| Count {
        name,
        value,
        min,
        max,
    };
    match unit {
        Unit::Phase {
            cycles, span, sync, ..
        } => vec![
            field("Cycles", cycles, 1, 32),
            field(
                if sync == PhaseSync::Bar {
                    "Bars"
                } else {
                    "Beats"
                },
                span,
                1,
                32,
            ),
        ],
        Unit::Pulse {
            steps,
            hits,
            rotate,
            ..
        } => vec![
            field("Steps", steps, 1, 32),
            field("Hits", hits, 0, steps),
            field("Rotate", rotate, 0, steps - 1),
        ],
        Unit::Lane { length, .. } => vec![field("Length", length, 1, 8)],
        _ => vec![],
    }
}

fn set(s: &mut Studio, id: Id, name: &str, value: u8, preview: bool) {
    let Some(mut g) = s
        .selection
        .track
        .and_then(|track| s.session.project().track(track))
        .and_then(|track| s.grid.graph(&track.patch))
        .cloned()
    else {
        return;
    };
    let Some(node) = g.nodes.iter_mut().find(|n| n.id == id) else {
        return;
    };
    match (&mut node.unit, name) {
        (Unit::Phase { cycles, .. }, "Cycles") => *cycles = value,
        (Unit::Phase { span, .. }, "Bars" | "Beats") => *span = value,
        (Unit::Lane { length, .. }, "Length") => *length = value,
        (
            Unit::Pulse {
                steps,
                hits,
                rotate,
                ..
            },
            "Steps",
        ) => {
            *steps = value;
            *hits = (*hits).min(value);
            *rotate %= value;
        }
        (Unit::Pulse { hits, .. }, "Hits") => *hits = value,
        (Unit::Pulse { rotate, .. }, "Rotate") => *rotate = value,
        _ => return,
    }
    if preview {
        s.preview_graph(Some(g));
    } else {
        set_graph(s, Some(g), &format!("Set {name}"));
    }
}

fn counter(id: Id, count: Count, w: f32) -> El {
    let Count {
        name,
        value,
        min,
        max,
    } = count;
    let step = |sign: &'static str, next: u8| {
        let next = next.clamp(min, max);
        click(
            format!("grid.count.{id}.{name}.{sign}"),
            format!("{name} {sign}"),
            move |s| {
                if next != value {
                    set(s, id, name, next, false);
                }
            },
        )
        .size(29., 28.)
        .radius(5.)
        .fill(c(RAISED))
        .center()
        .child(label(
            sign,
            16.,
            560.,
            if next == value { 0x66666c } else { TEXT },
        ))
    };
    let center = w - 66.;
    let bar = row()
        .key(format!("grid.count.{id}.{name}"))
        .label(name)
        .role("slider")
        .a11y_value(value.to_string())
        .cursor(Cursor::ResizeEw)
        .help(format!("{name} · {min}–{max} · Drag or use − / +"))
        .size(center, 28.)
        .radius(5.)
        .fill(c(RAISED))
        .child(
            el().absolute(0., 0.)
                .size(
                    center * (value - min + 1) as f32 / (max - min + 1) as f32,
                    28.,
                )
                .radius(5.)
                .fill(c(0xf6c773).alpha(0.13)),
        )
        .items_center()
        .px(10.)
        .justify_between()
        .child(label(name, 12., 570., TEXT))
        .child(label(value.to_string(), 13., 640., 0xf6c773))
        .on_drag(move |s: &mut Studio, d, _| {
            if !valid_drag(s, d) {
                s.cancel_preview();
            } else if d.phase == Phase::Up {
                s.end_trial(&format!("Set {name}"), d);
            } else {
                let t = (d.x / d.w.max(1.)).clamp(0., 1.);
                set(
                    s,
                    id,
                    name,
                    min + ((t * (max - min + 1) as f32) as u8).min(max - min),
                    true,
                );
            }
        });
    row()
        .gap(4.)
        .child(step("−", value.saturating_sub(1)))
        .child(bar)
        .child(step("+", value + 1))
}

pub(super) fn controls(mut pane: El, node: Node, w: f32) -> El {
    if let Unit::Pulse {
        steps,
        hits,
        rotate,
        ..
    } = node.unit
    {
        let id = node.id;
        let mut strip = row().gap(2.);
        let cell = (w + 2.) / steps as f32 - 2.;
        for i in 0..steps {
            let hit = pulse_hit(i, steps, hits, rotate);
            let tile = click(
                format!("grid.rotate.{id}.{i}"),
                format!("Start on step {}", i + 1),
                move |s| {
                    if rotate != i {
                        set(s, id, "Rotate", i, false);
                    }
                },
            )
            .help("Choose where the first hit falls · pattern before Fill")
            .size(cell, 26.)
            .radius(2.)
            .fill(c(if hit { tint(node.unit) } else { RAISED }))
            .center();
            strip = strip.child(if i == rotate {
                tile.child(el().size(cell.min(5.), 5.).radius(3.).fill(c(if hit {
                    INK
                } else {
                    TEXT
                })))
            } else {
                tile
            });
        }
        pane = pane.child(strip);
    }
    for count in counts(node.unit) {
        pane = pane.child(counter(node.id, count, w));
    }
    pane
}

pub(super) fn compare(mut pane: El, unit: Unit, old: Option<Unit>) -> El {
    let prior = old.map(counts).unwrap_or_default();
    for (i, c) in counts(unit).into_iter().enumerate() {
        pane = pane.child(compare_row(
            c.name,
            prior.get(i).map(|p| p.value.to_string()),
            c.value.to_string(),
            tint(unit),
        ));
    }
    pane
}
