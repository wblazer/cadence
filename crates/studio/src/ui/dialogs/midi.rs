use super::*;
use crate::ui::controls::Control;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Play,
    Learn,
    Output,
}

#[derive(Default)]
pub(super) struct State {
    page: Page,
    manual: bool,
    cc: u8,
    channel: u8,
}

pub(super) fn view(s: &Studio, w: f32) -> El {
    let page = s.ui.dialog.midi.page;
    let mut tabs = line_of(w);
    for (key, name, tab) in [
        ("play", "Input", Page::Play),
        ("learn", "MIDI Learn", Page::Learn),
        ("send", "Output", Page::Output),
    ] {
        tabs = tabs.child(option(
            format!("midi-{key}"),
            name,
            (w - 14.) / 3.,
            tab == page,
            accent(),
            move |s| {
                s.ui.dialog.midi.page = tab;
                s.midi_input.learn = None;
            },
        ));
    }
    let page = match page {
        Page::Play => input(s, w),
        Page::Learn => learn(s, w),
        Page::Output => output(s, w),
    };
    body(w).child(tabs).child(page).child(divider(w)).child(
        line_of(w)
            .child(chip(
                "back-inputs",
                "Play & record",
                120.,
                raised(),
                main(),
                |s| s.open(Modal::Input),
            ))
            .child(el().grow(1.))
            .child(primary("midi-done", "Done", 88., Studio::dismiss)),
    )
}

fn activity(s: &Studio, w: f32) -> El {
    let input = &s.midi_input;
    let name = input.connected().unwrap_or(if s.silent {
        "Silent mode"
    } else {
        "Not connected"
    });
    let status = if !input.activity.is_empty() {
        input.activity.as_str()
    } else if input.connected().is_some() {
        "Play a key or move a control"
    } else if s.silent {
        "Hardware is disabled"
    } else {
        "Choose an input to play"
    };
    let color = if input.connected().is_some() {
        mint()
    } else {
        dim()
    };
    line_of(w)
        .h(49.)
        .radius(7.)
        .fill(base())
        .px(12.)
        .child(glyph(&DOT, 9., color))
        .child(
            col()
                .gap(2.)
                .child(txt(name, 12., 640., color).max_w(w - 160.))
                .child(label(status, 12., main()).max_w(w - 154.)),
        )
        .child(el().grow(1.))
        .child(if input.connected().is_some() {
            chip(
                "disconnect-midi",
                "Disconnect",
                102.,
                raised(),
                main(),
                Studio::disconnect_midi,
            )
        } else if s.silent {
            glyph(&KEYS, 20., dim())
        } else if input.busy() {
            txt("Looking…", 12., 560., sub())
        } else {
            chip(
                "refresh-midi",
                if input.scanned() {
                    "Refresh"
                } else {
                    "Find inputs"
                },
                102.,
                mint().alpha(0.14),
                mint(),
                |s| {
                    s.ui.dialog.midi.page = Page::Play;
                    s.refresh_midi()
                },
            )
        })
}

fn route(s: &mut Studio, channel: Option<u8>, track: Option<u64>, clip: Option<u64>) {
    s.edit(
        "Route MIDI keyboard",
        vec![Edit::MidiRoute {
            channel,
            track,
            clip,
        }],
    );
}

fn channels(w: f32, active: Option<u8>, select: fn(&mut Studio, u8)) -> El {
    let mut picker = col().w(w).gap(5.);
    for row in 0..2 {
        let mut strip = line_of(w).gap(5.);
        for ch in row * 8 + 1..=row * 8 + 8 {
            strip = strip.child(
                option(
                    format!("midi-ch-{ch}"),
                    &ch.to_string(),
                    (w - 35.) / 8.,
                    active == Some(ch),
                    mint(),
                    move |s| select(s, ch),
                )
                .help(format!("MIDI channel {ch}")),
            );
        }
        picker = picker.child(strip);
    }
    picker
}

fn input(s: &Studio, w: f32) -> El {
    let m = &s.midi_input;
    let p = s.session.project();
    let setup = &p.midi;
    let mut list = body(w).child(activity(s, w));
    if m.connected().is_some() {
        list = list.child(keys(s, w));
    }
    if let Some(error) = m.error() {
        list = list.child(info(error, w));
    }
    if !s.silent && !m.busy() && m.connected().is_none() {
        if m.scanned() && m.ports().is_empty() {
            list = list.child(info(
                "No inputs found. Plug in a keyboard, then refresh.",
                w,
            ));
        }
        for (i, name) in m.ports().iter().enumerate() {
            list = list.child(
                command_row(format!("port-{i}"), name, &KEYS, main(), w, move |s| {
                    s.connect_midi(i)
                })
                .fill(raised())
                .help(format!("Connect input · {name}")),
            );
        }
    }
    let pin = setup.track.is_some();
    let target = s.midi_target().and_then(|id| p.track(id));
    let clip = s
        .midi_record_target()
        .ok()
        .map(|(_, c)| c)
        .filter(|c| c.audio.is_none());
    let dest = target.map_or("Select a track", |t| t.name.as_str());
    let color = target.map_or_else(accent, |t| lane(t.color));
    let track = s.selection.track;
    let chosen = s.clip().filter(|c| c.audio.is_none()).map(|c| c.id);
    let channel = setup.channel;
    let locked = s.recording.is_some() || s.session.variation().is_some();
    let mut destination = line_of(w).child(
        col()
            .gap(3.)
            .child(heading(if pin {
                "Pinned track"
            } else {
                "Following selection"
            }))
            .child(txt(dest, 16., 650., color).max_w(w - 220.)),
    );
    destination = destination.child(el().grow(1.));
    if !locked {
        if pin {
            destination = destination.child(chip(
                "unpin-midi",
                "Follow",
                77.,
                raised(),
                main(),
                move |s| route(s, channel, None, None),
            ));
        }
        if track.is_some() && (!pin || (track, chosen) != (setup.track, setup.clip)) {
            destination = destination.child(
                chip(
                    "pin-midi",
                    "Pin here",
                    92.,
                    color.alpha(0.13),
                    color,
                    move |s| route(s, channel, track, chosen),
                )
                .help("Lock the keyboard and R to the selected track and MIDI clip"),
            );
        }
    }
    list = list.child(destination);
    let mut rec = line_of(w)
        .child(
            txt(
                clip.map_or_else(
                    || "Choose a MIDI clip".into(),
                    |c| format!("Take · {}", c.name),
                ),
                13.,
                550.,
                main(),
            )
            .max_w(w - 136.),
        )
        .child(el().grow(1.));
    if s.recording.is_some() || (clip.is_some() && !locked) {
        rec = rec.child(chip(
            "midi-record",
            if s.recording.is_some() {
                "Finish take"
            } else {
                "Record · R"
            },
            119.,
            red().alpha(0.13),
            red(),
            |s| {
                s.dismiss();
                s.act(Command::Record {
                    enabled: s.recording.is_none(),
                });
            },
        ));
    }
    list = list.child(rec).child(divider(w));
    if locked {
        list = list.child(info("Finish the take to change MIDI settings.", w));
    } else {
        let (track, clip) = (setup.track, setup.clip);
        list = list
            .child(
                line_of(w)
                    .child(heading("Performance channel"))
                    .child(el().grow(1.))
                    .child(option(
                        "midi-omni",
                        "Omni · All",
                        100.,
                        channel.is_none(),
                        mint(),
                        move |s| route(s, None, track, clip),
                    )),
            )
            .child(channels(w, channel, |s, ch| {
                let setup = &s.session.project().midi;
                route(s, Some(ch), setup.track, setup.clip)
            }));
    }
    if let Some(c) = clip
        && !c.performance.is_empty()
    {
        let id = c.id;
        let mut line = line_of(w)
            .child(txt(
                format!("{} expression points", c.performance.len()),
                12.,
                600.,
                mint(),
            ))
            .child(el().grow(1.));
        if !locked {
            line = line.child(chip(
                "clear-performance",
                "Clear expression",
                141.,
                raised(),
                main(),
                move |s| {
                    s.edit(
                        "Clear expression",
                        vec![Edit::Performance {
                            clip: id,
                            points: vec![],
                        }],
                    )
                },
            ));
        }
        list = list.child(line);
    }
    list.child(
        col()
            .gap(2.)
            .child(info("Sustain extends notes. Bend range: ±2 semitones.", w))
            .child(info(
                "Moving wheels, pressure, CC11 or CC74 replaces clip expression.",
                w,
            )),
    )
}

fn keys(s: &Studio, w: f32) -> El {
    let mut keys = [None; 128];
    let mut names = vec![];
    for (_, pitch, velocity, sustained) in s.midi_notes() {
        keys[pitch as usize] = Some((velocity, sustained));
        names.push(pitch_name(pitch));
    }
    let mut face = rune::Shape::new();
    let step = w / 75.;
    for black in [false, true] {
        let mut index = 0;
        for (pitch, voice) in keys.into_iter().enumerate() {
            let sharp = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
            if sharp == black {
                let color = if let Some((v, held)) = voice {
                    if held {
                        lilac()
                    } else {
                        mint().alpha(0.5 + v * 0.5)
                    }
                } else if sharp {
                    base()
                } else if pitch == 60 {
                    main()
                } else {
                    c(0x7a7981)
                };
                let (x, width, h) = if sharp {
                    ((index as f32 - 0.35) * step, 0.7 * step, 14.)
                } else {
                    (index as f32 * step, step - 1., 24.)
                };
                face = face.rounded_rect([x, 0., width, h], 1., color);
            }
            if !sharp {
                index += 1;
            }
        }
    }
    col()
        .gap(6.)
        .w(w)
        .child(rune::canvas(face).size(w, 24.).inert())
        .child(
            line_of(w)
                .child(
                    label(
                        if names.is_empty() {
                            "Play your keyboard".into()
                        } else {
                            names.join("  ")
                        },
                        12.,
                        mint(),
                    )
                    .max_w(w - 135.),
                )
                .child(el().grow(1.))
                .child(label(
                    if s.midi_input.pedal_down() {
                        "Sustain · On"
                    } else {
                        "Sustain · Off"
                    },
                    12.,
                    if s.midi_input.pedal_down() {
                        lilac()
                    } else {
                        sub()
                    },
                )),
        )
}

fn learn(s: &Studio, w: f32) -> El {
    let state = &s.ui.dialog.midi;
    let setup = &s.session.project().midi;
    let manual = state.manual || s.silent;
    let mut page = body(w).child(activity(s, w));
    if let Some(t) = s.track() {
        let track = t.id;
        let mut heading = line_of(w)
            .child(txt(format!("Map to · {}", t.name), 14., 650., lane(t.color)).max_w(w - 130.))
            .child(el().grow(1.));
        if !s.silent {
            heading = heading.child(option(
                "manual-midi",
                "Manual CC",
                112.,
                manual,
                lilac(),
                |s| {
                    s.ui.dialog.midi.manual = !s.ui.dialog.midi.manual;
                    s.midi_input.learn = None;
                },
            ));
        }
        page = page.child(heading);
        let (channel, cc) = (state.channel + 1, state.cc);
        if manual {
            page = page.child(manual_source(w, channel, cc));
        }
        if s.recording.is_some() || s.session.variation().is_some() {
            page = page.child(info(
                "Finish the take before changing controller assignments.",
                w,
            ));
        } else {
            let message = if let Some((_, param)) = s.midi_input.learn {
                format!(
                    "Move a knob or fader for {}. Click the control again to cancel.",
                    param.name()
                )
            } else if manual {
                "Choose a channel and CC, then click a target.".into()
            } else if s.midi_input.connected().is_none() {
                "Connect an input or choose Manual CC to map without hardware.".into()
            } else {
                "Click a target, then move the knob or fader you want to use.".into()
            };
            page = page.child(info(message, w));
            let mut bank = col().w(w).gap(6.);
            for group in Param::ALL.chunks(3) {
                let mut strip = line_of(w).gap(6.);
                for &param in group {
                    let control = Control::Track(track, param);
                    let (value, _, auto) = control.display(s, lilac());
                    let selected = s.midi_input.learn == Some((track, param));
                    let learned = setup
                        .mappings
                        .iter()
                        .find(|m| m.track == track && m.param == param);
                    let width = (w - 12.) / 3.;
                    let color = if selected {
                        accent()
                    } else if learned.is_some() {
                        mint()
                    } else {
                        lilac()
                    };
                    let status = if auto {
                        "Auto".into()
                    } else if selected {
                        "Listening…".into()
                    } else if let Some(m) = learned {
                        format!("CC {}", m.cc)
                    } else {
                        control.format(value)
                    };
                    let name = control.name();
                    let cell = action(
                        format!("learn-{param:?}"),
                        &format!("Learn {name}"),
                        width,
                        48.,
                    )
                    .fill(if selected {
                        color.alpha(0.16)
                    } else {
                        raised()
                    })
                    .child(
                        col()
                            .w(width - 18.)
                            .gap(4.)
                            .child(
                                line_of(width - 18.)
                                    .gap(3.)
                                    .child(txt(name, 12., 600., main()).max_w(width - 64.))
                                    .child(el().grow(1.))
                                    .child(txt(status, 11., 600., color).max_w(width * 0.46)),
                            )
                            .child(
                                panel(width - 18., 3., line()).radius(1.5).child(
                                    rule(0., 0., (width - 18.) * control.position(value), 3.)
                                        .fill(color)
                                        .radius(1.5),
                                ),
                            ),
                    )
                    .on_press(move |s: &mut Studio| {
                        if manual {
                            s.edit(
                                format!("Map CC {cc} · {name}"),
                                vec![Edit::MidiLearn {
                                    channel,
                                    cc,
                                    track: Some(track),
                                    param: Some(param),
                                }],
                            );
                        } else if s.midi_input.connected().is_some() {
                            s.midi_input.learn = (!selected).then_some((track, param));
                        } else {
                            s.error("Choose an input or switch to Manual CC first.");
                        }
                    });
                    strip = strip.child(cell);
                }
                bank = bank.child(strip);
            }
            page = page.child(bank);
        }
    }
    page = page.child(
        col()
            .gap(2.)
            .child(info(
                "Move through the current value to take control without a jump.",
                w,
            ))
            .child(info("Automation and recording take priority.", w)),
    );
    if !setup.mappings.is_empty() {
        page = page
            .child(divider(w))
            .child(heading("Saved with this song"));
    }
    for &m in &setup.mappings {
        let Some(t) = s.project().track(m.track) else {
            continue;
        };
        let mut line = line_of(w)
            .child(txt(format!("Ch {} · CC {}", m.channel, m.cc), 12., 640., mint()).w(104.))
            .child(
                txt(
                    format!("{} · {}", t.name, m.param.name()),
                    12.5,
                    560.,
                    lane(t.color),
                )
                .max_w(w - 218.),
            )
            .child(el().grow(1.));
        if s.recording.is_none() && s.session.variation().is_none() {
            line = line.child(chip(
                format!("forget-{}-{}", m.channel, m.cc),
                "Forget",
                81.,
                raised(),
                sub(),
                move |s| {
                    s.midi_input.learn = None;
                    s.edit(
                        "Forget controller",
                        vec![Edit::MidiLearn {
                            channel: m.channel,
                            cc: m.cc,
                            track: None,
                            param: None,
                        }],
                    );
                },
            ));
        }
        page = page.child(line);
    }
    page
}

fn manual_source(w: f32, ch: u8, cc: u8) -> El {
    let step = |delta: i16| {
        move |s: &mut Studio| {
            let m = &mut s.ui.dialog.midi;
            let next = (m.cc as i16 + delta).rem_euclid(120);
            m.cc = if next == 64 {
                (64 + delta.signum()) as u8
            } else {
                next as u8
            };
        }
    };
    line_of(w)
        .gap(4.)
        .child(tool(
            "channel-prev",
            "Previous channel",
            &BACK,
            sub(),
            |s| s.ui.dialog.midi.channel = (s.ui.dialog.midi.channel + 15) % 16,
        ))
        .child(txt(format!("Ch {ch}"), 13., 630., lilac()).w(44.))
        .child(tool("channel-next", "Next channel", &NEXT, sub(), |s| {
            s.ui.dialog.midi.channel = (s.ui.dialog.midi.channel + 1) % 16
        }))
        .child(el().grow(1.))
        .child(chip("cc-back", "−10", 42., raised(), sub(), step(-10)))
        .child(tool("cc-prev", "Previous CC", &BACK, sub(), step(-1)))
        .child(txt(format!("CC {cc}"), 13., 630., lilac()).w(54.))
        .child(tool("cc-next", "Next CC", &NEXT, sub(), step(1)))
        .child(chip("cc-skip", "+10", 42., raised(), sub(), step(10)))
}

fn output(s: &Studio, w: f32) -> El {
    let hw = &s.midi_input.output;
    let mut page = body(w);
    let id = hw.track().or(s.selection.track);
    let Some(t) = id.and_then(|id| s.project().track(id)) else {
        return page.child(info("Select a track first.", w));
    };
    let track = t.id;
    page = page.child(
        line_of(w)
            .child(glyph(&NOTES, 18., lane(t.color)))
            .child(txt(&t.name, 15., 640., main()).max_w(w - 132.))
            .child(el().grow(1.))
            .child(txt(format!("Ch {}", hw.channel()), 14., 640., mint())),
    );
    if let Some(error) = &hw.error {
        page = page.child(txt(error, 12.5, 570., red()).w(w).wrap());
    }
    if hw.track().is_some() {
        page = page.child(
            line_of(w)
                .child(
                    txt(hw.connected().unwrap_or("Connecting…"), 13., 640., mint()).max_w(w - 128.),
                )
                .child(el().grow(1.))
                .child(chip(
                    "out-disconnect",
                    "Disconnect",
                    106.,
                    raised(),
                    main(),
                    |s| s.midi_input.output.disconnect(),
                )),
        );
    } else {
        page = page.child(channels(w, Some(hw.channel()), |s, ch| {
            s.midi_input.output.channel = ch - 1
        }));
    }
    page = page.child(
        line_of(w)
            .child(option(
                "midi-thru",
                if hw.thru {
                    "Live thru · On"
                } else {
                    "Live thru · Off"
                },
                131.,
                hw.thru,
                mint(),
                |s| {
                    let out = &mut s.midi_input.output;
                    if out.thru {
                        out.panic();
                    }
                    out.thru = !out.thru;
                },
            ))
            .child(info("Also send live keys. Avoid MIDI feedback.", w - 138.)),
    );
    page = page.child(divider(w)).child(
        col()
            .gap(2.)
            .child(info(
                "Play this track on an external instrument alongside Cadence.",
                w,
            ))
            .child(info("Mute and solo apply. No program changes or clock.", w)),
    );
    if s.silent {
        return page.child(info("Hardware is disabled in silent mode.", w));
    }
    if hw.track().is_none() {
        if hw.busy() {
            return page.child(heading("Looking for outputs…"));
        }
        page = page.child(
            line_of(w)
                .child(heading("Click a port to start sending"))
                .child(el().grow(1.))
                .child(chip(
                    "refresh-out",
                    if hw.scanned {
                        "Refresh"
                    } else {
                        "Find outputs"
                    },
                    118.,
                    mint().alpha(0.13),
                    mint(),
                    Studio::scan_outputs,
                )),
        );
        if hw.scanned && hw.ports().next().is_none() {
            page = page.child(info(
                "No outputs found. Connect your instrument and refresh.",
                w,
            ));
        }
        for (i, name) in hw.ports().enumerate() {
            page = page.child(
                command_row(
                    format!("out-port-{i}"),
                    &format!("{} · {name}", i + 1),
                    &ARROW,
                    mint(),
                    w,
                    move |s| s.connect_output(i, track),
                )
                .fill(raised()),
            );
        }
    }
    page.child(info(
        "Switching songs closes this port. Only connect gear you control.",
        w,
    ))
}
