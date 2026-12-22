use super::{
    Modal,
    controls::{Control, EffectField, knob},
    icons::*,
    sound::Pick,
    style::*,
};
use crate::Studio;
use cadence_core::*;
use rune::{Color, Cursor, El, Phase, ScrollSpec, Shape, canvas, col, el, row};
use std::f32::consts::TAU;

fn title(kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::BellEq => "Bell EQ",
        EffectKind::LowCut => "Low cut",
        EffectKind::AutoPan => "Auto pan",
        other => other.name(),
    }
}

fn description(kind: EffectKind) -> &'static str {
    use EffectKind::*;
    match kind {
        Drive => "Add harmonics and asymmetry",
        Filter => "Sweep from low to high pass",
        Chorus => "Widen with shifting delays",
        Delay => "Bounce repeats across the stereo field",
        Reverb => "Place the sound in a room",
        Compressor => "Even out the dynamics",
        BellEq => "Lift or cut a band of frequencies",
        LowCut => "Remove rumble and low end",
        Tape => "Soften transients and add wow",
        Pump => "Beat-synced ducking without a sidechain",
        AutoPan => "Move in time from left to right",
        Phaser => "Sweep six stages of phase cancellation",
    }
}

fn device_color(kind: EffectKind) -> Color {
    use EffectKind::*;
    match kind {
        Drive | Tape => accent(),
        Filter | BellEq | LowCut => mint(),
        Chorus | Reverb | Delay => lane(6),
        Pump | Compressor => lane(3),
        AutoPan | Phaser => lilac(),
    }
}

pub fn name(kind: EffectKind, f: EffectField) -> &'static str {
    use EffectKind::*;
    let labels = match kind {
        Drive => ["Drive", "Roll-off", "Symmetry"],
        Filter => ["Resonance", "Cutoff", "Mode"],
        Chorus => ["Depth", "Center", "Rate"],
        Delay => ["Feedback", "Roll-off", "Division"],
        Reverb => ["Diffusion", "Roll-off", "Decay"],
        Compressor => ["Compress", "Attack", "Release"],
        BellEq => ["Gain", "Frequency", "Q"],
        LowCut => ["Q", "Cutoff", "Slope"],
        Tape => ["Drive", "Roll-off", "Wow"],
        Pump => ["Duck", "Recovery", "Cycle"],
        AutoPan => ["Depth", "Shape", "Cycle"],
        Phaser => ["Feedback", "Center", "Rate"],
    };
    match f {
        EffectField::Mix => "Mix",
        EffectField::Amount => labels[0],
        EffectField::Tone => labels[1],
        EffectField::Time => labels[2],
    }
}

fn hz(freq: f32) -> String {
    if freq >= 1000. {
        format!("{:.2} kHz", freq / 1000.)
    } else if freq >= 10. {
        format!("{freq:.0} Hz")
    } else {
        format!("{freq:.2} Hz")
    }
}

pub fn value(kind: EffectKind, f: EffectField, v: f32) -> String {
    use EffectField::*;
    use EffectKind::*;
    let choose = |items: &[&str]| {
        items[(v.clamp(0., 1.) * (items.len() - 1) as f32).round() as usize].to_owned()
    };
    match (kind, f) {
        (Drive | Delay | Reverb, Tone) => hz(540. * (4.66 * v).exp2()),
        (Drive, Time) => format!("{:+.0}%", (v - 0.5) * 200.),
        (Filter, Tone) => hz(35. * (9. * v).exp2()),
        (Filter, Time) => choose(&["Low", "Low / BP", "Band", "BP / High", "High"]),
        (Chorus, Tone) => format!("{:.1} ms", 9. + 14. * v),
        (Chorus, Time) => hz(0.075 + 2.2 * v * v),
        (Delay, Amount) => format!("{:.0}%", v * 87.),
        (Delay, Time) => choose(&[
            "⅛ beat",
            "⅙ beat",
            "¼ beat",
            "⅓ beat",
            "½ beat",
            "¾ beat",
            "1 beat",
            "1½ beats",
            "2 beats",
        ]),
        (Compressor, Tone) => format!("{:.1} ms", 0.7 + 38. * v * v),
        (Compressor, Time) => format!("{:.0} ms", 33. + 580. * v * v),
        (BellEq, Amount) => format!("{:+.1} dB", v * 30. - 15.),
        (BellEq, Tone) => hz(30. * (9. * v).exp2()),
        (BellEq, Time) => format!("{:.2}", 0.25 * (v * 5.).exp2()),
        (LowCut, Amount) => format!("{:.2}", 0.5 * (v * 2.).exp2()),
        (LowCut, Tone) => hz(20. * (v * 7.).exp2()),
        (LowCut, Time) => format!("{:.0} dB/oct", 12. + 12. * v),
        (Tape, Amount) => format!("{:.1} dB", 18. * v),
        (Tape, Tone) => hz(4000. * (2. * v).exp2()),
        (Tape, Time) => format!("{:.2} ms", v * 3.),
        (Pump, Amount) => format!("{:.1} dB", 24. * v),
        (Pump, Time) => choose(&["¼ beat", "½ beat", "1 beat", "2 beats", "4 beats"]),
        (AutoPan, Time) => choose(&[
            "¼ beat", "½ beat", "1 beat", "2 beats", "4 beats", "8 beats", "16 beats",
        ]),
        (Phaser, Amount) => format!("{:.0}%", v * 80.),
        (Phaser, Tone) => hz(100. * (v * 5.).exp2()),
        (Phaser, Time) => hz(0.05 * (v * 6.).exp2()),
        _ => format!("{:.0}%", v * 100.),
    }
}

fn target(s: &Studio) -> Option<u64> {
    if s.ui.fx_master {
        None
    } else {
        s.selection.track
    }
}

fn chain(s: &Studio) -> &[Effect] {
    if let Some(id) = target(s)
        && let Some(t) = s.project().track(id)
    {
        &t.inserts
    } else {
        &s.project().inserts
    }
}

fn update(s: &mut Studio, label: &str, edit: impl FnOnce(&mut Vec<Effect>)) {
    let mut effects = chain(s).to_vec();
    edit(&mut effects);
    s.edit(
        label,
        vec![Edit::Inserts {
            track: target(s),
            effects,
        }],
    );
    s.ui.fx_index = s.ui.fx_index.min(chain(s).len().saturating_sub(1));
}

fn toggle(s: &mut Studio, index: usize) {
    update(s, "Toggle effect", |fx| {
        if let Some(effect) = fx.get_mut(index) {
            effect.bypass = !effect.bypass;
        }
    });
}

fn add(s: &mut Studio, kind: EffectKind) {
    if chain(s).len() >= MAX_INSERTS {
        s.error("This chain already has six inserts");
        return;
    }
    s.ui.modal = None;
    s.ui.fx_index = chain(s).len();
    update(s, &format!("Add {}", title(kind)), |fx| {
        fx.push(Effect::new(kind))
    });
}

pub fn library(w: f32) -> El {
    let mut body = col().w(w).gap(8.);
    let width = (w - 8.) / 2.;
    for pair in EffectKind::ALL.chunks(2) {
        let mut line = row().gap(8.);
        for &kind in pair {
            let color = device_color(kind);
            let preview = art(&Effect::new(kind), 42., 36., color);
            let name = title(kind);
            let button = action(format!("add-fx-{kind:?}"), name, width, 67.)
                .gap(10.)
                .px(10.)
                .fill(base())
                .child(canvas(preview).size(42., 36.))
                .child(
                    col()
                        .w(width - 73.)
                        .gap(3.)
                        .child(txt(name, 13.5, 660., main()))
                        .child(label(description(kind), 11.5, sub()).w(width - 73.).wrap()),
                )
                .on_press(move |s: &mut Studio| add(s, kind));
            line = line.child(button);
        }
        body = body.child(line);
    }
    body
}

fn art(fx: &Effect, w: f32, h: f32, color: Color) -> Shape {
    use EffectKind::*;
    let steps = w.ceil().clamp(24., 256.) as usize;
    let (a, t, u) = (fx.amount, fx.tone, fx.time);
    let mut shape = Shape::new();
    for (i, depth) in [0.5, 0.75, 1.].into_iter().enumerate() {
        let mut path = Vec::with_capacity(steps + 1);
        for j in 0..=steps {
            let x = j as f32 / steps as f32;
            let d = (x - t) * 9.;
            let value = match fx.kind {
                BellEq => 1.7 * (a - 0.5) / (1. + (d * 0.4 * (5. * u).exp2()).powi(2)),
                LowCut => -0.9 / (1. + (d * (1.6 + u)).exp()) + 0.45 * a * (-d * d * 1.1).exp(),
                Drive | Tape => ((x - 0.5) * (2. + 10. * a)).tanh() * 0.79 + (0.45 - t) * 0.22,
                Filter => ((u - 0.5) * 1.5 * d.tanh() + a * 0.7 * (-d * d).exp()).clamp(-0.9, 0.9),
                Chorus => (TAU * (x * (2. + u * 2.) + depth * 0.35) * (1. + a * 0.12)).sin() * 0.77,
                Compressor => ((x - 0.5) * 1.8).min(0.2 + (1. - a) * 0.6 + (x - 0.5) * 0.2),
                Delay => {
                    let span = 3. + (u * 5.).round();
                    let pos = x * span;
                    (1. - (pos.fract() * 2. - 1.).abs()) * (a * 0.8 + 0.2).powf(pos.floor()) * 1.3
                        - 0.55
                }
                Reverb => {
                    (180. * x + 0.6 * depth).sin() * (43. * x).cos() * (-x * (4. - 3. * u)).exp()
                }
                Pump => 0.65 - 1.55 * a * (1. - (x * 2.).fract()).powf(1. + t * 5.),
                AutoPan => a * ((TAU * x) * (1. + 0.02 * depth)).sin().tanh() * (1. + t * 0.25),
                Phaser => {
                    ((x * (0.45 + x * 0.55) * TAU * 4. + depth).sin() * (0.25 + 0.6 * a)).tanh()
                }
            };
            path.push([x * w, h * (0.5 - value * depth * 0.44)]);
        }
        shape = shape.stroke(
            path,
            if i == 2 { 1.7 } else { 1. },
            color.alpha(if i == 2 { 0.96 } else { 0.24 }),
        );
    }
    shape
}

fn xy(s: &Studio, fx: &Effect, index: usize, w: f32, h: f32, color: Color) -> El {
    let id = target(s);
    let mut field = panel(w, h, base())
        .key("effect-pad")
        .clip_rounded(7.)
        .radius(7.)
        .help(format!(
            "Drag horizontally for {}, vertically for {}",
            name(fx.kind, EffectField::Tone),
            name(fx.kind, EffectField::Amount)
        ))
        .cursor(Cursor::Pointer);
    for x in 1..8 {
        field = field
            .child(panel(1., h, main().alpha(0.055)).absolute((w * x as f32 / 8.).round(), 0.));
    }
    let x = fx.tone * w;
    let y = (1. - fx.amount) * h;
    field
        .child(panel(w, 1., main().alpha(0.11)).absolute(0., (h * 0.5).round()))
        .child(canvas(art(fx, w, h, color)).size(w, h).absolute(0., 0.))
        .child(
            panel(9., 9., color)
                .radius(5.)
                .border(1.5, base())
                .absolute(x - 4.5, y - 4.5),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Up {
                s.end_trial("Shape effect", d);
                return;
            }
            let mut effects = chain(s).to_vec();
            if let Some(fx) = effects.get_mut(index) {
                fx.tone = (d.x / d.w).clamp(0., 1.);
                fx.amount = (1. - d.y / d.h).clamp(0., 1.);
                s.trial(&[Edit::Inserts { track: id, effects }]);
            }
        })
}

fn detail(s: &Studio, w: f32, h: f32, index: usize) -> El {
    let Some(fx) = chain(s).get(index) else {
        return col()
            .size(w, h)
            .center()
            .gap(10.)
            .child(txt("Start a signal chain", 16., 650., main()))
            .child(
                label(
                    "Inserts process the sound in order, from top to bottom.",
                    12.,
                    sub(),
                )
                .w(w - 42.)
                .wrap(),
            )
            .child(
                titled("first-effect", "Add effect", &PLUS, 124., ink(), |s| {
                    s.open(Modal::Pick(Pick::Insert))
                })
                .fill(accent()),
            );
    };
    let color = if fx.bypass {
        dim()
    } else {
        device_color(fx.kind)
    };
    let name = title(fx.kind);
    let mut head = row()
        .h(32.)
        .w(w)
        .center_y()
        .gap(6.)
        .child(txt(name, 16., 660., color));
    if w > 610. {
        head = head.child(label(description(fx.kind), 12., sub()).max_w(w - 335.));
    }
    head = head.child(el().grow(1.));
    if index > 0 {
        head = head.child(tool("move-fx-up", "Move earlier", &UP, sub(), move |s| {
            update(s, "Move effect up", |v| {
                if index < v.len() {
                    v.swap(index, index - 1);
                }
            });
            s.ui.fx_index = index - 1;
        }));
    }
    if index + 1 < chain(s).len() {
        head = head.child(tool(
            "move-fx-down",
            "Move later",
            &CHEVRON,
            sub(),
            move |s| {
                update(s, "Move effect down", |v| {
                    if index + 1 < v.len() {
                        v.swap(index, index + 1);
                    }
                });
                s.ui.fx_index = index + 1;
            },
        ));
    }
    head = head
        .child(chip(
            "bypass-fx",
            if fx.bypass { "Bypassed" } else { "Bypass" },
            76.,
            raised(),
            if fx.bypass { accent() } else { sub() },
            move |s| toggle(s, index),
        ))
        .child(tool(
            "delete-fx",
            "Remove effect",
            &TRASH,
            sub(),
            move |s| {
                update(s, "Remove effect", |v| {
                    if index < v.len() {
                        v.remove(index);
                    }
                });
            },
        ));
    let wide = w > 675.;
    let pad_w = if wide { (w * 0.38).min(420.) } else { w };
    let pad_h = if wide { h - 52. } else { (h - 130.).max(42.) };
    let pad = xy(s, fx, index, pad_w, pad_h, color);
    let dial_w = if wide { (w - pad_w - 12.) / 4. } else { w / 4. };
    let diameter = if wide {
        (dial_w * 0.68).min((h - 98.).max(36.)).min(70.)
    } else {
        37.
    };
    let mut box_ = panel(w, h, clear())
        .child(head.absolute(0., 0.))
        .child(pad.absolute(0., 40.));
    let y = if wide {
        40. + (pad_h - diameter - 33.) / 2.
    } else {
        48. + pad_h
    };
    for (n, f) in [
        EffectField::Amount,
        EffectField::Tone,
        EffectField::Time,
        EffectField::Mix,
    ]
    .into_iter()
    .enumerate()
    {
        let ctrl = Control::Fx(target(s), index, fx.kind, f);
        let knob = knob(
            s,
            &format!("device-knob-{index}-{f:?}"),
            ctrl,
            color,
            diameter,
            dial_w,
            true,
        );
        box_ = box_.child(knob.absolute(w - (4 - n) as f32 * dial_w, y));
    }
    box_
}

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let effects = chain(s);
    let index = s.ui.fx_index.min(effects.len().saturating_sub(1));
    let master = target(s).is_none();
    let rail_w = (w * 0.24).clamp(170., 295.);
    let height = h.max(177.);
    let mut rail = col().size(rail_w, height).gap(5.);
    let mut switch = row().gap(4.);
    for (k, title) in [(false, "Track"), (true, "Master")] {
        switch = switch.child(chip(
            format!("fx-{k}"),
            title,
            (rail_w - 4.) / 2.,
            if master == k { line() } else { base() },
            if master == k { main() } else { sub() },
            move |s| {
                s.ui.fx_master = k;
                s.ui.fx_index = 0;
            },
        ));
    }
    rail = rail.child(switch);
    let mut list = col()
        .key(format!("chain-{:?}", target(s)))
        .gap(3.)
        .w(rail_w)
        .h(height - 71.)
        .scroll(ScrollSpec::default());
    for (i, e) in effects.iter().enumerate() {
        let color = if e.bypass {
            dim()
        } else {
            device_color(e.kind)
        };
        let bg = if i == index {
            color.alpha(0.12)
        } else {
            base()
        };
        let entry = row()
            .key(format!("device-{i}"))
            .gap(2.)
            .size(rail_w - 5., 31.)
            .radius(5.)
            .fill(bg)
            .child(
                action(format!("device-toggle-{i}"), "Enable or bypass", 28., 31.)
                    .child(
                        panel(10., 10., if e.bypass { clear() } else { color })
                            .radius(5.)
                            .border(1.5, color),
                    )
                    .on_press(move |s: &mut Studio| toggle(s, i)),
            )
            .child(
                action(
                    format!("device-select-{i}"),
                    title(e.kind),
                    rail_w - 35.,
                    31.,
                )
                .gap(5.)
                .child(txt(
                    title(e.kind),
                    12.5,
                    610.,
                    if e.bypass { dim() } else { main() },
                ))
                .child(el().grow(1.))
                .child(glyph(&NEXT, 15., color))
                .on_press(move |s: &mut Studio| s.ui.fx_index = i),
            );
        list = list.child(entry);
    }
    rail = rail.child(list);
    if effects.len() < MAX_INSERTS {
        rail = rail.child(
            titled("add-effect", "Add effect", &PLUS, rail_w, main(), |s| {
                s.open(Modal::Pick(Pick::Insert))
            })
            .fill(raised()),
        );
    }
    let right = w - rail_w - 24.;
    let group = row()
        .size(w, height)
        .gap(12.)
        .child(rail)
        .child(panel(1., height, line()))
        .child(detail(s, right - 1., height, index));
    col()
        .size(w, h)
        .key("fx-rack")
        .scroll(ScrollSpec::default())
        .child(group)
}
