use super::*;
use std::f32::consts::TAU;

fn lfo(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let color = lane(t.color);
    let rate = t.patch.lfo_rate;
    let amp = t.value_at(Param::Motion, s.song_beat());
    let id = t.id;
    let u = w - 22.;
    let v = h - 74.;
    let mut trace = Shape::new().rect([0., v * 0.5, u, 1.], line());
    for beat in 1..8 {
        trace = trace.rect([u * beat as f32 / 8., 0., 1., v], main().alpha(0.06));
    }
    let bar = s.timeline().measure(s.song_beat());
    let duration = s.timeline().seconds_between(bar.start, bar.end) as f32;
    let steps = u.ceil().clamp(128., 572.) as usize;
    let path = (0..=steps)
        .map(|i| {
            let x = i as f32 / steps as f32;
            [x * u, v * (0.5 - 0.37 * (TAU * x * duration * rate).sin())]
        })
        .collect::<Vec<_>>();
    trace = trace.stroke(path, 1.4, color);
    let graph = panel(u, v, base())
        .radius(6.)
        .clip_rounded(6.)
        .child(canvas(trace).size(u, v).absolute(0., 0.))
        .child(label("1 bar", 10.5, sub()).absolute(8., 6.));
    let strip = row()
        .gap(6.)
        .child(value_bar(
            s,
            "mod-rate",
            Control::Patch(id, Field::Lfo),
            color,
            (u - 6.) * 0.5,
        ))
        .child(value_bar(
            s,
            "mod-motion",
            Control::Track(id, Param::Motion),
            color,
            (u - 6.) * 0.5,
        ));
    panel(w, h, c(0x24242a))
        .radius(8.)
        .key("lfo")
        .child(txt("Modulation oscillator", 12.5, 640., main()).absolute(11., 9.))
        .child(graph.absolute(11., 33.))
        .child(strip.absolute(11., h - 36.))
        .help(format!(
            "LFO running at {rate:.2} Hz · Motion {:.0}%",
            amp * 100.
        ))
}

fn routes(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let color = lane(t.color);
    let count = t.patch.mods.len();
    let mut head = row()
        .w(w)
        .h(30.)
        .center_y()
        .gap(10.)
        .child(txt("Modulation routes", 13., 650., main()))
        .child(label(format!("{count} / {MAX_MODS}"), 11.5, sub()))
        .child(el().grow(1.));
    if count < MAX_MODS {
        head = head.child(
            titled("new-mod", "Add route", &PLUS, 109., main(), |s| {
                let Some(t) = s.track() else {
                    return;
                };
                let mut mods = t.patch.mods.clone();
                let target = Target::ALL
                    .iter()
                    .copied()
                    .find(|target| {
                        !mods
                            .iter()
                            .any(|m| m.source == Source::Lfo && m.target == *target)
                    })
                    .unwrap_or(Target::Tone);
                mods.push(Modulation {
                    source: Source::Lfo,
                    target,
                    amount: 0.18,
                });
                s.patch(
                    "Add modulation",
                    PatchUpdate {
                        mods: Some(mods),
                        ..Default::default()
                    },
                );
            })
            .h(28.)
            .fill(raised()),
        );
    }
    let mut list = col()
        .key(format!("mod-list-{}", t.id))
        .size(w, h - 43.)
        .scroll(ScrollSpec::default())
        .gap(5.);
    if count == 0 {
        list=list.child(col().w(w).gap(9.).pt(10.).child(txt("Give each note a different shape",15.,630.,main()))
            .child(label("Route velocity to tone, or move the pitch and pan with an LFO. A negative amount inverts the motion.",12.5,sub()).w(w-25.).wrap()));
    }
    let width = (w - 87.) / 3.;
    for (i, m) in t.patch.mods.iter().enumerate() {
        let route = row()
            .key(format!("route-{i}"))
            .w(w - 8.)
            .h(34.)
            .center_y()
            .gap(6.)
            .child(selector(
                format!("route-source-{i}"),
                source_name(m.source),
                width,
                Pick::Source(i),
                main(),
            ))
            .child(glyph(&ARROW, 16., color))
            .child(selector(
                format!("route-target-{i}"),
                m.target.name(),
                width,
                Pick::Target(i),
                main(),
            ))
            .child(value_bar(
                s,
                &format!("mod-amount-{i}"),
                Control::Mod(t.id, i),
                color,
                width,
            ))
            .child(tool(
                format!("remove-route-{i}"),
                "Remove route",
                &CLOSE,
                sub(),
                move |s| {
                    let Some(t) = s.track() else {
                        return;
                    };
                    let mut mods = t.patch.mods.clone();
                    if i >= mods.len() {
                        return;
                    }
                    mods.remove(i);
                    s.patch(
                        "Remove modulation",
                        PatchUpdate {
                            mods: Some(mods),
                            ..Default::default()
                        },
                    );
                },
            ));
        list = list.child(route);
    }
    col().size(w, h).gap(9.).child(head).child(list)
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let Some(t) = s.track() else {
        return el();
    };
    let mut body = col()
        .key("modulation-rack")
        .size(w, h)
        .gap(9.)
        .scroll(ScrollSpec::default());
    if w >= 800. {
        let width = (w * 0.33).clamp(302., 500.);
        let height = h.max(152.);
        let group = row().gap(17.).child(lfo(s, t, width, height)).child(routes(
            s,
            t,
            w - width - 23.,
            height,
        ));
        body = body.child(group);
    } else {
        body = body
            .child(routes(s, t, w - 5., (h - 4.).max(138.)))
            .child(lfo(s, t, w - 5., 178.));
    }
    body
}
