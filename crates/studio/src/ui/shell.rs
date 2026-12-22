use super::{
    Modal,
    controls::{Control, scrub, slider},
    icons::*,
    layout::Layout,
    live,
    style::*,
};
use crate::Studio;
use cadence_core::*;
use rune::{Cursor, El, Phase, col, el, row};

pub fn header(s: &Studio, l: Layout) -> El {
    let h = l.header;
    let edge = if l.compact { 8. } else { 16. };
    let mut body = panel(l.w, h, surface())
        .key("transport")
        .child(rule(0., h - 1., l.w, 1.));
    let wide = l.w >= 1200.;
    let left = if wide { 122. } else { 36. };
    let songbook = "Songbook · Open, import, launch clips, Audio, MIDI & Help";
    let mut brand = action("brand", songbook, left, 36.)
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
    let file = s.suggested_name();
    let filename = (file != s.project().name).then(|| format!("{file}.cadence"));
    let mut title = col().gap(1.);
    if !l.tiny {
        title = title.child(
            txt(filename.as_deref().unwrap_or("Songbook"), 10.5, 560., dim()).max_w(title_w - 26.),
        );
    }
    title =
        title.child(txt(name, if l.tiny { 12. } else { 14. }, 620., main()).max_w(title_w - 26.));
    let tip = filename.map(|name| format!("Songbook · {name} · {}", s.project().name));
    body = body.child(
        action("songbook", tip.as_deref().unwrap_or(songbook), title_w, 39.)
            .gap(5.)
            .child(title)
            .child(glyph(&CHEVRON, 13., sub()))
            .on_press(|s: &mut Studio| s.open(Modal::Songbook))
            .absolute(title_x, (h - 39.) * 0.5),
    );
    let mut undo_x = title_x + title_w + 3.;
    if l.w >= 720. {
        let (button, width) = if l.w >= 1400. {
            (
                titled(
                    "new-blank",
                    "New blank",
                    &PLUS,
                    98.,
                    sub(),
                    Studio::new_blank,
                ),
                98.,
            )
        } else if l.w >= 1320. {
            (
                titled("new-blank", "New", &PLUS, 66., sub(), Studio::new_blank)
                    .help("New blank song · Ctrl N"),
                66.,
            )
        } else {
            (
                tool(
                    "new-blank",
                    "New blank · Ctrl N",
                    &PLUS,
                    sub(),
                    Studio::new_blank,
                ),
                32.,
            )
        };
        body = body.child(button.absolute(undo_x, (h - 32.) * 0.5));
        undo_x += width + 5.;
    }
    if l.w >= 520. {
        body = body.child(
            tool(
                "find",
                "Find commands, tracks, clips or bars · Ctrl P",
                &SEARCH,
                main(),
                |s| s.open(Modal::Find),
            )
            .absolute(undo_x, (h - 32.) * 0.5),
        );
        undo_x += 34.;
    }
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
        let help = if s.session.variation().is_some() {
            format!("{name} · Keep or discard the current take first")
        } else {
            entry.map_or_else(
                || format!("{name} · No changes"),
                |e| {
                    let who = if e.author == Author::Agent {
                        "Agent"
                    } else {
                        "You"
                    };
                    format!("{name} · {who} · {}", e.label)
                },
            )
        };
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
    let compact_export = l.w < 1040.;
    let export_w = if compact_export { 32. } else { 94. };
    end -= export_w;
    let export = if compact_export {
        tool(
            "export",
            "Export WAV, FLAC, stems or MIDI · Ctrl E",
            &EXPORT,
            main(),
            |s| s.open(Modal::Export),
        )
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
    if end - left_end >= 476. {
        end -= 154.;
        body = body.child(master(s).absolute(end + 3., (h - 40.) * 0.5));
    }
    let space = end - left_end;
    let (transport, width) = transport(s, space);
    let x = ((l.w - width) * 0.5).clamp(left_end, (end - width).max(left_end));
    body.child(transport.absolute(x.round(), 0.))
}

fn master(s: &Studio) -> El {
    let control = Control::Master;
    let gain = s.project().master;
    let readout = control.format(gain);
    let width = 104.;
    let span = width - 16.;
    let pos = control.position(gain) * span;
    let fader = panel(width, 40., base())
        .key("master-volume")
        .radius(7.)
        .hover(main().alpha(0.055))
        .cursor(Cursor::ResizeEw)
        .child(txt("Master", 11., 560., sub()).absolute(7., 4.))
        .child(txt(&readout, 11., 650., main()).pin(None, Some(6.), Some(4.), None))
        .child(panel(span, 3., line()).radius(1.5).absolute(8., 27.))
        .child(panel(pos, 3., accent()).radius(1.5).absolute(8., 27.))
        .child(panel(1., 7., sub()).absolute(8. + span * control.position(1.), 25.))
        .child(panel(6., 12., main()).radius(2.).absolute(5. + pos, 22.));
    let fader = slider(fader, control, gain)
        .label("Master volume")
        .help(format!("Master volume · {readout} · Drag left / right · Shift for precision · Double-click for 0 dB"))
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Up {
                s.end_trial("Master volume", d);
                return;
            }
            if d.phase == Phase::Down {
                d.data = control.position(s.project().master);
                if d.clicks > 1 {
                    d.data = control.position(control.reset());
                } else if d.y > 19. && !d.press_mods.shift && (d.x - 8. - pos).abs() > 5. {
                    d.data = ((d.x - 8.) / span).clamp(0., 1.);
                }
            }
            let speed = if d.press_mods.shift { 0.1 } else { 1. };
            let value = control.value(d.data + d.dx / span * speed);
            if (value - s.project().master).abs() > 1e-6 {
                s.trial(&[Edit::Master { gain: value }]);
            }
            s.ui.value_tip = Some(format!("Master volume   {}", control.format(value)));
        });
    let peak = col()
        .key("master-meter")
        .size(38., 40.)
        .center()
        .gap(5.)
        .help("Stereo output peaks · Adjust Master to the left")
        .child(label("Peak", 10.5, dim()))
        .child(live::horizontal(s, 36., mint()));
    row().size(148., 40.).gap(6.).child(fader).child(peak)
}

fn transport(s: &Studio, space: f32) -> (El, f32) {
    let p = s.project();
    let timeline = s.timeline();
    let bar_digits = (timeline.measure(timeline.length).index + 1)
        .ilog10()
        .max(1)
        + 1;
    let pulse_digits = timeline
        .conductor
        .meters()
        .iter()
        .map(|meter| meter.numerator.ilog10() + 1)
        .max()
        .unwrap_or(1);
    let digits = bar_digits + pulse_digits + 1;
    let wanted = digits.saturating_sub(5) as f32 * 7.;
    let stacked = space >= 291. && space < 291. + wanted;
    let space = if stacked { space + 28. } else { space };
    let extra = wanted.min((space - 291.).max(0.));
    let space = space - extra;
    let large = space >= 397.;
    let full = space >= 432.;
    let size = if large { 40. } else { 34. };
    let mut cluster = row().h_full().center_y().gap(3.);
    let mut width = 0.;
    let mut add = |child: El, w: f32| {
        cluster = std::mem::replace(&mut cluster, el()).child(child);
        width += w + 3.;
    };
    if large {
        add(
            tool("home", "Go to start · Home", &HOME, sub(), Studio::go_home),
            32.,
        );
    }
    add(
        tool("stop", "Stop and rewind", &STOP, main(), |s| {
            s.act(Command::Stop);
            s.follow_playhead();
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
        action(
            "record",
            "Record keys · R  |  Right-click for inputs",
            32.,
            32.,
        )
        .radius(16.)
        .fill(if recording { red().alpha(0.2) } else { clear() })
        .child(glyph(
            if recording { &STOP } else { &DOT },
            if recording { 13. } else { 17. },
            red(),
        ))
        .on_secondary_press(|s: &mut Studio, _, _| s.open(Modal::Input))
        .on_press(move |s: &mut Studio| {
            s.act(Command::Record {
                enabled: !recording,
            })
        }),
        32.,
    );
    if space >= 313. {
        add(
            action(
                "record-options",
                "Play & record · MIDI and audio inputs · Ctrl I",
                19.,
                30.,
            )
            .child(glyph(&CHEVRON, 13., sub()))
            .on_press(|s: &mut Studio| s.open(Modal::Input)),
            19.,
        );
    }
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
    if space >= 322. {
        add(
            el().size(if large { 8. } else { 6. }, 24.)
                .center()
                .child(panel(1., 22., line())),
            if large { 8. } else { 6. },
        );
    }
    let pos_w = if large { 74. } else { 61. } + extra;
    if space >= 291. {
        let size =
            ((pos_w - 7.) / (0.69 * digits as f32 + 0.68)).min(if large { 18. } else { 15. });
        let readout = txt("01.1.1", size, 620., main())
            .key("clock")
            .w(pos_w - 7.)
            .live_text(&s.ui.live.position);
        add(
            action(
                "time",
                "Bars · pulses · subdivisions. Click to go to a position",
                pos_w,
                34.,
            )
            .child(readout)
            .on_press(Studio::open_position),
            pos_w,
        );
    }
    let tempo_w = if large {
        83.
    } else if stacked {
        36.
    } else {
        64.
    };
    let bpm = txt(
        format!("{:.0}", p.bpm),
        if large { 15. } else { 13. },
        650.,
        main(),
    );
    let bpm = if p.conductor.tempos().is_empty() {
        bpm
    } else {
        bpm.w(if large { 32. } else { 27. })
            .live_text(&s.ui.live.tempo)
    };
    let tempo = if stacked { col() } else { row() }
        .key("tempo")
        .size(tempo_w, 32.)
        .radius(6.)
        .fill(base())
        .center()
        .gap(if stacked { 0. } else { 4. })
        .hover(raised())
        .child(bpm)
        .child(txt("BPM", 10.5, 600., sub()));
    let tempo = scrub(tempo, Control::Bpm, p.bpm as f32);
    add(
        if p.conductor.tempos().is_empty() {
            tempo
        } else {
            tempo.help(format!(
                "Current BPM · Drag to change opening tempo ({:.1} BPM)",
                p.bpm
            ))
        },
        tempo_w,
    );
    add(
        action(
            "tempo-options",
            "Tempo & meter · Open the conductor",
            18.,
            32.,
        )
        .child(glyph(&CHEVRON, 14., sub()))
        .on_press(Studio::open_conductor),
        18.,
    );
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
    let cue_w = if l.tiny { 78. } else { 155. };
    let text_w = (l.w - x - controls_w - cue_w - 22.).max(50.);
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
    if let Some(cue) = &s.cue
        && let Some(report) = &cue.melody
    {
        let count = report["notes"].as_u64().unwrap_or_default() as usize;
        let check = cue.tentative.len();
        let title = if text_w < 168. {
            "Melody".into()
        } else if text_w < 385. {
            format!("Melody  ·  {}", note_count(count))
        } else {
            format!("{name}   ·   {}", note_count(count))
        };
        let mut details = action(
            "melody-review",
            "Melody details · Pitch clarity and notes to check",
            text_w,
            28.,
        )
        .gap(9.)
        .child(txt(title, 13., 620., main()))
        .child(glyph(&DOWN, 12., sub()))
        .on_press(|s: &mut Studio| s.open(Modal::Melody));
        if check > 0 && text_w > 544. {
            details = details.child(txt(
                format!("{check} in orange to check"),
                12.,
                610.,
                accent(),
            ));
        }
        bar = bar.child(details.child(el().grow(1.)).absolute(x, y));
    } else {
        bar = bar.child(
            txt(name, 13., 620., main())
                .w(text_w)
                .absolute(x, (h - 16.) / 2.),
        );
    }
    let mut x = l.w - controls_w;
    if let Some(cue) = &s.cue {
        let active = cue.active();
        let label = if active {
            "Return".to_owned()
        } else if l.tiny {
            "Hear".to_owned()
        } else {
            cue.label()
        };
        let tip = if active {
            "Return to the previous playhead and loop".to_owned()
        } else {
            format!(
                "{} on repeat · A/B stays in time · No project edits",
                cue.label()
            )
        };
        bar = bar.child(
            action("cue-variation", &tip, cue_w, 28.)
                .fill(if active { lilac() } else { lilac().alpha(0.12) })
                .gap(6.)
                .child(glyph(
                    if active { &BACK } else { &REPEAT },
                    15.,
                    if active { ink() } else { lilac() },
                ))
                .child(txt(label, 12., 610., if active { ink() } else { main() }))
                .on_press(move |s: &mut Studio| s.act(Command::Cue { enabled: !active }))
                .absolute(x - cue_w - 12., y),
        );
    }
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

pub fn compact_error(text: &str, l: Layout) -> El {
    let w = (l.w - 24.).min(520.);
    col()
        .key("compact-error")
        .w(w)
        .padding(8.)
        .fill(c(0x292126))
        .border(1., red().alpha(0.45))
        .radius(7.)
        .child(txt(text, 12., 600., red()).w(w - 16.).wrap_anywhere())
        .pin(Some((l.w - w) * 0.5), None, None, Some(6.))
        .inert()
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
    } else if s.missing_output() {
        (
            "No output device · Click to retry · Ctrl I for Audio setup".into(),
            accent(),
        )
    } else if s.multiple_clips() && s.ui.modal.is_none() {
        let count = s.selection.clips.len();
        (
            if l.compact {
                format!("{count} clips · Alt-drag to copy · M to mute")
            } else {
                format!(
                    "{count} clips   ·   Drag to move   ·   Alt-drag to copy   ·   M to mute   ·   Right-click for tools"
                )
            },
            accent(),
        )
    } else if s.ui.navigation.hovered && s.ui.modal.is_none() {
        let fitted = s.ui.beats >= s.timeline().length - 1e-6;
        let hint = if fitted && l.compact {
            "Whole song visible · Back or + to zoom in and pan"
        } else if fitted {
            s.pan_hint()
        } else if l.compact {
            "Middle-drag to pan · Ctrl + wheel to zoom"
        } else {
            "Wheel over clips for time, headers for tracks · Middle-drag to pan · Ctrl + wheel to zoom · Ctrl-drag to select"
        };
        (hint.into(), sub())
    } else if let Some(tip) = &s.ui.focus_tip {
        (tip.clone(), sub())
    } else if let Some(hint) = s.ui.curves.hint(s.selection.panel) {
        (hint.into(), sub())
    } else {
        (match s.selection.panel {
            Panel::Notes if s.audio_clip() && l.compact=>"Edges trim · Dots fade · Alt-drag to slip · Click to cue",
            Panel::Notes if s.audio_clip()=>"Drag the edges to trim   ·   Dots shape fades   ·   Alt-drag to slip   ·   Click the waveform to cue",
            Panel::Notes if s.using_steps()=>"Click to toggle · Drag across to paint or erase · Drag up for strength · Shift to select",
            Panel::Notes if s.ui.clip_focus && l.compact=>"Clip · Arrows to move · Shift Left / Right to resize",
            Panel::Notes if s.ui.clip_focus=>"Clip   ·   Arrows to move   ·   Shift Left / Right to resize   ·   Ctrl C / X / V to copy, cut or paste",
            Panel::Notes if !s.selection.notes.is_empty() && l.compact=>"Arrows to move · Shift to resize or jump an octave",
            Panel::Notes if !s.selection.notes.is_empty()=>"Arrows to move   ·   Alt for fine timing   ·   Shift to resize or jump an octave   ·   Ctrl C / X / V to copy, cut or paste",
            Panel::Notes if l.compact=>"Click to draw · Drag to move · Right-click to erase",
            Panel::Notes=>"Click to draw    ·    Drag to move or resize    ·    Shift-drag to select    ·    Right-click to erase    ·    Space to play",
            Panel::Sound=>"Drag a knob to shape the sound · Shift for fine control · Double-click to reset",
            Panel::Mix if l.compact=>"Drag faders · Lilac opens automation",
            Panel::Mix=>"Drag faders to mix · M mutes, S solos · Click lilac controls to edit their automation",
            Panel::Automation=>"Click to add a point · Drag to reshape the curve · Right-click to delete",
            Panel::History=>"Hand edits and agent changes share one undo history",
            Panel::Grid=>"Connect modules to build a new sound · A–K to play",
        }.into(),sub())
    };
    let status_w = if l.compact { 143. } else { 249. };
    let extensions_w = if l.compact { 30. } else { 98. };
    let mut extensions = action(
        "extensions",
        "Extensions · Try Cadenza tools on a clip",
        extensions_w,
        h - 2.,
    )
    .gap(6.)
    .child(glyph(&EXTENSIONS, 15., lilac()))
    .on_press(Studio::open_extensions);
    if !l.compact {
        extensions = extensions.child(label("Extensions", 11.5, sub()));
    }
    let tools_x = l.w - status_w - extensions_w;
    foot = foot.child(extensions.absolute(tools_x, 1.));
    foot = foot.child(
        label(message, 11.5, color)
            .key("status-message")
            .w(tools_x - 22.)
            .absolute(14., y)
            .on_press(|s: &mut Studio| {
                if s.missing_output() {
                    s.retry_audio();
                }
            }),
    );
    if !l.compact {
        let short = format!("{:.1} kHz", s.status.sample_rate as f32 / 1000.);
        let status = if s.audio.opening() {
            "Connecting".into()
        } else if s.missing_output() {
            "No output".into()
        } else if s.silent && s.engine.is_some() {
            "Silent".into()
        } else {
            short
        };
        foot = foot.child(
            action(
                "output-rate",
                "Audio setup · Devices, latency and channels",
                88.,
                h,
            )
            .gap(5.)
            .child(glyph(&VOLUME, 14., sub()))
            .child(label(status, 11.5, sub()))
            .absolute(l.w - 244., 0.)
            .on_press(|s: &mut Studio| s.open(Modal::AudioSetup)),
        );
    }
    let midi = s.midi_input.connected().is_some();
    let key_text = if midi {
        "MIDI".to_owned()
    } else if l.compact {
        "A–K".to_owned()
    } else {
        format!("A–K  C{}", s.ui.octave)
    };
    let kw = if l.compact { 62. } else { 81. };
    foot.child(
        action(
            "open-inputs",
            "Keyboard and input settings · Ctrl I",
            kw,
            h - 2.,
        )
        .gap(6.)
        .child(glyph(&KEYS, 15., if midi { mint() } else { sub() }))
        .child(txt(key_text, 11.5, 620., sub()))
        .on_press(|s: &mut Studio| s.open(Modal::Input))
        .absolute(l.w - 71. - kw, 1.),
    )
    .child(
        action("help", "Shortcuts & tips", 55., h - 2.)
            .gap(5.)
            .child(glyph(&HELP, 14., sub()))
            .child(label("Help", 11.5, sub()))
            .on_press(|s: &mut Studio| s.open(Modal::Help))
            .absolute(l.w - 64., 1.),
    )
}
