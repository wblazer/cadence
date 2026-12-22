use super::*;

#[derive(Clone, Copy)]
enum Field {
    Send(MixSend),
    Threshold(Ducker),
    Ratio(Ducker),
    Depth(Ducker),
    Attack(Ducker),
    Release(Ducker),
}

impl Field {
    fn edit(self, track: u64, v: f32) -> Edit {
        let sidechain = Some(match self {
            Self::Send(s) => {
                return Edit::Send {
                    track,
                    target: s.target,
                    db: Some(v),
                    pre: s.pre,
                };
            }
            Self::Threshold(d) => Ducker {
                threshold_db: v,
                ..d
            },
            Self::Ratio(d) => Ducker { ratio: v, ..d },
            Self::Depth(d) => Ducker { depth_db: v, ..d },
            Self::Attack(d) => Ducker { attack_ms: v, ..d },
            Self::Release(d) => Ducker { release_ms: v, ..d },
        });
        Edit::Duck { track, sidechain }
    }

    fn slider(self, track: u64, w: f32) -> El {
        let default = Ducker::default();
        let (label, value, reset, min, max) = match self {
            Self::Send(s) => ("Send", s.db, -12., -90f32, 12f32),
            Self::Threshold(d) => ("Threshold", d.threshold_db, default.threshold_db, -72., 0.),
            Self::Ratio(d) => ("Ratio", d.ratio, default.ratio, 1., 40.),
            Self::Depth(d) => ("Depth", d.depth_db, default.depth_db, 0., 48.),
            Self::Attack(d) => ("Attack", d.attack_ms, default.attack_ms, 0.1, 200.),
            Self::Release(d) => ("Release", d.release_ms, default.release_ms, 5., 3000.),
        };
        let log = matches!(self, Self::Ratio(_) | Self::Attack(_) | Self::Release(_));
        let position = if log {
            (value / min).ln() / (max / min).ln()
        } else {
            (value - min) / (max - min)
        };
        let field = match self {
            Self::Ratio(_) => format!("{value:.1} : 1"),
            Self::Attack(_) | Self::Release(_) if value < 10. => format!("{value:.1} ms"),
            Self::Attack(_) | Self::Release(_) => format!("{value:.0} ms"),
            Self::Send(_) => format!("{value:+.1} dB"),
            _ => format!("{value:.1} dB"),
        };
        let key = match self {
            Self::Send(send) => format!("send-volume-{}", send.target),
            _ => format!("duck-{label}"),
        };
        let color = if matches!(self, Self::Send(_)) {
            mint()
        } else {
            lilac()
        };
        let mut slider = el()
            .key(key)
            .size(w, 32.)
            .fill(base())
            .radius(6.)
            .child(panel(w - 16., 3., line()).absolute(8., 25.).radius(1.5))
            .child(
                panel((w - 16.) * position, 3., color)
                    .absolute(8., 25.)
                    .radius(1.5),
            )
            .child(
                txt(field, 12., 640., main())
                    .max_w(76.)
                    .absolute(w - 76., 5.),
            );
        if !matches!(self, Self::Send(_)) {
            slider = slider.child(txt(label, 12., 560., sub()).absolute(9., 5.));
        } else {
            slider = slider.child(panel(1., 7., sub()).absolute(8. + (w - 16.) * 90. / 102., 23.));
        }
        slider
            .role("slider")
            .label(label)
            .focusable(true)
            .help(format!(
                "{label} · Drag up / right • Shift for fine control • Double-click to reset"
            ))
            .range_value(value as f64, min as f64, max as f64)
            .cursor(Cursor::ResizeNs)
            .focus_ring(1., 0., color)
            .hover(color.alpha(0.08))
            .on_step(move |s: &mut Studio, step, _| {
                let step = step as f32 * if log { (value * 0.05).max(0.1) } else { 0.5 };
                s.edit(
                    label,
                    vec![self.edit(track, (value + step).clamp(min, max))],
                );
            })
            .on_set_value(move |s: &mut Studio, v, _| {
                s.edit(label, vec![self.edit(track, (v as f32).clamp(min, max))]);
            })
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                if d.phase == Phase::Down {
                    d.data = position;
                }
                if d.phase == Phase::Up {
                    s.end_trial(label, d);
                    return;
                }
                if d.phase == Phase::Move || d.clicks >= 2 {
                    let sensitivity = if d.press_mods.shift { 0.1 } else { 1. };
                    let f = (d.data + (d.dx - d.dy) * sensitivity / 240.).clamp(0., 1.);
                    let raw = if log {
                        min * (max / min).powf(f)
                    } else {
                        min + f * (max - min)
                    };
                    let step = if log && raw >= 100. { 1. } else { 0.1 };
                    let value = if d.clicks >= 2 {
                        reset
                    } else {
                        ((raw / step).round() * step).clamp(min, max)
                    };
                    s.trial(&[self.edit(track, value)]);
                }
            })
    }
}

fn tap(key: String, pre: bool, f: impl Fn(&mut Studio) + 'static) -> El {
    chip(
        key,
        if pre { "Pre" } else { "Post" },
        57.,
        raised(),
        if pre { accent() } else { sub() },
        f,
    )
    .help("Pre: after FX, before volume and pan • Post: follows the fader")
}

pub(super) fn send(s: &Studio, track: u64, send: MixSend, w: f32) -> El {
    let target = send.target;
    let (name, color) = destination(s, Some(target));
    let width = ((w - 110.) * 0.53).floor();
    row()
        .w(w)
        .gap(7.)
        .center_y()
        .child(
            action(format!("return-{target}"), "Open destination", width, 32.)
                .gap(6.)
                .fill(color.alpha(0.09))
                .child(txt(name, 12.5, 620., color).max_w(width - 29.))
                .child(glyph(&NEXT, 13., color))
                .on_press(move |s: &mut Studio| s.route_focus(target)),
        )
        .child(Field::Send(send).slider(track, w - 110. - width))
        .child(tap(format!("route-pre-{target}"), send.pre, move |s| {
            s.edit(
                "Change send tap",
                vec![Edit::Send {
                    track,
                    target,
                    db: Some(send.db),
                    pre: !send.pre,
                }],
            );
        }))
        .child(tool(
            format!("remove-send-{target}"),
            "Remove send",
            &CLOSE,
            sub(),
            move |s| {
                s.edit(
                    "Remove send",
                    vec![Edit::Send {
                        track,
                        target,
                        db: None,
                        pre: false,
                    }],
                );
            },
        ))
}

fn reduction(s: &Studio, w: f32) -> El {
    let state = &s.ui.dialog.routing;
    row()
        .center_y()
        .gap(9.)
        .w(w)
        .child(txt("Gain reduction", 11.5, 560., sub()).w(91.))
        .child(
            panel(w - 169., 5., base()).radius(2.).child(
                panel(w - 169., 5., lilac())
                    .radius(2.)
                    .absolute(0., 0.)
                    .origin(0., 0.)
                    .live_w_frac(&state.reduction),
            ),
        )
        .child(
            txt("0.0 dB", 11.5, 600., lilac())
                .w(60.)
                .live_text(&state.readout),
        )
}

fn key_row(s: &Studio, track: u64, d: Ducker, w: f32, detail: bool) -> El {
    let (name, color) = destination(s, Some(d.source));
    let width = if detail { w - 211. } else { w - 322. };
    let mut keys = row()
        .w(w)
        .gap(7.)
        .center_y()
        .child(txt("Duck from", 12., 610., sub()).w(70.))
        .child(
            action("route-key", "Change sidechain source", width, 30.)
                .fill(color.alpha(0.1))
                .gap(6.)
                .child(txt(name, 12., 640., color).max_w(width - 27.))
                .child(glyph(&CHEVRON, 12., color))
                .on_press(|s: &mut Studio| s.route_page(Page::Key)),
        )
        .child(tap("route-pre-key".into(), d.pre, move |s| {
            s.edit(
                "Change sidechain tap",
                vec![Edit::Duck {
                    track,
                    sidechain: Some(Ducker { pre: !d.pre, ..d }),
                }],
            );
        }));
    if !detail {
        keys = keys.child(page_button(
            "dynamics",
            &format!("{:.1} dB  ·  Edit", d.depth_db),
            Page::Dynamics,
            104.,
            lilac(),
        ));
    }
    keys.child(tool(
        "remove-key",
        "Remove sidechain",
        &CLOSE,
        sub(),
        move |s| {
            s.route_edit(
                "Remove sidechain",
                Edit::Duck {
                    track,
                    sidechain: None,
                },
                Page::Home,
            );
        },
    ))
}

pub(super) fn summary(s: &Studio, track: u64, d: Ducker, w: f32) -> El {
    col()
        .gap(7.)
        .w(w)
        .child(key_row(s, track, d, w, false))
        .child(reduction(s, w))
}

pub(super) fn dynamics(s: &Studio, track: u64, d: Ducker, w: f32) -> El {
    let half = (w - 8.) * 0.5;
    col().w(w).gap(9.)
        .child(back("Sidechain compressor",w))
        .child(key_row(s,track,d,w,true))
        .child(reduction(s,w))
        .child(Field::Depth(d).slider(track,w))
        .child(row().w(w).gap(8.)
            .child(Field::Threshold(d).slider(track,half))
            .child(Field::Ratio(d).slider(track,half)))
        .child(row().w(w).gap(8.)
            .child(Field::Attack(d).slider(track,half))
            .child(Field::Release(d).slider(track,half)))
        .child(txt("Drag to adjust • Depth limits the cut. The key triggers compression, not an audio send.",12.,480.,sub()).w(w).wrap())
}
