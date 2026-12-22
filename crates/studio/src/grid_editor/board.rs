use super::*;
use cadence_grid::{Channel, Effect, LaneMode, Performance, Program, VoiceState, Wave, pulse_hit};
use rune::{Path, Phase};
use std::rc::Rc;

pub(super) struct Scope {
    graph: Graph,
    controls: Controls,
    traces: Vec<(Id, Vec<f32>)>,
}

impl Scope {
    fn capture(graph: &Graph, controls: Controls) -> Self {
        let mut traces = vec![];
        if graph.has_inputs()
            && let Ok(mut fx) = Effect::compile(graph, 48000.)
        {
            traces = fx
                .signals()
                .map(|(id, _)| (id, Vec::with_capacity(96)))
                .collect();
            for i in 0..704 {
                let t = i as f32 / 48000.;
                let note = |freq| {
                    let phase: f32 = std::f32::consts::TAU * freq * t;
                    0.25 * phase.sin() + 0.1 * (phase * 5.).sin()
                };
                fx.tick([note(261.63), note(392.)], 0.25 + 2. * t as f64, controls);
                if i >= 320 && i % 4 == 0 {
                    for ((_, trace), (_, value)) in traces.iter_mut().zip(fx.signals()) {
                        trace.push(value);
                    }
                }
            }
        } else if let Ok(p) = Program::compile(graph, 48000.) {
            let mut v = VoiceState::new(&p, 60., 0.85, 109);
            traces = v
                .signals(&p)
                .map(|(id, _)| (id, Vec::with_capacity(96)))
                .collect();
            for i in 0..704 {
                let beat = i as f64 / 24000.;
                v.tick_at(
                    &p,
                    true,
                    1.,
                    controls,
                    &Performance {
                        song: beat,
                        note: beat,
                        bar: beat / 4.,
                        ..Default::default()
                    },
                );
                if i >= 320 && i % 4 == 0 {
                    for ((_, trace), (_, value)) in traces.iter_mut().zip(v.signals(&p)) {
                        trace.push(value);
                    }
                }
            }
        }
        Self {
            graph: graph.clone(),
            controls,
            traces,
        }
    }

    fn get(&self, id: Id) -> Option<&[f32]> {
        self.traces
            .iter()
            .find(|t| t.0 == id)
            .map(|t| t.1.as_slice())
    }
}

#[derive(Clone, Copy)]
struct Card {
    id: Id,
    x: f32,
    y: f32,
}

struct Layout {
    size: [f32; 2],
    card: [f32; 2],
    cards: Vec<Card>,
    ports: Rc<Vec<(Jack, [f32; 2])>>,
    out: [f32; 2],
}

impl Layout {
    fn new(g: &Graph, [w, h]: [f32; 2]) -> Self {
        let mut depth = vec![0; g.nodes.len()];
        let edges: Vec<_> = g
            .nodes
            .iter()
            .enumerate()
            .flat_map(|(to, n)| {
                n.unit.ports().into_iter().filter_map(move |p| {
                    let id = p.source?;
                    Some((g.nodes.iter().position(|n| n.id == id)?, to))
                })
            })
            .collect();
        for _ in &g.nodes {
            let mut changed = false;
            for &(from, to) in &edges {
                if depth[from] <= depth[to] {
                    depth[from] = depth[to] + 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let columns = depth.iter().copied().max().unwrap_or(0) + 1;
        let mut lanes = vec![vec![]; columns];
        for (i, d) in depth.iter().enumerate() {
            let parked = !edges.iter().any(|&(from, to)| from == i || to == i)
                && g.left != g.nodes[i].id
                && g.right != Some(g.nodes[i].id);
            lanes[if parked { 0 } else { columns - 1 - d }].push(i);
        }
        let mut ranks = vec![0.; depth.len()];
        for lane in &mut lanes {
            let center = |i: usize| {
                if let Unit::Input { channel } = g.nodes[i].unit {
                    return if channel == Channel::Left { -1. } else { 2. };
                }
                let (sum, count) = edges
                    .iter()
                    .filter(|e| e.1 == i)
                    .fold((0., 0.), |(sum, n), e| (sum + ranks[e.0], n + 1.));
                if count == 0. { 0.5 } else { sum / count }
            };
            lane.sort_by(|a, b| f32::total_cmp(&center(*a), &center(*b)));
            for (j, &i) in lane.iter().enumerate() {
                ranks[i] = (j as f32 + 0.5) / lane.len() as f32;
            }
        }
        let rows = lanes.iter().map(Vec::len).max().unwrap_or(1) as f32;
        let columns = columns as f32;
        let out_w = if w < 650. { 42. } else { 58. };
        let min_w = 2. * 16. + out_w + columns * 113.;
        let min_h = 24. + rows * 76. - 14.;
        let size = [w.max(min_w), h.max(min_h)];
        let pitch_x = ((size[0] - 32. - out_w) / columns).min(225.);
        let pitch_y = ((size[1] - 14.) / rows).min(157.);
        let cw = (pitch_x * 0.72).clamp(85., 154.);
        let ch = (pitch_y * 0.75).clamp(62., 105.);
        let left = (size[0] - columns * pitch_x - out_w) * 0.5;
        let mut cards = vec![];
        let mut ports = vec![];
        for (col, lane) in lanes.iter().enumerate() {
            for (row, &i) in lane.iter().enumerate() {
                let node = g.nodes[i];
                let x = (left + col as f32 * pitch_x).round();
                let middle = (size[1] * 0.5
                    + (row as f32 - (lane.len() - 1) as f32 * 0.5) * pitch_y)
                    .round();
                cards.push(Card {
                    id: node.id,
                    x,
                    y: middle - ch * 0.5,
                });
                ports.push((Jack::Send(node.id), [x + cw, middle]));
                let inputs = node.unit.ports();
                for (j, p) in inputs.iter().enumerate() {
                    let y = middle
                        + (j as f32 - (inputs.len() - 1) as f32 * 0.5) * (ch * 0.29).min(22.);
                    ports.push((Jack::Input(node.id, p.name), [x, y]));
                }
            }
        }
        let out = [left + columns * pitch_x, out_w];
        ports.push((Jack::Left, [out[0], size[1] * 0.5 - 15.]));
        ports.push((Jack::Right, [out[0], size[1] * 0.5 + 15.]));
        Self {
            size,
            card: [cw, ch],
            cards,
            ports: Rc::new(ports),
            out,
        }
    }

    fn point(&self, jack: Jack) -> [f32; 2] {
        self.ports
            .iter()
            .find(|p| p.0 == jack)
            .map(|p| p.1)
            .unwrap_or_default()
    }

    fn bypass(&self, [x, y]: [f32; 2], [u, v]: [f32; 2]) -> Option<f32> {
        let [w, h] = self.card;
        if u - x < w {
            return None;
        }
        let obstacles = self.cards.iter().filter(|p| p.x > x && p.x + w < u);
        let middle = (y + v) * 0.5;
        let clear = |line: f32| {
            obstacles
                .clone()
                .all(|p| line < p.y - 5. || line > p.y + h + 5.)
        };
        std::iter::once(middle)
            .chain(obstacles.clone().flat_map(|p| [p.y - 9., p.y + h + 9.]))
            .filter(|&line| clear(line))
            .min_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs()))
    }
}

fn cable(
    shape: Shape,
    [x, y]: [f32; 2],
    [u, v]: [f32; 2],
    bypass: Option<f32>,
    color: Color,
    thick: bool,
) -> Shape {
    let bend = ((u - x).abs() * 0.52).clamp(18., 170.);
    let path = Path::new().move_to([x, y]);
    let path = if let Some(mid) = bypass {
        path.cubic_to([x + 21., y], [x + 9., mid], [x + 34., mid])
            .line_to([u - 34., mid])
            .cubic_to([u - 9., mid], [u - 21., v], [u, v])
    } else {
        path.cubic_to([x + bend, y], [u - bend, v], [u, v])
    };
    shape
        .stroke_path(&path, 6., LineCap::Round, Color::BLACK.alpha(0.37))
        .stroke_path(&path, if thick { 2.8 } else { 2. }, LineCap::Round, color)
}

fn backdrop(
    layout: &Layout,
    graph: &Graph,
    selected: Id,
    wire: Option<Jack>,
    tail: Option<[f32; 2]>,
) -> El {
    let [w, h] = layout.size;
    let mut shape = Shape::new();
    let dot = c(0x38383f);
    for i in 0..(w / 22.).floor() as usize {
        for j in 0..(h / 22.).floor() as usize {
            let (x, y) = ((i as f32 + 0.5) * 22., (j as f32 + 0.5) * 22.);
            shape = shape.line([x, y], [x + 0.15, y], 1.55, LineCap::Round, dot);
        }
    }
    for &(target, point) in layout.ports.iter() {
        if matches!(target, Jack::Send(_)) {
            continue;
        }
        let Some(id) = target.source(graph) else {
            continue;
        };
        let Some(node) = graph.node(id) else { continue };
        let direct = id == selected || matches!(target, Jack::Input(owner,_) if owner == selected);
        let alpha = if wire.is_some() {
            0.35
        } else if direct {
            1.
        } else {
            0.78
        };
        let start = layout.point(Jack::Send(id));
        shape = cable(
            shape,
            start,
            point,
            layout.bypass(start, point),
            c(tint(node.unit)).alpha(alpha),
            direct,
        );
    }
    if let (Some(start), Some(tail)) = (wire, tail) {
        let (from, to) = if matches!(start, Jack::Send(_)) {
            (layout.point(start), tail)
        } else {
            (tail, layout.point(start))
        };
        shape = cable(shape, from, to, None, c(TEXT), true);
    }
    canvas(shape).size(w, h).absolute(0., 0.)
}

fn wave(trace: Option<&[f32]>, unit: Unit, w: f32, h: f32) -> El {
    use Unit::*;
    let color = c(tint(unit));
    let baseline = h * 0.5;
    let line = match unit {
        Envelope {
            attack,
            decay,
            sustain,
            release,
            ..
        } => {
            let total = (attack + decay + release).max(0.01);
            let peak = (0.08 + attack * 0.56 / total) * w;
            let knee = peak + (0.08 + decay * 0.56 / total) * w;
            let hold = h - 2. - sustain * (h - 4.);
            vec![
                [0., h - 2.],
                [peak, 2.],
                [(knee + peak) * 0.5, hold * 0.81],
                [knee, hold],
                [knee + 0.28 * w, hold],
                [w, h - 2.],
            ]
        }
        Phase { offset, .. } => (0..72)
            .map(|i| {
                let p = i as f32 / 71.;
                [p * w, h - 2. - (h - 4.) * (p * 2. + offset).fract()]
            })
            .collect(),
        Pulse {
            steps,
            hits,
            rotate,
            width,
            ..
        } => (0..steps)
            .flat_map(|i| {
                let x = i as f32 * w / steps as f32;
                let y = if pulse_hit(i, steps, hits, rotate) {
                    2.
                } else {
                    h - 2.
                };
                let end = x + width * w / steps as f32;
                [
                    [x, h - 2.],
                    [x, y],
                    [end, y],
                    [end, h - 2.],
                    [(i + 1) as f32 * w / steps as f32, h - 2.],
                ]
            })
            .collect(),
        Steps { values, .. } | Lane { values, .. } => {
            let (length, slide) = match unit {
                Lane { length, mode, .. } => (length as usize, mode == LaneMode::Slide),
                _ => (8, false),
            };
            let values = &values[..length];
            let max = values.iter().copied().map(f32::abs).fold(1_f32, f32::max);
            let y = |v: f32| baseline - v / max * (baseline - 2.);
            values
                .iter()
                .copied()
                .enumerate()
                .flat_map(|(i, v)| {
                    let next = if slide { values[(i + 1) % length] } else { v };
                    [
                        [i as f32 * w / length as f32, y(v)],
                        [(i + 1) as f32 * w / length as f32, y(next)],
                    ]
                })
                .collect()
        }
        Lfo { wave, offset, .. } | Beat { wave, offset, .. } => (0..72)
            .map(|i| {
                let p = i as f32 / 71.;
                let phase = (p * 1.5 + offset).fract();
                let v = match wave {
                    Wave::Sine => (std::f32::consts::TAU * phase).sin(),
                    Wave::Saw => 2. * phase - 1.,
                    Wave::Triangle => 1. - 4. * (phase - 0.5).abs(),
                    Wave::Pulse => {
                        if phase < 0.5 {
                            1.
                        } else {
                            -1.
                        }
                    }
                };
                [w * p, baseline - (baseline - 2.) * v]
            })
            .collect(),
        _ => {
            let samples = trace.unwrap_or(&[0., 0.]);
            let floor = if matches!(
                unit,
                Control { .. } | Constant { .. } | Scale { .. } | Multiply { .. }
            ) {
                1.
            } else {
                0.2
            };
            let peak = samples.iter().copied().map(f32::abs).fold(floor, f32::max);
            samples
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    [
                        w * i as f32 / (samples.len() - 1) as f32,
                        baseline - *v / peak * (baseline - 2.),
                    ]
                })
                .collect()
        }
    };
    let mut fill = line.clone();
    fill.extend([[w, h], [0., h]]);
    let shape = rune::Shape::new()
        .line(
            [0., baseline],
            [w, baseline],
            1.,
            LineCap::Butt,
            color.alpha(0.16),
        )
        .fill(fill, color.alpha(0.085))
        .stroke(line, 1.55, color);
    canvas(shape).size(w, h)
}

fn detail(unit: Unit, mini: bool, value: f32) -> String {
    use Unit::*;
    match unit {
        Input { .. } => "Track audio".into(),
        Beat { beats: 1., .. } => "1 beat".into(),
        Beat { beats, .. } => format!("{beats:.2} beats"),
        Phase {
            sync, cycles, span, ..
        } => format!("{}  {cycles}:{span}", sync.name()),
        Pulse {
            hits,
            steps,
            rotate,
            ..
        } => format!("{hits}/{steps}  +{rotate}"),
        Lane { mode, length, .. } => format!("{length} · {}", mode.name()),
        Follower { attack, .. } => format!("{:.1} ms", attack * 1000.),
        Osc { wave, ratio, .. } => {
            let name = if mini && wave == Wave::Triangle {
                "Tri"
            } else {
                wave.name()
            };
            format!("{name}  ×{ratio:.2}")
        }
        Noise { color } => color.name().into(),
        Envelope { decay, .. } => format!("{:.0} ms", decay * 1000.),
        Control { source } if !mini => format!("{}  {value:.2}", source.name()),
        Control { source } => source.name().into(),
        Lfo { hz, .. } | Steps { hz, .. } => format!("{hz:.2} Hz"),
        Constant { value } => format!("{value:+.2}"),
        Scale { gain, bias, .. } => format!("×{gain:.2} {bias:+.2}"),
        Filter { hz, .. } => format!("{hz:.0} Hz"),
        Shape { mode, drive, .. } => format!("{}  ×{drive:.1}", mode.name()),
        Resonate { ratio, .. } => format!("×{ratio:.3}"),
        Slew { seconds, .. } => format!("{:.1} ms", seconds * 1000.),
        Mix { balance, .. } => format!("{:.0}% B", 100. * balance),
        Hold { .. } => "On rise".into(),
        Add { a, b } => format!("{a} + {b}"),
        Multiply { a, b } => format!("{a} × {b}"),
    }
}

fn rhythm_strip(graph: &Graph, selected: Id, w: f32, h: f32) -> Option<El> {
    if !graph
        .nodes
        .iter()
        .any(|n| matches!(n.unit, Unit::Phase { .. }))
    {
        return None;
    }
    let mut list = row().px(10.).h(h).gap(5.).items_center();
    if w > 650. {
        list = list.child(label("Rhythm", 12., 600., DIM).px(5.));
    }
    for &Node { id, unit } in &graph.nodes {
        let caption = match unit {
            Unit::Phase { sync, .. } => sync.name(),
            Unit::Lane { .. } | Unit::Pulse { .. } => title(unit),
            Unit::Control { source } => source.name(),
            _ => continue,
        };
        let active = selected == id;
        let color = tint(unit);
        list = list.child(
            click(
                format!("grid.jump.{id}"),
                format!("Inspect {caption} {id}"),
                move |s| s.grid.select(id),
            )
            .h((h - 4.).min(26.))
            .px(8.)
            .radius(5.)
            .items_center()
            .gap(5.)
            .help(patch::hint(unit, false))
            .fill(if active {
                c(color).alpha(0.16)
            } else {
                c(RAISED)
            })
            .child(label(format!("{id:02}"), 11., 600., color))
            .child(label(caption, 12., 570., if active { color } else { TEXT })),
        );
    }
    Some(row().size(w, h).fill(c(SURFACE)).scroll_xy().child(list))
}

fn module(
    node: Node,
    card: Card,
    size: [f32; 2],
    selected: bool,
    active: bool,
    scope: &Scope,
) -> El {
    let [w, h] = size;
    let id = card.id;
    let trace = scope.get(id);
    let name = title(node.unit);
    let color = tint(node.unit);
    let mini = w < 110.;
    let pad = if mini { 9. } else { 12. };
    let mut top = row().items_center().w_full().gap(5.).child(label(
        name,
        if mini { 11.5 } else { 13. },
        650.,
        TEXT,
    ));
    if !mini {
        top = top
            .child(el().grow(1.))
            .child(label(format!("{id:02}"), 11., 580., color));
    }
    let subtitle = if let Some(trace) = trace {
        detail(node.unit, mini, trace[0])
    } else {
        "Unwired".into()
    };
    let base = if active {
        click(
            format!("grid.node.{id}"),
            format!("Edit {id} {name}"),
            move |s| {
                if !in_take(s)
                    && let Some(target @ (Jack::Input(_, _) | Jack::Right | Jack::Left)) =
                        s.grid.wire
                {
                    route(s, target, Some(id));
                } else {
                    s.grid.select(id);
                }
            },
        )
        .help(patch::hint(node.unit, scope.graph.has_inputs()))
    } else {
        row()
    };
    base.absolute(card.x, card.y)
        .size(w, h)
        .radius(8.)
        .fill(c(if selected { 0x303037 } else { 0x24242a }))
        .border(
            if selected { 1.6 } else { 1. },
            if selected { c(color) } else { c(0x46464f) },
        )
        .hover_border(c(color))
        .child(
            col()
                .size(w, h)
                .px(pad)
                .py(7.)
                .justify_between()
                .child(top)
                .child(wave(
                    trace,
                    node.unit,
                    w - pad * 2.,
                    (h - 46.).clamp(14., 39.),
                ))
                .child(label(
                    subtitle,
                    if mini { 11. } else { 12. },
                    500.,
                    if trace.is_some() { DIM } else { PEACH },
                )),
        )
}

fn jack_view(
    graph: &Graph,
    layout: &Layout,
    index: usize,
    armed: Option<Jack>,
    active: bool,
) -> El {
    let ports = layout.ports.clone();
    let (jack, [x, y]) = ports[index];
    let source = jack.source(graph);
    let valid = armed.is_some_and(|start| match (jack, start) {
        (Jack::Send(_), Jack::Send(_)) => false,
        (Jack::Send(id), to) | (to, Jack::Send(id)) => connect(graph, to, Some(id)).is_ok(),
        _ => false,
    });
    let name = jack.label();
    let color = if armed == Some(jack) || valid {
        c(TEXT)
    } else if let Some(n) = source.and_then(|id| graph.node(id)) {
        c(tint(n.unit))
    } else {
        c(0x898990)
    };
    let ring = el()
        .size(12., 12.)
        .radius(6.)
        .fill(c(BASE))
        .border(2., color)
        .center()
        .child(
            el().size(4., 4.)
                .radius(2.)
                .fill(if source.is_some() || valid {
                    color
                } else {
                    Color::TRANSPARENT
                }),
        );
    let base = row()
        .absolute(x - 9., y - 9.)
        .size(18., 18.)
        .radius(9.)
        .center()
        .child(ring);
    if !active {
        return base;
    }
    base.key(format!("grid.jack.{}", jack.key()))
        .label(format!("Wire {name}"))
        .help(name)
        .role("button")
        .focusable(true)
        .keyboard_focus_only()
        .focus_border(c(TEXT))
        .cursor(Cursor::Pointer)
        .hover(c(TEXT).alpha(0.28))
        .fill(if valid {
            c(TEXT).alpha(0.19)
        } else {
            Color::TRANSPARENT
        })
        .on_key(move |s: &mut Studio, k, _| {
            if k.key == Key::Enter {
                pick_jack(s, jack);
                true
            } else {
                false
            }
        })
        .on_drag(move |s: &mut Studio, d, _| {
            if !valid_drag(s, d) {
                s.grid.cancel_wire();
                return;
            }
            let point = [x - 9. + d.x, y - 9. + d.y];
            match d.phase {
                Phase::Down => {}
                Phase::Move if d.dx.abs() + d.dy.abs() > 4. => {
                    s.grid.wire = Some(jack);
                    s.grid.tail = Some(point);
                }
                Phase::Move => {}
                Phase::Up if s.grid.tail.is_none() && d.dx.abs() + d.dy.abs() <= 4. => {
                    pick_jack(s, jack)
                }
                Phase::Up => {
                    s.grid.open(Dock::Board);
                    let nearest = ports
                        .iter()
                        .filter_map(|&(to, p)| {
                            let distance = (point[0] - p[0]).hypot(point[1] - p[1]);
                            let opposite =
                                matches!(to, Jack::Send(_)) != matches!(jack, Jack::Send(_));
                            (opposite && distance <= 20.).then_some((to, distance))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if let Some((to, _)) = nearest {
                        s.grid.wire = Some(jack);
                        pick_jack(s, to);
                    }
                }
            }
        })
}

pub(super) fn view(
    s: &Studio,
    graph: &Graph,
    [w, h]: [f32; 2],
    controls: Controls,
    active: bool,
) -> El {
    let footer = if h < 300. { 27. } else { 40. };
    let area = h - footer;
    let layout = Layout::new(graph, [w, area]);
    let [bw, bh] = layout.size;
    let selected = s.grid.selected(graph).id;
    let mut cache = s.grid.scope.borrow_mut();
    if cache
        .as_ref()
        .is_none_or(|p| p.graph != *graph || p.controls != controls)
    {
        *cache = Some(Scope::capture(graph, controls));
    }
    let scope = cache.as_ref().unwrap();
    let before = if active && in_take(s) {
        original(s)
    } else {
        None
    };
    let editable = active && !in_take(s);
    let wire = s.grid.wire.filter(|_| editable);
    let mut board = el().size(bw, bh).fill(c(BASE)).child(backdrop(
        &layout,
        graph,
        selected,
        wire,
        s.grid.tail.filter(|_| editable),
    ));
    for &card in &layout.cards {
        let node = *graph.node(card.id).unwrap();
        let mut tile = module(
            node,
            card,
            layout.card,
            active && card.id == selected,
            active,
            scope,
        );
        if let Some(change) = before.and_then(|g| delta(g, &node)) {
            tile = tile.outline(1.5, 2., c(LILAC));
            if layout.card[1] > 80. {
                tile = tile.child(
                    row()
                        .h(17.)
                        .px(7.)
                        .absolute(9., -10.)
                        .radius(4.)
                        .fill(c(LILAC))
                        .items_center()
                        .child(label(change, 11., 620., INK)),
                );
            }
        }
        board = board.child(tile);
    }
    let [out_x, out_w] = layout.out;
    let output = if editable {
        click("grid.output", "Edit stereo output", |s| {
            s.grid.open(Dock::Output)
        })
    } else {
        row()
    };
    board = board
        .child(
            output
                .absolute(out_x, bh * 0.5 - 33.)
                .size(out_w, 66.)
                .radius(8.)
                .fill(c(RAISED))
                .border(1., c(0x505058))
                .center()
                .child(
                    col()
                        .items_center()
                        .gap(15.)
                        .child(label("L", 12., 650., TEXT))
                        .child(label("R", 12., 650., TEXT)),
                ),
        )
        .child(
            row()
                .w(out_w)
                .justify_center()
                .absolute(out_x, bh * 0.5 - 55.)
                .child(label(
                    if graph.right.is_some() { "Out" } else { "Mono" },
                    12.,
                    600.,
                    DIM,
                )),
        );
    for i in 0..layout.ports.len() {
        board = board.child(jack_view(graph, &layout, i, wire, editable));
    }
    let tip = if in_take(s) {
        "Take B  ·  Compare with A, then keep or discard".into()
    } else if !active && s.grid.effect {
        "Preview  ·  Try on this track without replacing the instrument".into()
    } else if !active {
        format!("Preview  ·  Load {} to play and edit", graph.name)
    } else if let Some(jack) = wire {
        format!("{}  ·  Choose a bright jack to connect", jack.label())
    } else if s.grid.effect && w >= 680. {
        "Track audio → Grid FX → Inserts  ·  Drag jacks to wire".into()
    } else if w < 680. {
        "Tap a module to edit  ·  Drag a jack to wire".into()
    } else {
        "Select a module to edit  ·  Drag between jacks to wire".into()
    };
    let mut strip = row()
        .size(w, footer)
        .items_center()
        .px(15.)
        .gap(12.)
        .fill(c(SURFACE))
        .child(label(
            tip,
            12.,
            500.,
            if wire.is_some() { TEXT } else { DIM },
        ))
        .child(el().grow(1.));
    if wire.is_some() {
        strip = strip.child(
            click("grid.unwire", "Cancel wiring", |s| s.grid.open(Dock::Board))
                .center()
                .px(5.)
                .h(23.)
                .child(label("Cancel", 12., 600., PEACH)),
        );
    } else if w > 600. {
        strip = strip.child(label(
            format!(
                "{} probe   ·   {} modules",
                if s.grid.effect { "Stereo" } else { "C4" },
                graph.nodes.len()
            ),
            12.,
            550.,
            DIM,
        ));
    }
    if editable
        && wire.is_none()
        && let Some(shortcuts) = rhythm_strip(graph, selected, w, footer)
    {
        strip = shortcuts;
    }
    col()
        .size(w, h)
        .child(
            col()
                .key("grid.viewport")
                .size(w, area)
                .scroll_xy()
                .child(board),
        )
        .child(strip)
}
