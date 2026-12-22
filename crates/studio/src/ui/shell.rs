use super::{
    Modal,
    controls::{Control, scrub},
    icons::*,
    layout::Layout,
    live,
    style::*,
};
use crate::Studio;
use cadence_core::*;
use rune::{El, el, row};

pub fn header(s: &Studio, l: Layout) -> El {
    let h = l.header;
    let edge = if l.compact { 8. } else { 16. };
    let mut body = panel(l.w, h, surface())
        .key("transport")
        .child(rule(0., h - 1., l.w, 1.));
    let wide = l.w >= 1200.;
    let left = if wide { 122. } else { 36. };
    let mut brand = action("brand", "Open songbook", left, 36.)
        .gap(8.)
        .child(glyph(&BRAND, 27., accent()))
        .on_press(|s: &mut Studio| s.open(Modal::Songbook));
    if wide {
        brand = brand.child(txt("Cadence", 18., 710., main()));
    }
    body = body.child(brand.absolute(edge, (h - 36.) * 0.5));
    let title_w = if l.tiny {
        (l.w * 0.166).max(84.)
    } else if l.compact {
        130.
    } else {
        165.
    };
    let title_x = edge + left + if wide { 16. } else { 3. };
    if wide {
        body = body.child(rule(edge + left + 7., h * 0.5 - 11., 1., 22.));
    }
    let name = if s.session.dirty() {
        format!("{} •", s.project().name)
    } else {
        s.project().name.clone()
    };
    body = body.child(
        action("songbook", "Songbook · New, open or import", title_w, 34.)
            .gap(5.)
            .child(txt(name, if l.tiny { 12. } else { 14. }, 620., main()).max_w(title_w - 26.))
            .child(glyph(&CHEVRON, 13., sub()))
            .on_press(|s: &mut Studio| s.open(Modal::Songbook))
            .absolute(title_x, (h - 34.) * 0.5),
    );
    let undo_x = title_x + title_w + 3.;
    let show_redo = l.w >= 750.;
    for (i, (g, cmd, entry)) in [
        (&UNDO, Command::Undo, s.session.undoable()),
        (&REDO, Command::Redo, s.session.redoable()),
    ]
    .into_iter()
    .enumerate()
    {
        if i == 1 && !show_redo {
            break;
        }
        let name = if i == 0 { "Undo" } else { "Redo" };
        let help = entry.map_or_else(|| name.to_owned(), |e| format!("{name} · {}", e.label));
        let enabled = entry.is_some() && s.session.variation().is_none();
        let button = tool(
            name.to_lowercase(),
            &help,
            g,
            if enabled { main() } else { c(0x797980) },
            move |s| {
                if enabled {
                    s.act(cmd.clone())
                }
            },
        );
        body = body.child(button.absolute(undo_x + i as f32 * 31., (h - 32.) * 0.5));
    }
    let left_end = undo_x + if show_redo { 64. } else { 32. };
    let mut end = l.w - edge;
    let export_w = if l.compact { 32. } else { 94. };
    end -= export_w;
    let export = if l.compact {
        tool("export", "Export audio or MIDI", &EXPORT, main(), |s| {
            s.open(Modal::Export)
        })
    } else {
        titled("export", "Export", &EXPORT, export_w, main(), |s| {
            s.open(Modal::Export)
        })
    };
    body = body.child(export.fill(c(0x35353c)).absolute(end, (h - 32.) * 0.5));
    end -= 37.;
    body = body.child(
        tool("save", "Save song · Ctrl S", &SAVE, sub(), |s| s.save())
            .absolute(end, (h - 32.) * 0.5),
    );
    if l.w >= 590. {
        let agent_w = if l.w < 1090. { 32. } else { 80. };
        end -= agent_w + 6.;
        let agent = if agent_w > 32. {
            titled("agent", "Agent", &AGENT, agent_w, lilac(), |s| {
                s.open(Modal::Agent)
            })
        } else {
            tool("agent", "Live agent controls", &AGENT, lilac(), |s| {
                s.open(Modal::Agent)
            })
        };
        body = body.child(agent.absolute(end, (h - 32.) * 0.5));
    }
    if l.w >= 1120. {
        end -= 93.;
        body = body.child(
            scrub(
                el().key("master-meter")
                    .size(80., 32.)
                    .center()
                    .child(live::horizontal(s, MAX_TRACKS, 74., mint())),
                Control::Master,
                s.project().master,
            )
            .absolute(end, (h - 32.) * 0.5),
        );
    }
    let space = end - left_end;
    let (transport, width) = transport(s, space);
    let x = ((l.w - width) * 0.5).clamp(left_end, (end - width).max(left_end));
    body.child(transport.absolute(x.round(), 0.))
}

fn transport(s: &Studio, space: f32) -> (El, f32) {
    let p = s.project();
    let large = space >= 360.;
    let full = space >= 425.;
    let size = if large { 40. } else { 34. };
    let mut cluster = row().h_full().center_y().gap(3.);
    let mut width = 0.;
    let mut add = |child: El, w: f32| {
        cluster = std::mem::replace(&mut cluster, el()).child(child);
        width += w + 3.;
    };
    if large {
        add(
            tool("home", "Go to start · Home", &HOME, sub(), |s| {
                s.act(Command::Seek { beat: 0. })
            }),
            32.,
        );
    }
    add(
        tool("stop", "Stop and rewind", &STOP, main(), |s| {
            s.act(Command::Stop)
        }),
        32.,
    );
    let play = if s.status.playing { &PAUSE } else { &PLAY };
    let name = if s.status.playing {
        "Pause · Space"
    } else {
        "Play · Space"
    };
    add(
        action("play", name, size, size)
            .radius(size * 0.5)
            .fill(accent())
            .hover_brightness(1.1)
            .child(glyph(play, if large { 20. } else { 17. }, ink()))
            .on_press(Studio::toggle_play),
        size,
    );
    let recording = s.recording.is_some();
    add(
        action("record", "Record keyboard notes · R", 32., 32.)
            .radius(16.)
            .fill(if recording { red().alpha(0.2) } else { clear() })
            .child(glyph(
                if recording { &STOP } else { &DOT },
                if recording { 13. } else { 17. },
                red(),
            ))
            .on_press(move |s: &mut Studio| {
                s.act(Command::Record {
                    enabled: !recording,
                })
            }),
        32.,
    );
    let looping = p.looping;
    add(
        tool(
            "loop",
            "Toggle loop · Shift L",
            &REPEAT,
            if looping { accent() } else { sub() },
            move |s| {
                s.edit(
                    "Toggle loop",
                    vec![Edit::Loop {
                        start: None,
                        end: None,
                        enabled: Some(!looping),
                    }],
                );
            },
        )
        .fill(if looping {
            accent().alpha(0.14)
        } else {
            clear()
        }),
        32.,
    );
    if full {
        let on = p.metronome;
        add(
            tool(
                "click",
                "Toggle metronome",
                &CLOCK,
                if on { accent() } else { sub() },
                move |s| s.edit("Metronome", vec![Edit::Metronome { enabled: !on }]),
            )
            .fill(if on { accent().alpha(0.14) } else { clear() }),
            32.,
        );
    }
    if space >= 294. {
        add(
            el().size(if large { 15. } else { 7. }, 24.)
                .center()
                .child(panel(1., 22., line())),
            if large { 15. } else { 7. },
        );
    }
    let pos_w = if large { 80. } else { 61. };
    if space >= 258. {
        let readout = txt("01.1.1", if large { 18. } else { 15. }, 620., main())
            .key("clock")
            .w(pos_w - 7.)
            .live_text(&s.ui.live.position);
        add(
            action(
                "time",
                "Bars · beats · sixteenths. Click to rewind",
                pos_w,
                34.,
            )
            .child(readout)
            .on_press(|s: &mut Studio| s.act(Command::Seek { beat: 0. })),
            pos_w,
        );
    }
    let tempo_w = if large { 83. } else { 64. };
    let bpm = txt(
        format!("{:.0}", p.bpm),
        if large { 15. } else { 13. },
        650.,
        main(),
    );
    let tempo = row()
        .key("tempo")
        .size(tempo_w, 32.)
        .radius(6.)
        .fill(base())
        .center()
        .gap(4.)
        .hover(raised())
        .child(bpm)
        .child(txt("BPM", 10.5, 600., sub()));
    add(scrub(tempo, Control::Bpm, p.bpm as f32), tempo_w);
    (cluster, width - 3.)
}

pub fn take(s: &Studio, l: Layout) -> El {
    let Some(v) = s.session.variation() else {
        return el();
    };
    let h = l.take;
    let edge = if l.tiny { 8. } else { 16. };
    let y = (h - 28.) / 2.;
    let mut bar = panel(l.w, h, c(0x302939))
        .key("variation-bar")
        .child(glyph(&MAGIC, 18., lilac()).absolute(edge, (h - 18.) / 2.));
    let x = edge + 26.;
    let controls_w = if l.compact { 285. } else { 370. };
    let text_w = (l.w - x - controls_w - 12.).max(50.);
    let name = if l.compact {
        v.entry.label.clone()
    } else {
        format!(
            "{}   ·   {}",
            if v.entry.author == Author::Agent {
                "Agent take"
            } else {
                "Variation"
            },
            v.entry.label
        )
    };
    bar = bar.child(
        txt(name, 13., 620., main())
            .w(text_w)
            .absolute(x, (h - 16.) / 2.),
    );
    let mut x = l.w - controls_w;
    for side in [Side::A, Side::B] {
        let active = side == v.side;
        let title = match (side, l.compact) {
            (Side::A, false) => "A  Original",
            (Side::B, false) => "B  Take",
            (Side::A, true) => "A",
            (Side::B, true) => "B",
        };
        let w = if l.compact { 40. } else { 82. };
        bar = bar.child(
            chip(
                format!("side-{side:?}"),
                title,
                w,
                if active { lilac() } else { base() },
                if active { ink() } else { main() },
                move |s| s.act(Command::Compare { side }),
            )
            .absolute(x, y),
        );
        x += w + 4.;
    }
    bar.child(
        chip("keep", "Keep", 68., main(), ink(), |s| s.act(Command::Keep)).absolute(x + 9., y),
    )
    .child(
        chip("discard", "Discard", 76., clear(), main(), |s| {
            s.act(Command::Discard)
        })
        .absolute(x + 82., y),
    )
}

pub fn footer(s: &Studio, l: Layout) -> El {
    let h = l.footer;
    let mut foot = panel(l.w, h, c(0x1a1a1e))
        .key("status")
        .child(rule(0., 0., l.w, 1.));
    let y = (h - 14.) * 0.5;
    let (message, color) = if let Some(tip) = &s.ui.value_tip {
        (tip.clone(), accent())
    } else if let Some((text, _, err)) = &s.notice {
        (text.clone(), if *err { red() } else { main() })
    } else if s.recording.is_some() {
        ("Recording keyboard · Press R to finish".into(), red())
    } else if s.busy > 0 {
        ("Working on audio & files…".into(), sub())
    } else if s.engine.is_some() && !s.silent && s.status.device.is_none() {
        (
            "No output device · Click to retry. Offline export is available.".into(),
            accent(),
        )
    } else {
        (match s.selection.panel {
            Panel::Notes if l.compact=>"Click to draw · Drag to move · Right-click to erase",
            Panel::Notes=>"Click to draw a note    ·    Drag to move or resize    ·    Right-click to erase    ·    Space to play",
            Panel::Sound=>"Drag a knob to shape the sound · Shift for fine control · Double-click to reset",
            Panel::Mix=>"Drag a fader · M to mute a channel · S to solo",
            Panel::Automation=>"Click to add a point · Drag to reshape the curve · Right-click to delete",
            Panel::History=>"Hand edits and agent changes share one undo history",
            Panel::Grid=>"Connect modules to build a new sound · A–K to play",
        }.into(),sub())
    };
    let status_w = if l.compact { 96. } else { 233. };
    foot = foot.child(
        label(message, 11.5, color)
            .w(l.w - status_w - 22.)
            .absolute(14., y)
            .on_press(|s: &mut Studio| {
                if !s.silent && s.status.device.is_none() {
                    s.start_engine();
                }
            }),
    );
    if !l.compact {
        let short = format!("{:.1} kHz", s.status.sample_rate as f32 / 1000.);
        let status = if s.silent && s.engine.is_some() {
            "Silent".into()
        } else {
            short
        };
        foot = foot
            .child(label(status, 11.5, sub()).absolute(l.w - 187., y))
            .child(glyph(&KEYS, 15., sub()).absolute(l.w - 119., (h - 15.) / 2.))
            .child(txt("A–K", 11.5, 620., sub()).absolute(l.w - 96., y));
    }
    foot.child(
        action("help", "Shortcuts & tips", 55., h - 2.)
            .gap(5.)
            .child(glyph(&HELP, 14., sub()))
            .child(label("Help", 11.5, sub()))
            .on_press(|s: &mut Studio| s.open(Modal::Help))
            .absolute(l.w - 64., 1.),
    )
}
