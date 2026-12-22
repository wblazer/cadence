mod board;
mod inspector;
mod patch;
#[cfg(test)]
mod tests;

use crate::studio::Studio;
use cadence_core::{Command, Edit, PatchUpdate, Side};
use cadence_grid::{Controls, Graph, Id, Node, Unit};
use patch::{Jack, connect, title};
use rune::{Color, Cursor, El, Key, LineCap, Shape, TextStyle, canvas, col, el, row, text};
use std::{cell::RefCell, sync::OnceLock};

const BASE: u32 = 0x17171b;
const SURFACE: u32 = 0x202025;
const RAISED: u32 = 0x29292f;
const LINE: u32 = 0x38383f;
const TEXT: u32 = 0xf5f2ec;
const DIM: u32 = 0xb8b5b4;
const PEACH: u32 = 0xff996b;
const INK: u32 = 0x211915;
const LILAC: u32 = 0xb99af5;
const JADE: u32 = 0x6bd5c5;

#[derive(Default, Clone, Copy, Debug, PartialEq)]
enum Dock {
    #[default]
    Board,
    Inspect,
    Presets,
    Add,
    Twist,
    Source(Jack),
    Output,
}

#[derive(Default)]
pub struct Editor {
    selected: Option<Id>,
    dock: Dock,
    preset: usize,
    wire: Option<Jack>,
    tail: Option<[f32; 2]>,
    gesture: Option<(Option<u64>, u64)>,
    step_range: Option<(Option<u64>, Id, bool)>,
    scope: RefCell<Option<board::Scope>>,
}

impl Editor {
    fn select(&mut self, id: Id) {
        self.step_range = None;
        self.selected = Some(id);
        self.open(Dock::Inspect);
    }

    fn open(&mut self, dock: Dock) {
        self.dock = dock;
        self.wire = None;
        self.tail = None;
    }

    fn selected(&self, graph: &Graph) -> Node {
        self.selected
            .and_then(|id| graph.node(id))
            .or_else(|| graph.node(graph.left))
            .copied()
            .unwrap_or(graph.nodes[0])
    }
}

fn factory() -> &'static [(String, Graph)] {
    static GRAPHS: OnceLock<Vec<(String, Graph)>> = OnceLock::new();
    GRAPHS.get_or_init(cadence_grid::presets)
}

fn current(s: &Studio) -> Option<&Graph> {
    s.track()?.patch.graph.as_deref()
}

fn install(s: &mut Studio, index: usize) {
    let (name, graph) = &factory()[index];
    s.grid.preset = index;
    s.grid.step_range = None;
    s.grid.selected = Some(graph.left);
    s.grid.open(Dock::Board);
    s.set_graph(Some(graph.clone()), &format!("Use {name}"));
}

fn in_take(s: &Studio) -> bool {
    s.session
        .variation()
        .is_some_and(|take| take.side == Side::B)
}

fn original(s: &Studio) -> Option<&Graph> {
    s.session
        .original()
        .track(s.selection.track?)?
        .patch
        .graph
        .as_deref()
}

fn delta(before: &Graph, node: &Node) -> Option<&'static str> {
    match before.node(node.id) {
        None => Some("New"),
        Some(old) if std::mem::discriminant(&old.unit) != std::mem::discriminant(&node.unit) => {
            Some("Replaced")
        }
        Some(old) if old.unit.ports() != node.unit.ports() => Some("Rewired"),
        Some(old) if old.unit != node.unit => Some("Edited"),
        _ => None,
    }
}

fn propose(s: &mut Studio, graph: Graph, label: String) {
    let Some(track) = s.track().map(|t| t.id) else {
        return;
    };
    s.grid.step_range = None;
    s.grid.selected = Some(graph.left);
    s.grid.open(Dock::Board);
    s.act(Command::Propose {
        label,
        edits: vec![Edit::Patch {
            track,
            patch: PatchUpdate {
                graph: Some(graph),
                ..Default::default()
            },
        }],
    });
}

fn route(s: &mut Studio, to: Jack, from: Option<Id>) {
    let Some(graph) = current(s) else { return };
    let result = connect(graph, to, from);
    s.grid.open(Dock::Board);
    if let Jack::Input(id, _) = to {
        s.grid.selected = Some(id);
    }
    match result {
        Ok(g) => s.set_graph(Some(g), &format!("Route {}", to.label())),
        Err(e) => s.error(e.to_string()),
    }
}

fn pick_jack(s: &mut Studio, jack: Jack) {
    if let Some(other) = s.grid.wire {
        if other == jack {
            s.grid.open(Dock::Board);
            return;
        }
        match (other, jack) {
            (Jack::Send(_), Jack::Send(_)) => {}
            (Jack::Send(id), target) | (target, Jack::Send(id)) => {
                return route(s, target, Some(id));
            }
            _ => {}
        }
    }
    s.grid.open(Dock::Board);
    s.grid.wire = Some(jack);
}

fn c(rgb: u32) -> Color {
    Color::srgb(rgb)
}

fn tint(unit: Unit) -> u32 {
    use Unit::*;
    match unit {
        Osc { .. } | Noise { .. } | Resonate { .. } => JADE,
        Control { .. }
        | Lfo { .. }
        | Envelope { .. }
        | Steps { .. }
        | Hold { .. }
        | Constant { .. } => LILAC,
        _ => PEACH,
    }
}

fn label(value: impl Into<String>, size: f32, weight: f32, rgb: u32) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight))
        .color(c(rgb))
        .truncate()
}

fn paragraph(value: impl Into<String>) -> El {
    text(value.into())
        .font(TextStyle::new(13., 470.))
        .color(c(DIM))
        .wrap()
}

fn click(
    key: impl Into<String>,
    name: impl Into<String>,
    action: impl Fn(&mut Studio) + 'static,
) -> El {
    let key: String = key.into();
    let name: String = name.into();
    row()
        .key(key)
        .label(name)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .keyboard_focus_only()
        .hover(c(TEXT).alpha(0.065))
        .press(c(TEXT).alpha(0.12))
        .focus_border(c(TEXT))
        .on_press(move |s: &mut Studio| action(s))
}

fn button(
    key: impl Into<String>,
    name: impl Into<String>,
    primary: bool,
    action: impl Fn(&mut Studio) + 'static,
) -> El {
    let name: String = name.into();
    click(key, name.clone(), action)
        .center()
        .px(12.)
        .h(32.)
        .radius(6.)
        .fill(c(if primary { PEACH } else { RAISED }))
        .child(label(name, 13., 620., if primary { INK } else { TEXT }))
}

fn chevron(back: bool) -> El {
    let points = if back {
        [[7., 1.], [3., 5.], [7., 9.]]
    } else {
        [[1., 3.], [5., 7.], [9., 3.]]
    };
    canvas(Shape::new().stroke(points.to_vec(), 1.6, c(DIM))).size(10., 10.)
}

fn header(s: &Studio, graph: &Graph, w: f32, active: bool) -> El {
    let small = w < 790.;
    let back = click("grid.back", "Back to sound", |s| {
        s.grid.open(Dock::Board);
        s.close_grid();
    })
    .items_center()
    .gap(6.)
    .h(32.)
    .px(9.)
    .radius(6.)
    .fill(c(RAISED))
    .child(chevron(true))
    .child(label("Sound", 13., 580., TEXT));
    let mut presets = click("grid.presets", "Choose a Grid instrument", |s| {
        let dock = if s.grid.dock == Dock::Presets {
            Dock::Board
        } else {
            Dock::Presets
        };
        s.grid.open(dock);
    })
    .items_center()
    .gap(10.)
    .px(10.)
    .radius(6.)
    .h(32.)
    .max_w(if small { 145. } else { 238. })
    .fill(c(RAISED))
    .child(label(&graph.name, 14., 600., TEXT))
    .child(chevron(false));
    if (!active && w >= 840.) || in_take(s) {
        presets = label(&graph.name, 14., 600., JADE);
        presets = presets.max_w(if small { 140. } else { 230. });
    }
    let mut bar = row()
        .size(w, 52.)
        .px(if small { 9. } else { 16. })
        .items_center()
        .gap(10.)
        .fill(c(SURFACE))
        .border_sides([0., 0., 1., 0.], c(LINE))
        .child(back)
        .child(el().size(1., 21.).fill(c(LINE)))
        .child(label("Grid", 16., 650., TEXT))
        .child(presets);
    if !small && let Some(t) = s.track() {
        bar = bar.child(label(format!("on {}", t.name), 13., 500., DIM).max_w((w - 685.).max(85.)));
    }
    bar = bar.child(el().grow(1.));
    if active {
        let add = click("grid.add", "Add module", |s| {
            let dock = if s.grid.dock == Dock::Add {
                Dock::Board
            } else {
                Dock::Add
            };
            s.grid.open(dock);
        })
        .fill(c(RAISED))
        .h(32.)
        .px(10.)
        .radius(6.)
        .items_center()
        .gap(7.)
        .child(
            canvas(
                Shape::new()
                    .line([1., 6.], [11., 6.], 1.6, LineCap::Round, c(TEXT))
                    .line([6., 1.], [6., 11.], 1.6, LineCap::Round, c(TEXT)),
            )
            .size(12., 12.),
        )
        .child(label(if small { "Add" } else { "Module" }, 13., 600., TEXT));
        let play = click("grid.play", "Play middle C", |s| s.audition(60))
            .fill(c(PEACH))
            .h(32.)
            .px(12.)
            .radius(6.)
            .items_center()
            .gap(7.)
            .child(
                canvas(Shape::new().fill(vec![[1., 0.], [10., 5.5], [1., 11.]], c(INK)))
                    .size(11., 11.),
            )
            .child(label(if small { "C4" } else { "Play C4" }, 13., 650., INK));
        if s.session.variation().is_none() {
            let twist = click("grid.twist", "Try a patch twist", |s| {
                let dock = if s.grid.dock == Dock::Twist {
                    Dock::Board
                } else {
                    Dock::Twist
                };
                s.grid.open(dock);
            })
            .items_center()
            .gap(6.)
            .px(10.)
            .h(32.)
            .radius(6.)
            .fill(c(LILAC).alpha(0.11))
            .help("Build a new route as take B, without replacing your sound");
            let twist = if small {
                twist
            } else {
                let line = |dir: f32| {
                    (0..19)
                        .map(|i| {
                            let x = i as f32;
                            [x, 7. + dir * 4.5 * (std::f32::consts::PI * x / 18.).cos()]
                        })
                        .collect::<Vec<_>>()
                };
                twist.child(
                    canvas(Shape::new().stroke(line(1.), 1.6, c(LILAC)).stroke(
                        line(-1.),
                        1.6,
                        c(LILAC),
                    ))
                    .size(18., 14.),
                )
            };
            bar = bar.child(twist.child(label("Twist", 13., 600., LILAC)));
        }
        if in_take(s) {
            bar = bar.child(label("Keep B to edit", 12., 600., LILAC));
        } else {
            bar = bar.child(add);
        }
        bar.child(play)
    } else {
        if s.session.variation().is_none() {
            bar = bar.child(
                button(
                    "grid.try",
                    if small { "Try B" } else { "Try as take B" },
                    false,
                    |s| {
                        let (name, g) = &factory()[s.grid.preset];
                        propose(s, g.clone(), format!("Try {name}"));
                    },
                )
                .help("Compare with the current sound before keeping or discarding"),
            );
        }
        if in_take(s) {
            return bar.child(label("Keep B to edit", 12., 600., LILAC));
        }
        bar.child(button(
            "grid.install",
            format!("Use {}", graph.name),
            true,
            |s| install(s, s.grid.preset),
        ))
    }
}

pub fn view(s: &Studio, size: [f32; 2]) -> El {
    let [w, h] = size;
    let Some(track) = s.track() else {
        return col()
            .size(w, h)
            .center()
            .gap(12.)
            .fill(c(BASE))
            .child(label("Choose a track to open Grid", 15., 600., TEXT))
            .child(button("grid.back", "Back to sound", false, |s| {
                s.close_grid()
            }));
    };
    let patch = &track.patch;
    if patch.graph.is_none() && in_take(s) {
        return col()
            .size(w, h)
            .center()
            .gap(12.)
            .fill(c(BASE))
            .child(label("Take B uses no Grid on this track", 16., 620., TEXT))
            .child(button("grid.back", "Back to sound", false, |s| {
                s.close_grid()
            }));
    }
    let graph = patch
        .graph
        .as_deref()
        .unwrap_or(&factory()[s.grid.preset].1);
    let active = patch.graph.is_some();
    let dock = if !active {
        Dock::Presets
    } else if in_take(s) {
        Dock::Inspect
    } else {
        s.grid.dock
    };
    let controls = Controls {
        morph: patch.morph,
        motion: patch.motion,
        tone: patch.tone,
        resonance: patch.resonance,
        width: patch.width,
    };
    let narrow = w < 840.;
    let dock_w = (w * 0.233).clamp(256., 324.);
    let area = (h - 52.).max(1.);
    let board_w = if narrow { w } else { w - dock_w };
    let mut body =
        row()
            .size(w, area)
            .child(board::view(s, graph, [board_w, area], controls, active));
    if !narrow || s.grid.dock != Dock::Board {
        let panel = inspector::view(s, graph, [dock_w, area], dock, active, narrow);
        body = body.child(if narrow {
            panel.absolute(w - dock_w, 0.)
        } else {
            panel
        });
    }
    col()
        .size(w, h)
        .fill(c(BASE))
        .clip_rounded(0.)
        .instant_changes()
        .key("grid.editor")
        .on_key(|s: &mut Studio, key, _| {
            if key.key == Key::Escape && (s.grid.wire.is_some() || s.grid.dock != Dock::Board) {
                s.grid.open(Dock::Board);
                true
            } else {
                false
            }
        })
        .child(header(s, graph, w, active))
        .child(body)
}
