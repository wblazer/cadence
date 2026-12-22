use super::*;
use cadence_core::Param;
use cadence_grid::{
    Channel, FilterMode, LaneMode, MAX_NODES, NoiseColor, PhaseSync, ShapeMode, Source, Wave,
};
use rune::Phase;
mod rhythm;

struct Parameter<'a> {
    name: &'static str,
    value: &'a mut f32,
    min: f32,
    max: f32,
    home: f32,
}

impl Parameter<'_> {
    fn fraction(&self) -> f32 {
        let v = *self.value;
        if self.min > 0. && self.max / self.min > 80. {
            (v / self.min).ln() / (self.max / self.min).ln()
        } else if self.min == -64. {
            0.5 + 0.5 * (v / self.max).cbrt()
        } else if self.min == 0. && self.max > 10. {
            (v / self.max).cbrt()
        } else {
            (v - self.min) / (self.max - self.min)
        }
    }

    fn at(&self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        let v = if self.min > 0. && self.max / self.min > 80. {
            self.min * (self.max / self.min).powf(t)
        } else if self.min == -64. {
            self.max * (2. * t - 1.).powi(3)
        } else if self.min == 0. && self.max > 10. {
            self.max * t.powi(3)
        } else {
            self.min + (self.max - self.min) * t
        };
        if self.name.starts_with("Step ") && self.max > 1. {
            v.round()
        } else {
            v.clamp(self.min, self.max)
        }
    }

    fn display(&self) -> String {
        let v = *self.value;
        match self.name {
            "Attack" | "Decay" | "Release" | "Glide" if v < 1. => format!("{:.1} ms", v * 1000.),
            "Attack" | "Decay" | "Release" | "Glide" => format!("{v:.2} s"),
            "Rate" | "Cutoff" => format!("{v:.2} Hz"),
            "Cycle" if v == 1. => "1 beat".into(),
            "Cycle" => format!("{v:.3} beats"),
            "Ratio" | "Drive" => format!("×{v:.3}"),
            "Detune" => format!("{v:+.1} ct"),
            "Width" | "Balance" | "Resonance" | "Sustain" => format!("{:.0}%", 100. * v),
            "Phase depth" | "Start" => format!("{v:.3} cyc"),
            "Sweep" => format!("{v:+.2} oct"),
            name if name.starts_with("Step ") && v.fract() == 0. => format!("{v:+.0}"),
            _ => format!("{v:.3}"),
        }
    }
}

fn step_range(s: &Studio, id: Id) -> Option<bool> {
    s.grid
        .step_range
        .filter(|&(track, node, _)| track == s.selection.track && node == id)
        .map(|(_, _, levels)| levels)
}

fn parameters(unit: &mut Unit, levels: Option<bool>) -> Vec<Parameter<'_>> {
    use Unit::*;
    let mut fields = vec![];
    let mut add = |name, value, min, max, home| {
        fields.push(Parameter {
            name,
            value,
            min,
            max,
            home,
        })
    };
    match unit {
        Beat { beats, offset, .. } => {
            add("Cycle", beats, 0.0625, 64., 1.);
            add("Start", offset, 0., 1., 0.);
        }
        Phase { offset, .. } => add("Start", offset, 0., 1., 0.),
        Pulse { width, .. } => add("Width", width, 0.05, 0.95, 0.5),
        Follower {
            attack, release, ..
        } => {
            add("Attack", attack, 0.0001, 2., 0.003);
            add("Release", release, 0.0001, 5., 0.25);
        }
        Input { .. } => {}
        Osc {
            wave,
            ratio,
            detune,
            index,
            width,
            phase,
            ..
        } => {
            add("Ratio", ratio, 0.0625, 32., 1.);
            add("Detune", detune, -100., 100., 0.);
            if phase.is_some() {
                add("Phase depth", index, -4., 4., 0.25);
            }
            if *wave == Wave::Pulse {
                add("Width", width, 0.05, 0.95, 0.5);
            }
        }
        Envelope {
            attack,
            decay,
            sustain,
            release,
            ..
        } => {
            add("Attack", attack, 0., 20., 0.003);
            add("Decay", decay, 0., 20., 0.25);
            add("Sustain", sustain, 0., 1., 0.);
            add("Release", release, 0., 20., 0.25);
        }
        Lfo { hz, offset, .. } => {
            add("Rate", hz, 0.01, 200., 1.);
            add("Start", offset, 0., 1., 0.);
        }
        Steps { .. } | Lane { .. } => {
            let values = match unit {
                Steps { hz, values } => {
                    add("Rate", hz, 0.01, 200., 5.);
                    &mut values[..]
                }
                Lane { length, values, .. } => &mut values[..*length as usize],
                _ => unreachable!(),
            };
            let levels = levels.unwrap_or_else(|| values.iter().all(|v| (0.0..=1.0).contains(v)));
            let (min, max) = if levels { (0., 1.) } else { (-48., 48.) };
            let names = [
                "Step 1", "Step 2", "Step 3", "Step 4", "Step 5", "Step 6", "Step 7", "Step 8",
            ];
            for (name, value) in names.into_iter().zip(values) {
                add(name, value, min, max, 0.);
            }
        }
        Scale { gain, bias, .. } => {
            add("Gain", gain, -64., 64., 1.);
            add("Bias", bias, -64., 64., 0.);
        }
        Mix {
            balance,
            depth,
            modulation,
            ..
        } => {
            add("Balance", balance, 0., 1., 0.5);
            if modulation.is_some() {
                add("Depth", depth, -2., 2., 1.);
            }
        }
        Filter {
            hz,
            resonance,
            cutoff,
            octaves,
            ..
        } => {
            add("Cutoff", hz, 10., 24000., 1600.);
            add("Resonance", resonance, 0., 1., 0.25);
            if cutoff.is_some() {
                add("Sweep", octaves, -10., 10., 2.);
            }
        }
        Shape { drive, .. } => add("Drive", drive, 0.1, 16., 2.),
        Resonate { ratio, decay, .. } => {
            add("Ratio", ratio, 0.0625, 32., 1.);
            add("Decay", decay, 0.005, 12., 0.5);
        }
        Slew { seconds, .. } => add("Glide", seconds, 0.00001, 10., 0.002),
        Constant { value } => add("Value", value, -64., 64., 1.),
        Noise { .. } | Control { .. } | Add { .. } | Multiply { .. } | Hold { .. } => {}
    }
    fields
}

fn set_parameter(s: &mut Studio, id: Id, index: usize, fraction: Option<f32>, preview: bool) {
    let Some(mut g) = current(s).cloned() else {
        return;
    };
    let Some(n) = g.nodes.iter_mut().find(|n| n.id == id) else {
        return;
    };
    if let Unit::Control { source } = n.unit {
        let Some((param, home)) = patch_control(source) else {
            return;
        };
        let Some(track) = s.track() else {
            return;
        };
        if track
            .automation
            .iter()
            .any(|a| a.param == param && !a.points.is_empty())
        {
            return;
        }
        let mut patch = PatchUpdate::default();
        let value = Some(fraction.unwrap_or(home).clamp(0., 1.));
        match param {
            Param::Morph => patch.morph = value,
            Param::Tone => patch.tone = value,
            Param::Resonance => patch.resonance = value,
            Param::Motion => patch.motion = value,
            Param::Width => patch.width = value,
            _ => return,
        }
        let edit = Edit::Patch {
            track: track.id,
            patch,
        };
        if preview {
            s.trial(&[edit]);
        } else {
            s.edit(format!("Set {}", param.name()), vec![edit]);
        }
        return;
    }
    let mut params = parameters(&mut n.unit, step_range(s, id));
    let Some(p) = params.get_mut(index) else {
        return;
    };
    let name = p.name;
    *p.value = fraction.map_or(p.home, |t| p.at(t));
    if preview {
        if s.grid.effect {
            patch_edit(s, s.grid.update(Some(g)), "", true);
        } else {
            s.preview_graph(Some(g));
        }
    } else {
        set_graph(s, Some(g), &format!("Set {name}"));
    }
}

fn patch_control(source: Source) -> Option<(Param, f32)> {
    match source {
        Source::Morph => Some((Param::Morph, 0.3)),
        Source::Motion => Some((Param::Motion, 0.15)),
        Source::Resonance => Some((Param::Resonance, 0.12)),
        Source::Tone => Some((Param::Tone, 0.65)),
        Source::Width => Some((Param::Width, 0.35)),
        _ => None,
    }
}

fn step_bar(w: f32, value: f32, t: f32, levels: bool) -> El {
    let y = (1. - t) * 100.;
    let origin = if levels { 100. } else { 50. };
    let caption = if levels {
        if value > 1. {
            ">100".into()
        } else if value < 0. {
            "<0".into()
        } else {
            format!("{:.0}", value * 100.)
        }
    } else {
        format!("{value:.0}")
    };
    let color = if value >= 0. { LILAC } else { JADE };
    col()
        .size(w, 132.)
        .items_center()
        .gap(6.)
        .child(
            el().size(w, 110.)
                .radius(5.)
                .fill(c(RAISED))
                .child(
                    el().absolute(0., origin + 4.5)
                        .size(w, 1.)
                        .fill(c(0x53535b)),
                )
                .child(
                    el().absolute(4., 5. + y.min(origin))
                        .size(w - 8., (y - origin).abs())
                        .fill(c(color).alpha(0.4)),
                )
                .child(
                    el().absolute(3., y + 3.)
                        .size(w - 6., 4.)
                        .radius(2.)
                        .fill(c(color)),
                ),
        )
        .child(label(caption, 11., 560., color))
}

fn slider(node: Node, index: usize, p: &Parameter<'_>, w: f32) -> El {
    let id = node.id;
    let t = p.fraction().clamp(0., 1.);
    let accent = tint(node.unit);
    let display = p.display();
    let width = w - 14.;
    let x = width * t;
    let origin = if p.min < 0. { width * 0.5 } else { 0. };
    let key = format!(
        "grid.param.{id}.{}",
        p.name.to_lowercase().replace(' ', "_")
    );
    let steps = p.name.starts_with("Step ");
    let levels = steps && p.max == 1.;
    let name = p.name;
    let body = if steps {
        step_bar(w, *p.value, t, levels).cursor(Cursor::ResizeNs)
    } else {
        col()
            .cursor(Cursor::ResizeEw)
            .size(w, 45.)
            .px(2.)
            .justify_center()
            .child(
                row()
                    .items_center()
                    .justify_between()
                    .child(label(p.name, 13., 530., TEXT))
                    .child(label(&display, 12., 600., accent)),
            )
            .child(
                el().size(width + 10., 19.)
                    .child(
                        el().absolute(5., 8.)
                            .size(width, 4.)
                            .radius(2.)
                            .fill(c(0x48484f)),
                    )
                    .child(
                        el().absolute(5. + origin.min(x), 8.)
                            .size((x - origin).abs(), 4.)
                            .radius(2.)
                            .fill(c(accent)),
                    )
                    .child(
                        el().absolute(x, 4.)
                            .size(11., 12.)
                            .radius(4.)
                            .fill(c(TEXT))
                            .border(1., c(BASE)),
                    ),
            )
    };
    body.key(key)
        .label(format!("{} {}", title(node.unit), p.name))
        .role("slider")
        .a11y_value(&display)
        .help("Drag to change · Double-click to reset · Arrow keys for fine steps")
        .focusable(true)
        .keyboard_focus_only()
        .focus_border(c(TEXT))
        .radius(5.)
        .hover(c(TEXT).alpha(0.04))
        .on_drag(move |s: &mut Studio, d, _| {
            if !valid_drag(s, d) {
                s.cancel_preview();
                return;
            }
            if d.phase == Phase::Up {
                s.end_trial(&format!("Set {name}"), d);
                return;
            }
            let position = if steps {
                1. - (d.y - 5.) / 100.
            } else {
                (d.x - 7.) / (d.w - 14.).max(1.)
            };
            let value = (d.clicks < 2).then_some(position);
            set_parameter(s, id, index, value, true);
        })
        .on_key(move |s: &mut Studio, k, _| {
            let step = if levels {
                0.01
            } else if steps {
                1. / 96.
            } else if k.mods.shift {
                0.05
            } else {
                0.002
            };
            let pos = match k.key {
                Key::Up | Key::Right => t + step,
                Key::Down | Key::Left => t - step,
                Key::Home => 0.,
                Key::End => 1.,
                _ => return false,
            };
            set_parameter(s, id, index, Some(pos), false);
            true
        })
}

fn choices(unit: Unit) -> Vec<(&'static str, Unit)> {
    use Unit::*;
    macro_rules! options {
        ($ty:ident, $variant:ident, $field:ident) => {
            $ty::ALL
                .iter()
                .map(|&value| {
                    let mut new = unit;
                    if let $variant { $field, .. } = &mut new {
                        *$field = value;
                    }
                    (value.name(), new)
                })
                .collect()
        };
    }
    match unit {
        Input { .. } => options!(Channel, Input, channel),
        Phase { .. } => options!(PhaseSync, Phase, sync),
        Lane { .. } => options!(LaneMode, Lane, mode),
        Beat { .. } => options!(Wave, Beat, wave),
        Osc { .. } => options!(Wave, Osc, wave),
        Noise { .. } => options!(NoiseColor, Noise, color),
        Control { .. } => options!(Source, Control, source),
        Lfo { .. } => options!(Wave, Lfo, wave),
        Filter { .. } => options!(FilterMode, Filter, mode),
        Shape { .. } => options!(ShapeMode, Shape, mode),
        _ => vec![],
    }
}

fn options(node: Node, w: f32, effect: bool) -> El {
    let id = node.id;
    let mut choices = choices(node.unit);
    if effect {
        choices.retain(
            |(_, u)| !matches!(u, Unit::Control { source } if patch_control(*source).is_none()),
        );
    } else if matches!(node.unit, Unit::Control { .. }) {
        choices.sort_by_key(|(_, u)| {
            !matches!(
                u,
                Unit::Control {
                    source: Source::Pressure
                        | Source::Wheel
                        | Source::Bend
                        | Source::Brightness
                        | Source::Expression
                }
            )
        });
    }
    let mut list = col().gap(4.);
    for line in choices.chunks(2) {
        let mut r = row().gap(4.);
        for &(name, unit) in line {
            let active = unit == node.unit;
            let color = if active { tint(unit) } else { DIM };
            let button = click(format!("grid.choice.{id}.{name}"), name, move |s| {
                let Some(mut g) = current(s).cloned() else {
                    return;
                };
                let Some(n) = g.nodes.iter_mut().find(|n| n.id == id) else {
                    return;
                };
                n.unit = unit;
                set_graph(s, Some(g), &format!("Choose {name}"));
            })
            .size((w - 4.) * 0.5, 29.)
            .center()
            .radius(5.)
            .fill(if active {
                c(color).alpha(0.13)
            } else {
                c(RAISED)
            })
            .border(
                1.,
                if active {
                    c(color).alpha(0.48)
                } else {
                    Color::TRANSPARENT
                },
            )
            .child(label(name, 12., 600., color));
            r = r.child(button);
        }
        list = list.child(r);
    }
    list
}

fn pin(graph: &Graph, jack: Jack, name: impl Into<String>) -> El {
    let source = jack.source(graph).and_then(|id| graph.node(id));
    let text = source
        .map(|n| format!("{}  {}", n.id, title(n.unit)))
        .unwrap_or_else(|| match jack {
            Jack::Right => "Follow L".into(),
            Jack::Input(_, "gate") => "Note gate".into(),
            _ => "Connect".into(),
        });
    let color = source.map(|n| tint(n.unit)).unwrap_or(DIM);
    click(
        format!("grid.pin.{}", jack.key()),
        format!("Change {}", jack.label()),
        move |s| s.grid.open(Dock::Source(jack)),
    )
    .h(32.)
    .px(8.)
    .items_center()
    .gap(6.)
    .radius(5.)
    .fill(c(RAISED))
    .child(el().size(7., 7.).radius(4.).fill(c(color)))
    .child(label(name, 12., 550., DIM))
    .child(el().grow(1.))
    .child(label(text, 12., 570., color))
    .child(chevron(false))
}

fn section(value: &str) -> El {
    row()
        .items_center()
        .gap(9.)
        .h(25.)
        .child(label(value, 12., 600., DIM))
        .child(el().grow(1.).h(1.).fill(c(LINE)))
}

fn port_name(name: &str) -> String {
    let mut name = if name == "modulation" { "mod" } else { name }.to_owned();
    name[..1].make_ascii_uppercase();
    name
}

fn output_list(graph: &Graph, id: Id) -> Option<String> {
    let list = patch::consumers(graph, id)
        .iter()
        .map(|j| j.label())
        .collect::<Vec<_>>();
    (!list.is_empty()).then(|| list.join("   /   "))
}

fn compare_row(name: &str, old: Option<String>, new: String, color: u32) -> El {
    let mut r = row()
        .items_center()
        .gap(6.)
        .child(label(name, 13., 500., DIM))
        .child(el().grow(1.));
    if let Some(old) = old.filter(|v| *v != new) {
        r = r.child(label(format!("{old} →"), 12., 500., DIM));
    }
    r.child(label(new, 13., 590., color))
}

fn take_summary(s: &Studio, graph: &Graph, mut node: Node) -> El {
    let before = original(s);
    let status = before.map_or(
        if s.grid.effect {
            "New effect"
        } else {
            "New instrument"
        },
        |g| delta(g, &node).unwrap_or("Same settings as A"),
    );
    let id = node.id;
    let unit = node.unit;
    let color = tint(unit);
    let mut pane = col()
        .key(format!("grid.take.summary.{id}"))
        .gap(10.)
        .child(label(format!("Take B  ·  {status}"), 13., 620., LILAC))
        .child(paragraph(patch::hint(unit, s.grid.effect)))
        .child(section("Settings"));
    let mut old = before
        .and_then(|g| g.node(id))
        .map(|n| n.unit)
        .filter(|u| std::mem::discriminant(u) == std::mem::discriminant(&unit));
    let mode = |u| {
        choices(u)
            .into_iter()
            .find(|(_, other)| *other == u)
            .map(|(n, _)| n.to_owned())
    };
    let fields = parameters(&mut node.unit, None);
    if let Some(value) = mode(unit) {
        pane = pane.child(compare_row("Mode", old.and_then(mode), value, color));
    } else if fields.is_empty() {
        pane = pane.child(paragraph("Controlled by its inputs."));
    }
    pane = rhythm::compare(pane, unit, old);
    let prior = old
        .as_mut()
        .map(|u| parameters(u, None))
        .unwrap_or_default();
    for p in fields {
        let prev = prior
            .iter()
            .find(|q| q.name == p.name)
            .map(Parameter::display);
        pane = pane.child(compare_row(p.name, prev, p.display(), color));
    }
    let ports = unit.ports();
    if !ports.is_empty() {
        pane = pane.child(section("Inputs"));
        for p in ports {
            let source = p.source.and_then(|src| graph.node(src));
            let value = source.map_or_else(
                || {
                    if p.name == "gate" {
                        "Note gate".into()
                    } else {
                        "None".into()
                    }
                },
                |n| format!("{:02}  {}", n.id, title(n.unit)),
            );
            let prev = before
                .and_then(|g| Jack::Input(id, p.name).source(g))
                .filter(|src| Some(*src) != p.source)
                .map(|src| format!("{src:02}"));
            pane = pane.child(compare_row(
                &port_name(p.name),
                prev,
                value,
                source.map_or(DIM, |n| tint(n.unit)),
            ));
        }
    }
    pane.child(section("Output")).child(paragraph(
        output_list(graph, id).unwrap_or_else(|| "Unwired".into()),
    ))
}

fn tempo(id: Id, bpm: f32) -> El {
    let mut buttons = row().gap(4.);
    for (name, speed) in [("Beat", 1.), ("1/8", 2.), ("1/16", 4.)] {
        let value = speed * bpm / 60.;
        buttons = buttons.child(
            click(
                format!("grid.rate.{id}.{speed}"),
                format!("Set rate to {name}"),
                move |s| {
                    let Some(mut g) = current(s).cloned() else {
                        return;
                    };
                    let Some(n) = g.nodes.iter_mut().find(|n| n.id == id) else {
                        return;
                    };
                    if let Unit::Steps { hz, .. } | Unit::Lfo { hz, .. } = &mut n.unit {
                        *hz = value;
                        set_graph(s, Some(g), "Match rate to tempo");
                    }
                },
            )
            .grow(1.)
            .h(28.)
            .center()
            .radius(5.)
            .fill(c(RAISED))
            .help(format!("Set {value:.3} Hz from the current tempo"))
            .child(label(name, 12., 600., TEXT)),
        );
    }
    col()
        .gap(4.)
        .child(section(&format!("Fixed Hz from {bpm:.0} BPM")))
        .child(buttons)
}

fn inspect(s: &Studio, graph: &Graph, mut node: Node, w: f32) -> El {
    let id = node.id;
    let mut pane = col()
        .gap(8.)
        .child(paragraph(patch::hint(node.unit, s.grid.effect)));
    if !choices(node.unit).is_empty() {
        pane = pane.child(options(node, w, s.grid.effect));
    }
    pane = rhythm::controls(pane, node, w);
    let copy = node;
    let mut fields = parameters(&mut node.unit, step_range(s, id));
    if let Unit::Beat { beats, .. } = copy.unit {
        let mut buttons = row().gap(4.);
        for (name, value) in [("½", 0.5), ("1", 1.), ("2", 2.), ("4", 4.), ("8", 8.)] {
            let selected = value == beats;
            buttons = buttons.child(
                click(
                    format!("grid.beat.{id}.{value}"),
                    format!("{value} beats per cycle"),
                    move |s| {
                        let Some(mut g) = current(s).cloned() else {
                            return;
                        };
                        if let Some(Node {
                            unit: Unit::Beat { beats, .. },
                            ..
                        }) = g.nodes.iter_mut().find(|n| n.id == id)
                        {
                            *beats = value;
                            set_graph(s, Some(g), "Set synced cycle");
                        }
                    },
                )
                .h(29.)
                .grow(1.)
                .center()
                .radius(5.)
                .fill(if selected {
                    c(LILAC).alpha(0.16)
                } else {
                    c(RAISED)
                })
                .child(label(name, 13., 590., if selected { LILAC } else { TEXT })),
            );
        }
        pane = pane
            .child(section(&format!(
                "Locked to {:.0} BPM",
                s.project().bpm_at(s.song_beat())
            )))
            .child(buttons)
            .child(slider(copy, 0, &fields[0], w))
            .child(slider(copy, 1, &fields[1], w));
    } else if matches!(
        copy.unit,
        Unit::Lfo { .. } | Unit::Steps { .. } | Unit::Lane { .. }
    ) {
        let start = usize::from(!matches!(copy.unit, Unit::Lane { .. }));
        if start == 1 {
            pane = pane
                .child(slider(copy, 0, &fields[0], w))
                .child(tempo(id, s.project().bpm_at(s.song_beat()) as f32));
        }
        if let Unit::Steps { .. } | Unit::Lane { .. } = copy.unit {
            let mut bank = row().gap(4.);
            let cell = (w + 4.) / (fields.len() - start) as f32 - 4.;
            for (i, p) in fields.iter().enumerate().skip(start) {
                bank = bank.child(slider(copy, i, p, cell));
            }
            let levels = fields[start].max == 1.;
            let range = click("grid.step_range", "Switch step editing range", move |s| {
                s.grid.step_range = Some((s.selection.track, id, !levels));
            })
            .h(26.)
            .items_center()
            .gap(6.)
            .px(7.)
            .fill(c(RAISED))
            .radius(5.)
            .help("Switch drawing range without changing the sound")
            .child(label(
                if levels { "Use ±48" } else { "Use 0–1" },
                12.,
                570.,
                TEXT,
            ));
            pane = pane
                .child(
                    row()
                        .items_center()
                        .child(label(
                            if levels { "Levels · %" } else { "Semitones" },
                            12.,
                            600.,
                            DIM,
                        ))
                        .child(el().grow(1.))
                        .child(range),
                )
                .child(bank);
            if start == 1 && !s.grid.effect && graph.nodes.len() < MAX_NODES {
                pane = pane.child(button("grid.sync", "Follow song · 16ths", false, move |s| {
                    let Some(graph) = current(s) else { return };
                    match patch::sync_steps(graph,id) {
                        Ok(g) => set_graph(s,Some(g),"Sync steps to song"),
                        Err(e) => s.error(e.to_string()),
                    }
                }).help("Keep these values and cables. Replace Steps with Lane and a two-beat Phase."));
            }
        } else {
            pane = pane.child(slider(copy, 1, &fields[1], w));
        }
    } else if let Unit::Control { source } = copy.unit
        && let Some((param, home)) = patch_control(source)
        && let Some(track) = s.track()
    {
        let mut value = track.base(param);
        if track
            .automation
            .iter()
            .any(|a| a.param == param && !a.points.is_empty())
        {
            pane = pane.child(paragraph(format!(
                "{} is automated on this track.",
                param.name()
            )));
        } else {
            let p = Parameter {
                name: param.name(),
                value: &mut value,
                min: 0.,
                max: 1.,
                home,
            };
            pane = pane
                .child(section("Track control"))
                .child(slider(copy, 0, &p, w));
        }
    } else {
        for (i, p) in fields.iter_mut().enumerate() {
            if p.name == "Bias" && s.grid.effect {
                let mut check = graph.clone();
                if let Some(Node {
                    unit: Unit::Scale { bias, .. },
                    ..
                }) = check.nodes.iter_mut().find(|n| n.id == id)
                {
                    *bias = 1.;
                }
                if check.validate_effect().is_err() {
                    pane = pane.child(paragraph("Bias stays at zero on the audio path. Use it on a modulation cable instead."));
                    continue;
                }
            }
            pane = pane.child(slider(copy, i, p, w));
        }
    }
    let ports = copy.unit.ports();
    if !ports.is_empty() {
        pane = pane.child(section("Inputs"));
        for port in &ports {
            pane = pane.child(pin(graph, Jack::Input(id, port.name), port_name(port.name)));
        }
    }
    pane = pane.child(section("Output"));
    if let Some(list) = output_list(graph, id) {
        pane = pane.child(paragraph(list));
    } else {
        pane = pane
            .child(paragraph("Unwired. Connect the right jack to a lit input.").color(c(PEACH)));
    }
    pane = pane.child(button("grid.route", "Connect output", false, move |s| {
        s.grid.open(Dock::Board);
        s.grid.wire = Some(Jack::Send(id));
    }));
    if !s.grid.effect || connect(graph, Jack::Left, Some(id)).is_ok() {
        pane = pane.child(
            row()
                .gap(6.)
                .child(
                    button("grid.left", "Set L", false, move |s| {
                        route(s, Jack::Left, Some(id))
                    })
                    .grow(1.),
                )
                .child(
                    button("grid.right", "Set R", false, move |s| {
                        route(s, Jack::Right, Some(id))
                    })
                    .grow(1.),
                ),
        );
    } else {
        pane = pane.child(paragraph(
            "Modulation only. Send this to a control input or a multiplier.",
        ));
    }
    if graph.nodes.len() > 1 {
        let name = if ports.iter().any(|p| !p.optional) {
            "Remove & bypass"
        } else if patch::remove(graph, id).is_err() {
            return pane.child(paragraph("Rewire its outputs before removing this source."));
        } else {
            "Remove module"
        };
        pane = pane.child(button("grid.remove", name, false, move |s| {
            let Some(g) = current(s) else { return };
            match patch::remove(g, id) {
                Ok(g) => {
                    s.grid.selected = Some(g.left);
                    s.grid.open(Dock::Board);
                    set_graph(s, Some(g), "Remove module");
                }
                Err(error) => s.error(error.to_string()),
            }
        }));
    }
    pane
}

fn sources(graph: &Graph, jack: Jack) -> El {
    let mut pane = col()
        .gap(6.)
        .child(paragraph("Only sources that avoid feedback are shown."));
    if connect(graph, jack, None).is_ok() {
        let text = match jack {
            Jack::Right => "Follow left",
            Jack::Input(_, "gate") => "Use note gate",
            _ => "Disconnect",
        };
        pane = pane.child(button("grid.disconnect", text, false, move |s| {
            route(s, jack, None)
        }));
    }
    for n in &graph.nodes {
        let id = n.id;
        if connect(graph, jack, Some(id)).is_err() {
            continue;
        }
        let name = format!("{id:02}   {}", title(n.unit));
        let color = tint(n.unit);
        pane = pane.child(
            click(format!("grid.source.{id}"), &name, move |s| {
                route(s, jack, Some(id))
            })
            .h(33.)
            .items_center()
            .gap(8.)
            .radius(5.)
            .px(10.)
            .fill(c(RAISED))
            .border(
                1.,
                if jack.source(graph) == Some(id) {
                    c(color)
                } else {
                    Color::TRANSPARENT
                },
            )
            .child(el().size(7., 7.).radius(4.).fill(c(color)))
            .child(label(name, 13., 550., TEXT)),
        );
    }
    pane
}

fn palette(after: Id, full: bool, effect: bool) -> El {
    let mut pane = col().gap(6.);
    if full {
        return pane.child(paragraph("All 32 slots are in use. Remove a module first."));
    }
    let mut units = patch::palette(after);
    if effect {
        units.extend([
            Unit::Beat {
                wave: Wave::Sine,
                beats: 2.,
                offset: 0.,
            },
            Unit::Input {
                channel: Channel::Left,
            },
            Unit::Input {
                channel: Channel::Right,
            },
        ]);
        units.sort_by_key(|unit| match unit {
            Unit::Beat { .. } | Unit::Follower { .. } | Unit::Input { .. } => 0,
            _ if patch::splice(*unit, true) => 1,
            _ => 2,
        });
    } else {
        units.retain(|u| !matches!(u, Unit::Control { .. }));
        units.insert(
            0,
            Unit::Control {
                source: Source::Wheel,
            },
        );
        units.splice(0..0, patch::rhythm(after));
    }
    let mut group = None;
    for unit in units {
        let splice = patch::splice(unit, effect);
        let rhythm = matches!(
            unit,
            Unit::Phase { .. }
                | Unit::Lane { .. }
                | Unit::Pulse { .. }
                | Unit::Control {
                    source: Source::Wheel
                }
        );
        if group != Some((splice, rhythm)) {
            pane = pane.child(if rhythm {
                section(&format!("Rhythm · Lane/Pulse ← {after:02}"))
            } else if splice {
                section(&format!("Insert after {after:02}"))
            } else {
                section("Add a source, then wire it")
            });
            group = Some((splice, rhythm));
        }
        let name = title(unit);
        let item = click(
            format!("grid.add.{name}"),
            format!("Add {name}"),
            move |s| {
                let Some(graph) = current(s) else { return };
                match patch::add(graph, after, unit) {
                    Ok((graph, id)) => {
                        s.grid.select(id);
                        set_graph(s, Some(graph), &format!("Add {name}"));
                        if !splice && current(s).is_some_and(|g| g.node(id).is_some()) {
                            s.grid.open(Dock::Board);
                            s.grid.wire = Some(Jack::Send(id));
                        }
                    }
                    Err(e) => s.error(e.to_string()),
                }
            },
        )
        .h(31.)
        .items_center()
        .gap(9.)
        .radius(5.)
        .fill(c(RAISED))
        .px(10.)
        .help(patch::hint(unit, effect))
        .child(el().size(7., 7.).radius(4.).fill(c(tint(unit))))
        .child(label(name, 13., 560., TEXT))
        .child(el().grow(1.))
        .child(label("+", 16., 500., DIM));
        pane = pane.child(item);
    }
    pane
}

fn presets(graph: &Graph, active: bool, effect: bool) -> El {
    let descriptions: &[&str] = if effect {
        &[
            "Twin filters · Four-beat sweep",
            "Louder notes open the filter",
            "Stereo sway · Two beats",
            "Wire your own from L and R",
        ]
    } else {
        &[
            "Glass keys · Morph adds shimmer",
            "Reed pulse · A slow crossfade",
            "Folded bass · Motion adds bite",
            "Noise striking three tuned bells",
            "Eight steps · Hold a note",
            "Bell run · Wheel adds hits",
            "Key triplets · Press for fills",
        ]
    };
    let mut pane = col().gap(9.);
    if effect {
        pane = pane.child(paragraph(if active {
            "Try a different effect as take B. Your instrument stays in place."
        } else {
            "Shape this track’s stereo audio before the inserts. Your instrument stays in place."
        }));
    }
    let mut entries = factory(effect).iter().enumerate().collect::<Vec<_>>();
    if !effect {
        entries.rotate_right(2);
        pane = pane.child(section("Beat sync · Hold a key"));
    }
    for (i, (name, g)) in entries {
        if !effect && i == 0 {
            pane = pane.child(section("Classic"));
        }
        let focus = graph == g;
        let color = [JADE, LILAC, PEACH, JADE, LILAC, 0xf6c773, JADE][i];
        let item = click(
            format!("grid.preset.{i}"),
            format!("Choose {name}"),
            move |s| {
                if effect && current(s).is_some() {
                    if focus {
                        s.grid.open(Dock::Board);
                    } else if s.session.variation().is_some() {
                        s.error("Keep or discard the current take before trying another effect");
                    } else {
                        propose(s, g.clone(), format!("Grid FX · {name}"));
                    }
                } else if current(s).is_some() {
                    install(s, i);
                } else {
                    s.grid.preset = i;
                    s.grid.open(Dock::Board);
                }
            },
        )
        .h(if effect { 61. } else { 55. })
        .radius(7.)
        .items_center()
        .px(12.)
        .gap(10.)
        .fill(if focus {
            c(color).alpha(0.08)
        } else {
            c(RAISED)
        })
        .border(1., if focus { c(color).alpha(0.78) } else { c(LINE) })
        .child(el().size(3., 30.).radius(2.).fill(c(color)))
        .child(
            col()
                .gap(3.)
                .grow(1.)
                .child(label(name, 14., 620., TEXT))
                .child(label(descriptions[i], 12., 490., DIM)),
        );
        pane = pane.child(item);
    }
    if active {
        pane = pane.child(button(
            "grid.clear",
            if effect {
                "Remove Grid effect"
            } else {
                "Return to original sound"
            },
            false,
            |s| {
                s.grid.open(Dock::Board);
                set_graph(s, None, "Remove Grid");
            },
        ));
    } else if !effect {
        pane = pane.child(paragraph(
            "Keep your notes and effects. Undo restores the original sound.",
        ));
    }
    pane
}

fn twists() -> El {
    use patch::Twist;
    let mut pane = col().gap(10.).child(paragraph(
        "Try a new route as take B. Keep it to edit each added module or discard it to go back.",
    ));
    for (kind, key, name, description, color) in [
        (
            Twist::Tide,
            "tide",
            "Tidal sweep",
            "An LFO moves twin filters in opposite directions.",
            JADE,
        ),
        (
            Twist::Chime,
            "chime",
            "Bell alloy",
            "Blend in a ring modulator tuned just above a fifth.",
            PEACH,
        ),
        (
            Twist::Skip,
            "skip",
            "Skipping stones",
            "A softened eight-step pulse at this song’s tempo.",
            LILAC,
        ),
    ] {
        let entry = click(
            format!("grid.twist.{key}"),
            format!("Try {name}"),
            move |s| {
                let Some(graph) = current(s) else { return };
                match kind.apply(graph, s.project().bpm_at(s.song_beat()) as f32) {
                    Ok(g) => propose(s, g, format!("Grid · {name}")),
                    Err(e) => s.error(e.to_string()),
                }
            },
        )
        .radius(7.)
        .fill(c(RAISED))
        .border(1., c(LINE))
        .hover_border(c(color))
        .px(12.)
        .py(12.)
        .child(
            col()
                .grow(1.)
                .gap(5.)
                .child(label(name, 14., 610., color))
                .child(paragraph(description)),
        );
        pane = pane.child(entry);
    }
    pane
}

pub(super) fn view(
    s: &Studio,
    graph: &Graph,
    [w, h]: [f32; 2],
    dock: Dock,
    active: bool,
    narrow: bool,
) -> El {
    let selected = s.grid.selected(graph);
    let (heading, content) = match dock {
        Dock::Presets => (
            if s.grid.effect {
                "Track effects"
            } else {
                "Starting points"
            }
            .into(),
            presets(graph, active, s.grid.effect),
        ),
        Dock::Twist => ("Twist the sound".into(), twists()),
        Dock::Add => (
            "Add a module".into(),
            palette(selected.id, graph.nodes.len() >= MAX_NODES, s.grid.effect),
        ),
        Dock::Source(jack) => (format!("Wire {}", jack.label()), sources(graph, jack)),
        Dock::Output => (
            "Stereo output".into(),
            col()
                .gap(8.)
                .child(paragraph(if s.grid.effect {
                    "Send the processed channels to the track’s inserts."
                } else {
                    "Feed the track's envelope, tone and effects."
                }))
                .child(pin(graph, Jack::Left, "Left"))
                .child(pin(graph, Jack::Right, "Right")),
        ),
        Dock::Board | Dock::Inspect => (
            format!("{}  ·  {:02}", title(selected.unit), selected.id),
            if in_take(s) {
                take_summary(s, graph, selected)
            } else {
                inspect(s, graph, selected, w - 32.)
            },
        ),
    };
    let mut head = row()
        .h(52.)
        .px(16.)
        .items_center()
        .gap(8.)
        .child(label(heading, 16., 650., TEXT))
        .child(el().grow(1.));
    if narrow || (active && !matches!(dock, Dock::Board | Dock::Inspect)) {
        head = head.child(
            click("grid.dismiss", "Close panel", |s| s.grid.open(Dock::Board))
                .size(28., 28.)
                .center()
                .radius(5.)
                .fill(c(RAISED))
                .child(label("×", 18., 490., TEXT)),
        );
    }
    col()
        .size(w, h)
        .fill(c(SURFACE))
        .border_sides([0., 0., 0., 1.], c(LINE))
        .child(head)
        .child(
            col()
                .key(format!("grid.inspector.{dock:?}.{}", selected.id))
                .size(w, (h - 52.).max(1.))
                .px(16.)
                .scroll(Default::default())
                .child(content)
                .child(el().h(20.)),
        )
}
