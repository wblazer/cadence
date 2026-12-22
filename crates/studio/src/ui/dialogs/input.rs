use super::*;

pub(super) fn options(s: &Studio, w: f32) -> El {
    let recording = s.recording.is_some();
    let clip = s.clip().map_or("Select a clip", |c| c.name.as_str());
    let octave = s.ui.octave;
    let keys = line_of(w)
        .child(heading("Computer keyboard"))
        .child(el().grow(1.))
        .child(
            tool("octave-down", "Lower octave · Z", &MINUS, main(), |s| {
                s.set_octave(s.ui.octave - 1)
            })
            .fill(raised()),
        )
        .child(txt(format!("C{octave}"), 14., 630., main()).w(31.))
        .child(
            tool("octave-up", "Raise octave · X", &PLUS, main(), |s| {
                s.set_octave(s.ui.octave + 1)
            })
            .fill(raised()),
        );
    let mut keyboard = panel(w, 65., base()).radius(6.).clip_rounded(6.);
    let width = (w - 4.) / 10.;
    for black in [false, true] {
        let mut index = 0;
        for (i, key) in "AWSEDFTGYHUJKOLP".chars().enumerate() {
            let semitone = (i % 12) as i16;
            let sharp = matches!(semitone, 1 | 3 | 6 | 8 | 10);
            if !sharp {
                index += 1;
            }
            if black != sharp {
                continue;
            }
            let pitch = (((octave as i16 + 1) * 12) + i as i16).clamp(0, 127) as u8;
            let (key_w, key_h, x) = if sharp {
                (width * 0.61, 36., (index as f32 - 0.305) * width)
            } else {
                (width - 1., 60., (index - 1) as f32 * width)
            };
            let key = action(format!("input-key-{i}"), &pitch_name(pitch), key_w, key_h)
                .fill(if sharp { base() } else { main() })
                .radius(3.)
                .child(
                    txt(
                        key.to_string(),
                        11.,
                        650.,
                        if sharp { main() } else { ink() },
                    )
                    .absolute((key_w - 8.) * 0.5, key_h - 17.),
                )
                .on_drag(move |s: &mut Studio, d, tx| {
                    tx.instant();
                    match d.phase {
                        rune::Phase::Down => s.key_down(pitch, 0.82),
                        rune::Phase::Up => s.key_up(pitch),
                        _ => (),
                    }
                });
            keyboard = keyboard.child(key.absolute(2. + x, 2.));
        }
    }
    let mut content=body(w).child(keys).child(keyboard)
        .child(info("Use A–K for white keys, W E T Y U for black keys. Z and X move an octave. Press R to record into the selected clip.",w))
        .child(line_of(w)
            .child(heading(format!("Clip · {clip}")).max_w(w-162.)).child(el().grow(1.))
            .child(primary("toggle-rec",if recording{"Finish take"}else{"Record notes"},136.,|s|{
                s.dismiss();s.act(Command::Record{enabled:s.recording.is_none()});
            })))
        .child(divider(w))
        .child(command_row("midi-picker","MIDI keyboard…",&KEYS,main(),w,|s|s.open(Modal::Midi)).fill(raised()));
    if let Some(name) = s.midi_input.connected() {
        content = content.child(txt(format!("Connected · {name}"), 12., 570., mint()).w(w));
    }
    let metronome = s.project().metronome;
    content.child(divider(w)).child(
        line_of(w)
            .child(option(
                "count-click",
                "Metronome",
                112.,
                metronome,
                accent(),
                move |s| {
                    s.edit(
                        "Metronome",
                        vec![Edit::Metronome {
                            enabled: !metronome,
                        }],
                    )
                },
            ))
            .child(chip(
                "panic",
                "All notes off",
                116.,
                raised(),
                main(),
                |s| s.act(Command::Panic),
            ))
            .child(el().grow(1.))
            .child(primary("inputs-done", "Done", 85., Studio::dismiss)),
    )
}

pub(super) fn midi(s: &Studio, w: f32) -> El {
    let enabled = !s.silent && s.engine.is_some();
    let active = s.midi_input.connected();
    let mut list=body(w).child(info("Choose one input for the selected track. Notes, velocity and sustain feed the same live keyboard and recording controls.",w));
    if !enabled {
        list = list.child(info("MIDI devices stay disconnected in silent mode.", w));
    } else if s.midi_input.busy() {
        list = list.child(heading("Looking for a MIDI device…"));
    } else if let Some(message) = s.midi_input.error() {
        list = list.child(txt(message, 12., 560., red()).w(w).wrap());
    } else if s.midi_input.scanned() && s.midi_input.ports().is_empty() {
        list = list.child(info(
            "No inputs found. Plug in your keyboard, then refresh.",
            w,
        ));
    }
    if let Some(name) = active {
        list = list
            .child(
                txt(format!("Connected · {name}"), 13., 630., mint())
                    .w(w)
                    .wrap(),
            )
            .child(chip(
                "disconnect-midi",
                "Disconnect",
                112.,
                raised(),
                main(),
                Studio::disconnect_midi,
            ));
    }
    if enabled {
        for (i, name) in s.midi_input.ports().iter().enumerate() {
            let selected = active == Some(name.as_str());
            list = list.child(
                command_row(
                    format!("port-{i}"),
                    name,
                    if selected { &CHECK } else { &KEYS },
                    if selected { mint() } else { main() },
                    w,
                    move |s| s.connect_midi(i),
                )
                .fill(raised()),
            );
        }
    }
    let mut line = line_of(w).child(chip("back-inputs", "Inputs", 76., raised(), main(), |s| {
        s.open(Modal::Input)
    }));
    if enabled {
        line = line.child(chip(
            "refresh-midi",
            "Refresh",
            86.,
            raised(),
            main(),
            Studio::refresh_midi,
        ));
    }
    list.child(divider(w))
        .child(
            line.child(el().grow(1.))
                .child(primary("midi-done", "Done", 88., Studio::dismiss)),
        )
}
