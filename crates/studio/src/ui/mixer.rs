use super::{
    Modal, SoundPage,
    controls::{Control, scrub, slider},
    icons::*,
    live,
    style::*,
};
use crate::Studio;
use cadence_core::*;
use rune::{Color, Cursor, El, Live, Phase, ScrollSpec, col, el, row};
use std::cell::Cell;

mod bank;
pub(super) mod routing;
pub use bank::Bank;

pub struct Motion {
    size: Cell<(f32, f32)>,
    cap: Live<[f32; 2]>,
    gain: Live<f32>,
    pan: Live<[f32; 2]>,
    sends: [Live<f32>; 2],
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            size: Cell::new((0., 0.)),
            cap: Live::new([0.; 2]),
            gain: Live::new(0.),
            pan: Live::new([0.; 2]),
            sends: std::array::from_fn(|_| Live::new(0.)),
        }
    }
}

impl Motion {
    pub fn set(&self, track: &Track, beat: f64) {
        let (pan_w, rail_h) = self.size.get();
        for curve in &track.automation {
            let value = || track.value_at(curve.param, beat);
            match curve.param {
                Param::Gain => {
                    let fraction = position(value());
                    self.gain.set(fraction);
                    self.cap.set([0., (1. - fraction) * rail_h]);
                }
                Param::Pan => {
                    self.pan.set([pan_w * (1. + value()) * 0.5, 0.]);
                }
                Param::Reverb => {
                    self.sends[0].set(value());
                }
                Param::Delay => {
                    self.sends[1].set(value());
                }
                _ => (),
            }
        }
    }
}

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let master_w = (w * 0.115).round().clamp(102., 145.);
    let tracks = &s.project().tracks;
    let total = tracks.len();
    let area = w - master_w;
    let slots = (area / if w < 760. { 89. } else { 100. }).floor().max(1.) as usize;
    let count = total.min(slots);
    let ch_w = (area / count.max(1) as f32).min(144.);
    let paged = total > count;
    let bar_h = if paged { 16. } else { 0. };
    let height = (h - bar_h).max(141.);
    let focus = tracks
        .iter()
        .enumerate()
        .find(|(_, t)| Some(t.id) == s.selection.track)
        .map(|(i, t)| (i, t.id));
    let start = s.ui.live.bank.window(count, total, focus);
    let mut bank = row().key("mix-bank").size(area, height);
    if paged {
        bank = bank.on_wheel(move |s: &mut Studio, e, tx| {
            tx.instant();
            let delta = if e.dx.abs() > e.dy.abs() { e.dx } else { e.dy };
            s.ui.live.bank.wheel(-delta, total);
            true
        });
    }
    let any_solo = tracks.iter().any(|t| t.solo);
    let graph = s
        .project()
        .has_routing()
        .then(|| s.project().mix_graph().ok())
        .flatten();
    for (i, t) in tracks.iter().enumerate().skip(start).take(count) {
        let node = graph.as_ref().map(|g| &g.nodes[i]);
        let muted = node.map_or(t.muted || any_solo && !t.solo, |n| !n.heard);
        bank = bank.child(strip(
            s,
            Some(t),
            i,
            ch_w,
            height,
            muted,
            node.is_some_and(|n| n.receives),
        ));
    }
    if s.project().tracks.is_empty() {
        bank = bank.child(
            el().size(area, height).center().child(
                titled("mixer-add", "Add a track", &PLUS, 132., main(), |s| {
                    s.open(Modal::AddTrack)
                })
                .fill(raised()),
            ),
        );
    }
    let mut console = col().size(area, height + bar_h).child(bank);
    if paged {
        console = console.child(s.ui.live.bank.bar(area, bar_h, total));
    }
    col()
        .key("mixer")
        .size(w, h)
        .fill(base())
        .scroll(ScrollSpec::default())
        .child(row().size(w, height + bar_h).child(console).child(strip(
            s,
            None,
            total,
            master_w,
            height + bar_h,
            false,
            false,
        )))
}

impl Studio {
    pub fn show_effects(&mut self, track: Option<u64>) {
        if let Some(track) = track {
            let _ = self.select(Some(track), None, None, None);
        }
        self.ui.sound_page = SoundPage::Effects;
        self.ui.fx_master = track.is_none();
        self.ui.fx_index = 0;
        self.selection.panel = Panel::Sound;
    }
}

fn strip(
    s: &Studio,
    track: Option<&Track>,
    i: usize,
    w: f32,
    h: f32,
    muted: bool,
    bus: bool,
) -> El {
    let is_master = track.is_none();
    let id = track.map(|t| t.id);
    let active = id.is_some() && id == s.selection.track;
    let color = track.map_or_else(mint, |t| lane(t.color));
    let name = track.map_or("Master", |t| t.name.as_str());
    let bg = if is_master {
        c(0x29292f)
    } else if active {
        surface().mix(color, 0.067)
    } else {
        surface()
    };
    let level = id.map_or(Control::Master, |id| Control::Track(id, Param::Gain));
    let amp = level.read(s.project());
    let gain_drawn = level.automated(s.project());
    let mut strip = panel(w, h, bg)
        .key(format!("strip-{i}"))
        .clip_rounded(0.)
        .child(rule(w - 1., 0., 1., h))
        .child(panel(w - 1., 2., color).absolute(0., 0.));
    let compact = h < 184.;
    let label_w = if compact { w - 33. } else { w - 10. };
    let mut strip_name = action(format!("mix-channel-{i}"), name, label_w, 25.)
        .child(txt(name, 12., 640., if muted { dim() } else { color }).max_w(label_w - 3.));
    if let Some(id) = id {
        strip_name = strip_name
            .on_press(move |s: &mut Studio| {
                let _ = s.select(Some(id), None, None, None);
            })
            .on_double_press(move |s: &mut Studio| {
                let _ = s.select(Some(id), None, None, Some(Panel::Sound));
            })
            .on_secondary_press(move |s: &mut Studio, _, _| {
                let _ = s.select(Some(id), None, None, None);
                s.open(Modal::Track);
            });
    } else {
        strip_name = strip_name.on_press(|s: &mut Studio| s.show_effects(None));
    }
    strip = strip.child(strip_name.absolute(5., 5.));
    let effects = track.map_or(&s.project().inserts, |t| &t.inserts);
    let fx_count = effects.len();
    let fx_all_off = fx_count > 0 && effects.iter().all(|e| e.bypass);
    let fx_label = if fx_count == 0 {
        "+ FX".into()
    } else {
        format!("FX  {fx_count}")
    };
    let fx_color = if fx_count == 0 || fx_all_off {
        sub()
    } else {
        color
    };
    let buttons_y = h - if h < 195. { 30. } else { 37. };
    let button_w = if is_master { w - 22. } else { w - 61. };
    let fx = action(
        format!("fx-strip-{i}"),
        "Edit insert effects",
        button_w,
        24.,
    )
    .fill(if fx_count > 0 && !fx_all_off {
        color.alpha(0.1)
    } else {
        raised()
    })
    .child(txt(fx_label, 11., 640., fx_color))
    .on_press(move |s: &mut Studio| s.show_effects(id));
    strip = strip.child(fx.absolute(if is_master { 11. } else { 6. }, buttons_y));
    if let Some(t) = track {
        let id = t.id;
        for (k, lit, title) in [(0, t.muted, "M"), (1, t.solo, "S")] {
            let toggle = action(
                format!("mix-{i}-{title}"),
                if k == 0 { "Mute" } else { "Solo" },
                21.,
                24.,
            )
            .fill(if !lit {
                raised()
            } else if k == 0 {
                red()
            } else {
                c(0xffd47c)
            })
            .child(txt(title, 11., 700., if lit { ink() } else { sub() }))
            .on_press(move |s: &mut Studio| s.toggle_channel(id, k == 1));
            strip = strip.child(toggle.absolute(w - 51. + k as f32 * 24., buttons_y));
        }
    }
    let show_sends = h >= 243.;
    let mut y = if show_sends { 89. } else { 54. };
    if compact {
        strip = strip.child(routing::badge(s, track, i, 22., bus).absolute(w - 26., 7.));
    } else {
        strip = strip.child(routing::badge(s, track, i, w - 12., bus).absolute(6., y + 1.));
        y += 24.;
    }
    let height = (buttons_y - 25. - y).max(36.);
    if let Some(t) = track {
        let motion = &live::channel(s, i).motion;
        let pan = Control::Track(t.id, Param::Pan);
        let pan_w = w - 23.;
        motion.size.set((pan_w, height - 18.));
        motion.set(t, s.song_beat());
        let bar = el()
            .key(format!("strip-pan-{i}"))
            .size(pan_w + 10., 23.)
            .child(panel(pan_w, 3., base()).radius(2.).absolute(5., 14.))
            .child(panel(1., 9., dim()).absolute(pan_w * 0.5 + 5., 11.));
        let bar = if pan.automated(s.project()) {
            pan.automation_link(
                bar.child(
                    panel(6., 10., lilac())
                        .radius(2.)
                        .absolute(2., 10.)
                        .live_offset(&motion.pan),
                )
                .child(txt("Auto", 10., 620., lilac()).absolute(pan_w * 0.5 - 8., -2.)),
            )
        } else {
            let x = pan_w * (1. + t.pan) * 0.5;
            let bar = bar
                .child(panel(6., 10., color).radius(2.).absolute(x + 2., 10.))
                .child(txt(pan.format(t.pan), 10., 550., sub()).absolute(pan_w * 0.5 - 11., -2.));
            scrub(bar, pan, t.pan)
        };
        strip = strip.child(bar.absolute(6., 32.));
        if show_sends {
            let size = (w - 18.) * 0.5;
            for (k, p, v, label) in [
                (0, Param::Reverb, t.reverb, "Space"),
                (1, Param::Delay, t.delay, "Delay"),
            ] {
                let ctrl = Control::Track(t.id, p);
                let send = el()
                    .key(format!("send-{i}-{k}"))
                    .size(size, 23.)
                    .fill(base().alpha(0.53))
                    .radius(4.)
                    .center();
                let send = if ctrl.automated(s.project()) {
                    ctrl.automation_link(
                        send.child(
                            panel(size, 2., lilac())
                                .radius(1.)
                                .absolute(0., 21.)
                                .origin(0., 0.)
                                .live_w_frac(&motion.sends[k]),
                        )
                        .child(txt(label, 10.5, 640., lilac())),
                    )
                } else {
                    let send = send
                        .child(panel(size * v, 2., color).radius(1.).absolute(0., 21.))
                        .child(txt(label, 10.5, 550., if v > 0. { main() } else { dim() }));
                    scrub(send, ctrl, v)
                };
                strip = strip.child(send.absolute(6. + k as f32 * (size + 5.), 58.));
            }
        }
    } else {
        let master_meter = live::horizontal(s, w - 27., mint());
        strip = strip.child(master_meter.absolute(13., 40.));
        if show_sends {
            strip = strip.child(txt("Stereo out", 11., 540., sub()).absolute((w - 55.) / 2., 62.));
        }
    }
    let fader = fader(
        s,
        i,
        w,
        height,
        level,
        if muted { dim() } else { color },
        is_master,
    );
    strip = strip.child(fader.absolute(0., y));
    let value = if gain_drawn { lilac() } else { main() };
    let mut readout = action(
        format!("gain-label-{i}"),
        if gain_drawn {
            "View volume automation"
        } else {
            "Reset to unity"
        },
        w - 12.,
        21.,
    )
    .child(txt(
        if gain_drawn {
            "Auto".into()
        } else {
            level.format(amp)
        },
        11.5,
        620.,
        value,
    ));
    readout = readout.on_press(move |s: &mut Studio| {
        if gain_drawn {
            let _ = s.select(id, None, None, Some(Panel::Automation));
            s.ui.param = Param::Gain;
        } else if let Some(edit) = level.edit(s.project(), 1.) {
            s.edit("Unity gain", vec![edit]);
        }
    });
    strip.child(readout.absolute(6., buttons_y - 24.))
}

fn position(amp: f32) -> f32 {
    (amp.clamp(0., 2.) * 0.5).sqrt()
}

fn fader(s: &Studio, i: usize, w: f32, h: f32, control: Control, color: Color, master: bool) -> El {
    let amp = control.read(s.project());
    let x = (w * 0.39).round();
    let rail_h = h - 18.;
    let y = 9. + (1. - position(amp)) * rail_h;
    let automated = control.automated(s.project());
    let rail = if automated {
        panel(2., rail_h + 2., lilac().alpha(0.6))
            .pin(Some(x - 1.), None, None, Some(7.))
            .origin(0., 1.)
            .live_h_frac(&live::channel(s, i).motion.gain)
    } else {
        panel(2., (h - y - 7.).max(1.), color.alpha(0.50)).absolute(x - 1., y)
    };
    let mut body = el()
        .key(format!("gain-strip-{i}"))
        .size(w, h)
        .child(
            panel(6., rail_h + 6., c(0x101014))
                .radius(3.)
                .absolute(x - 3., 6.),
        )
        .child(rail);
    let mut last_label = -20.;
    for (db, num) in [
        (6, "+6"),
        (0, "0"),
        (-6, "−6"),
        (-12, "−12"),
        (-24, "−24"),
        (-36, "−36"),
    ] {
        let top = 9. + (1. - position(10f32.powf(db as f32 / 20.))) * rail_h;
        let on = db == 0;
        let tick = if on { color.alpha(0.87) } else { c(0x565660) };
        body = body.child(panel(if on { 11. } else { 7. }, 1., tick).absolute(x + 6., top));
        if master && (h >= 125. || matches!(db, 0 | -12 | -24)) && top - last_label >= 11. {
            body = body
                .child(txt(num, 9.8, 560., if on { color } else { dim() }).absolute(5., top - 6.));
            last_label = top;
        }
    }
    let cap = el()
        .size(32., 18.)
        .radius(4.)
        .gradient(c(0x686872), c(0x38383f))
        .border(1., c(0x101014))
        .shadow(2., 4., Color::BLACK.alpha(0.38))
        .child(panel(28., 2., if automated { lilac() } else { color }).absolute(2., 8.));
    let meter = live::stereo(
        s,
        (!master).then_some(i),
        rail_h + 4.,
        if master { 7. } else { 5. },
        color,
    );
    body = body.child(meter.absolute(x + 22., 7.));
    if automated {
        return control.automation_link(
            body.child(
                cap.absolute(x - 16., 0.)
                    .live_offset(&live::channel(s, i).motion.cap),
            ),
        );
    }
    body = body.child(cap.absolute(x - 16., y - 9.));
    slider(body, control, amp)
        .cursor(Cursor::ResizeNs)
        .help("Drag to set volume · Shift for fine changes · Double-click for unity")
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = position(control.read(s.project()));
            }
            if d.phase == Phase::Up {
                s.end_trial("Change volume", d);
                return;
            }
            let relative =
                d.press_mods.shift || (9. + (1. - d.data) * rail_h - (d.y - d.dy)).abs() < 12.;
            let f = if relative {
                d.data - d.dy / rail_h * if d.press_mods.shift { 0.13 } else { 1. }
            } else {
                1. - (d.y - 9.) / rail_h
            };
            let value = if d.clicks >= 2 {
                1.
            } else {
                2. * f.clamp(0., 1.).powi(2)
            };
            if (d.phase == Phase::Move || !relative || d.clicks >= 2)
                && let Some(edit) = control.edit(s.session.project(), value)
            {
                s.trial(&[edit]);
            }
            s.ui.value_tip = Some(format!("{}  {}", control.name(), control.format(value)));
        })
}
