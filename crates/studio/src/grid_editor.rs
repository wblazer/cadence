mod board;
mod inspector;
mod patch;
#[cfg(test)]
mod tests;

use crate::studio::Studio;
use cadence_core::{Command, Edit, Patch, PatchUpdate, Side};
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
    effect: bool,
    previous_wet: Option<(u64, f32)>,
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
    pub fn is_effect(&self) -> bool {
        self.effect
    }

    pub fn editing(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn cancel_wire(&mut self) {
        self.wire = None;
        self.tail = None;
    }

    pub fn show_effect(&mut self, effect: bool) {
        if self.effect != effect {
            *self = Self {
                effect,
                previous_wet: self.previous_wet,
                ..Self::default()
            };
        }
    }

    fn select(&mut self, id: Id) {
        self.step_range = None;
        self.selected = Some(id);
        self.open(Dock::Inspect);
    }

    fn open(&mut self, dock: Dock) {
        self.dock = dock;
        self.cancel_wire();
    }

    fn selected(&self, graph: &Graph) -> Node {
        self.selected
            .and_then(|id| graph.node(id))
            .or_else(|| {
                graph
                    .nodes
                    .iter()
                    .find(|n| matches!(n.unit, Unit::Phase { .. }))
            })
            .or_else(|| graph.node(graph.left))
            .copied()
            .unwrap_or(graph.nodes[0])
    }

    fn graph<'a>(&self, patch: &'a Patch) -> Option<&'a Graph> {
        if self.effect {
            patch.fx_graph.as_deref()
        } else {
            patch.graph.as_deref()
        }
    }

    fn update(&self, graph: Option<Graph>) -> PatchUpdate {
        if self.effect {
            PatchUpdate {
                clear_fx_graph: Some(graph.is_none()),
                fx_graph: graph,
                ..Default::default()
            }
        } else {
            PatchUpdate {
                clear_graph: Some(graph.is_none()),
                graph,
                ..Default::default()
            }
        }
    }
}

fn valid_drag(s: &mut Studio, d: &rune::Drag) -> bool {
    let target = (s.selection.track, s.session.revision());
    if d.phase == rune::Phase::Down {
        s.grid.gesture = Some(target);
    }
    let valid = !d.cancelled() && s.grid.gesture == Some(target);
    if !valid || d.phase == rune::Phase::Up {
        s.grid.gesture = None;
    }
    valid
}

fn factory(effect: bool) -> &'static [(String, Graph)] {
    static GRAPHS: OnceLock<Vec<(String, Graph)>> = OnceLock::new();
    static EFFECTS: OnceLock<Vec<(String, Graph)>> = OnceLock::new();
    if effect {
        EFFECTS.get_or_init(cadence_grid::effect_presets)
    } else {
        GRAPHS.get_or_init(cadence_grid::presets)
    }
}

fn current(s: &Studio) -> Option<&Graph> {
    s.grid.graph(&s.track()?.patch)
}

fn patch_edit(s: &mut Studio, patch: PatchUpdate, label: &str, preview: bool) {
    let Some(track) = s.selection.track else {
        return;
    };
    let edit = Edit::Patch { track, patch };
    if preview {
        s.trial(&[edit]);
    } else {
        s.cancel_preview();
        s.edit(label, vec![edit]);
    }
}

fn set_graph(s: &mut Studio, graph: Option<Graph>, label: &str) {
    if s.grid.effect {
        let reset = graph.is_none() || current(s).is_none();
        let mut patch = s.grid.update(graph);
        patch.fx_wet = reset.then_some(1.);
        patch_edit(s, patch, label, false);
    } else {
        s.set_graph(graph, label);
    }
}

fn install(s: &mut Studio, index: usize) {
    let (name, graph) = &factory(s.grid.effect)[index];
    s.grid.preset = index;
    s.grid.step_range = None;
    s.grid.selected = None;
    s.grid.open(Dock::Board);
    set_graph(s, Some(graph.clone()), &format!("Use {name}"));
}

fn in_take(s: &Studio) -> bool {
    s.session
        .variation()
        .is_some_and(|take| take.side == Side::B)
}

fn original(s: &Studio) -> Option<&Graph> {
    s.grid
        .graph(&s.session.original().track(s.selection.track?)?.patch)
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
    s.grid.selected = None;
    s.grid.open(Dock::Board);
    let mut patch = s.grid.update(Some(graph));
    if s.grid.effect && (current(s).is_none() || s.track().is_some_and(|t| t.patch.fx_wet == 0.)) {
        patch.fx_wet = Some(1.);
    }
    s.act(Command::Propose {
        label,
        edits: vec![Edit::Patch { track, patch }],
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
        Ok(g) => set_graph(s, Some(g), &format!("Route {}", to.label())),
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
        Osc { .. } | Noise { .. } | Resonate { .. } | Input { .. } => JADE,
        Beat { .. } | Follower { .. } => LILAC,
        Phase { .. } | Pulse { .. } | Lane { .. } => 0xf6c773,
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

fn mode_switch(effect: bool, small: bool) -> El {
    let mut buttons = row().h(32.).px(3.).py(3.).gap(2.).radius(7.).fill(c(BASE));
    for (fx, key, title, short_name) in [
        (false, "grid.instrument", "Instrument", "Inst"),
        (true, "grid.effect", "Effect", "FX"),
    ] {
        let color = if fx { LILAC } else { JADE };
        let selected = effect == fx;
        buttons = buttons.child(
            click(key, format!("{title} Grid"), move |s| {
                if s.grid.effect != fx {
                    s.cancel_preview();
                    s.grid.show_effect(fx);
                }
            })
            .center()
            .h(26.)
            .px(if small { 7. } else { 10. })
            .radius(5.)
            .fill(if selected {
                c(color).alpha(0.16)
            } else {
                Color::TRANSPARENT
            })
            .help(if fx {
                "Process both channels after the instrument"
            } else {
                "Design how each note sounds"
            })
            .child(label(
                if small { short_name } else { title },
                13.,
                610.,
                if selected { color } else { DIM },
            )),
        );
    }
    buttons
}

fn set_wet(s: &mut Studio, wet: f32, preview: bool) {
    if s.grid.effect && !in_take(s) && current(s).is_some() {
        patch_edit(
            s,
            PatchUpdate {
                fx_wet: Some(wet.clamp(0., 1.)),
                ..Default::default()
            },
            "Set Grid FX wet level",
            preview,
        );
    }
}

fn wet_control(s: &Studio, width: f32) -> El {
    let wet = s.track().map_or(1., |t| t.patch.fx_wet);
    let display = format!("{:.0}%", wet * 100.);
    if in_take(s) {
        return label(format!("Wet {display}"), 13., 610., LILAC);
    }
    let span = width - 12.;
    col()
        .size(width, 34.)
        .justify_center()
        .px(6.)
        .gap(4.)
        .key("grid.fx.wet")
        .label("Grid effect wet level")
        .role("slider")
        .a11y_value(&display)
        .cursor(Cursor::ResizeEw)
        .focusable(true)
        .keyboard_focus_only()
        .focus_border(c(TEXT))
        .radius(5.)
        .hover(c(TEXT).alpha(0.05))
        .help("Drag to blend the effect · 0% is dry · Double-click for fully wet")
        .child(
            row()
                .w(span)
                .justify_between()
                .child(label("Wet", 12., 570., DIM))
                .child(label(display, 12., 620., LILAC)),
        )
        .child(
            el().size(span, 10.)
                .child(
                    el().absolute(4., 3.)
                        .size(span - 8., 4.)
                        .radius(2.)
                        .fill(c(0x48484f)),
                )
                .child(
                    el().absolute(4., 3.)
                        .size((span - 8.) * wet, 4.)
                        .radius(2.)
                        .fill(c(LILAC)),
                )
                .child(
                    el().absolute(wet * (span - 8.), 0.)
                        .size(8., 10.)
                        .radius(3.)
                        .fill(c(TEXT)),
                ),
        )
        .on_drag(move |s: &mut Studio, d, _| {
            if !valid_drag(s, d) || !s.grid.effect || in_take(s) {
                s.cancel_preview();
            } else if d.phase == rune::Phase::Up {
                s.end_trial("Set Grid FX wet level", d);
            } else {
                set_wet(
                    s,
                    if d.clicks >= 2 {
                        1.
                    } else {
                        (d.x - 10.) / (span - 8.)
                    },
                    true,
                );
            }
        })
        .on_key(move |s: &mut Studio, k, _| {
            let next = match k.key {
                Key::Up | Key::Right => wet + 0.01,
                Key::Down | Key::Left => wet - 0.01,
                Key::Home => 0.,
                Key::End => 1.,
                _ => return false,
            };
            set_wet(s, next, false);
            true
        })
}

fn bypass(s: &Studio) -> El {
    let dry = s.track().is_some_and(|t| t.patch.fx_wet == 0.);
    button(
        "grid.fx.bypass",
        if dry { "Enable FX" } else { "Bypass" },
        false,
        |s| {
            let Some(track) = s.track() else { return };
            let id = track.id;
            let wet = track.patch.fx_wet;
            if wet == 0. {
                let previous = s
                    .grid
                    .previous_wet
                    .filter(|v| v.0 == id)
                    .map_or(1., |v| v.1);
                set_wet(s, previous, false);
            } else {
                s.grid.previous_wet = Some((id, wet));
                set_wet(s, 0., false);
            }
        },
    )
    .help("Compare the dry track without removing your wiring")
}

fn header(s: &Studio, graph: &Graph, w: f32, active: bool) -> El {
    let small = w < 790.;
    let tiny = w < 645.;
    let effect = s.grid.effect;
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
    .child(chevron(true));
    let back = if tiny {
        back
    } else {
        back.child(label("Sound", 13., 580., TEXT))
    };
    let mut presets = click(
        "grid.presets",
        if effect {
            "Choose a Grid effect"
        } else {
            "Choose a Grid instrument"
        },
        |s| {
            let dock = if s.grid.dock == Dock::Presets {
                Dock::Board
            } else {
                Dock::Presets
            };
            s.grid.open(dock);
        },
    )
    .items_center()
    .gap(10.)
    .px(10.)
    .radius(6.)
    .h(32.)
    .max_w(if tiny {
        97.
    } else if w < 1060. {
        144.
    } else {
        205.
    })
    .fill(c(RAISED))
    .child(label(
        if tiny && !active {
            "Sounds"
        } else {
            &graph.name
        },
        14.,
        600.,
        TEXT,
    ))
    .child(chevron(false));
    if (!active && w >= 840.) || in_take(s) {
        presets = label(&graph.name, 14., 600., JADE);
        presets = presets.max_w(if small { 119. } else { 197. });
    }
    let mut bar = row()
        .size(w, 52.)
        .px(if small { 9. } else { 16. })
        .items_center()
        .gap(if tiny { 5. } else { 9. })
        .fill(c(SURFACE))
        .border_sides([0., 0., 1., 0.], c(LINE))
        .child(back);
    if w >= 960. {
        bar = bar
            .child(el().size(1., 21.).fill(c(LINE)))
            .child(label("Grid", 16., 650., TEXT));
    }
    bar = bar.child(mode_switch(effect, small)).child(presets);
    if w >= 1070.
        && let Some(t) = s.track()
    {
        bar =
            bar.child(label(format!("on {}", t.name), 13., 500., DIM).max_w((w - 1000.).max(65.)));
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
        let rhythmic = graph
            .nodes
            .iter()
            .any(|n| matches!(n.unit, Unit::Phase { .. }));
        let play = click("grid.play", "Play middle C", move |s| {
            if rhythmic && let Some(track) = s.selection.track {
                s.act(Command::Preview {
                    track,
                    pitch: 60,
                    velocity: None,
                    seconds: Some(2.5),
                });
            } else {
                s.audition(60);
            }
        })
        .help(if rhythmic {
            "Hear the pattern · C4 for 2.5 seconds"
        } else {
            "Play middle C"
        })
        .fill(c(PEACH))
        .h(32.)
        .px(12.)
        .radius(6.)
        .items_center()
        .gap(7.)
        .child(
            canvas(Shape::new().fill(vec![[1., 0.], [10., 5.5], [1., 11.]], c(INK))).size(11., 11.),
        )
        .child(label(if small { "C4" } else { "Play C4" }, 13., 650., INK));
        if effect {
            if w >= 910. && !in_take(s) {
                bar = bar.child(bypass(s));
            }
            bar = bar.child(wet_control(s, if small { 89. } else { 124. }));
        } else if s.session.variation().is_none() {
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
                        let (name, g) = &factory(s.grid.effect)[s.grid.preset];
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
            if tiny {
                "Use".into()
            } else {
                format!("Use {}", graph.name)
            },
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
    let installed = s.grid.graph(patch);
    if installed.is_none() && in_take(s) {
        return col()
            .size(w, h)
            .center()
            .gap(12.)
            .fill(c(BASE))
            .child(mode_switch(s.grid.effect, w < 790.))
            .child(label(
                if s.grid.effect {
                    "Take B has no Grid effect on this track"
                } else {
                    "Take B has no Grid instrument on this track"
                },
                16.,
                620.,
                TEXT,
            ))
            .child(button("grid.back", "Back to sound", false, |s| {
                s.close_grid()
            }));
    }
    let graph = installed.unwrap_or(&factory(s.grid.effect)[s.grid.preset].1);
    let active = installed.is_some();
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
