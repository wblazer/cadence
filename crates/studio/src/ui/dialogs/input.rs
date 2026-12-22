use super::*;
use crate::capture::Phase;
use rune::{Shape, canvas};

pub(super) fn options(s: &Studio, w: f32) -> El {
    let recording = s.recording.is_some();
    let clip = s
        .midi_record_target()
        .map_or("Choose MIDI clip", |(_, c)| c.name.as_str());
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
    let keyboard = keybed(s, w, false);
    let mut content = body(w)
        .child(keys)
        .child(keyboard)
        .child(info(
            "Play A–K and W E T Y U. Z/X shift octaves. R records into the clip.",
            w,
        ))
        .child(
            line_of(w)
                .child(heading(format!("Clip · {clip}")).max_w(w - 162.))
                .child(el().grow(1.))
                .child(primary(
                    "toggle-rec",
                    if recording {
                        "Finish take"
                    } else {
                        "Record notes"
                    },
                    136.,
                    |s| {
                        s.dismiss();
                        s.act(Command::Record {
                            enabled: s.recording.is_none(),
                        });
                    },
                )),
        )
        .child(divider(w))
        .child(
            line_of(w)
                .child(
                    command_row(
                        "midi-picker",
                        if w < 440. { "MIDI" } else { "MIDI & Learn…" },
                        &KEYS,
                        main(),
                        (w - 14.) / 3.,
                        |s| s.open(Modal::Midi),
                    )
                    .fill(raised()),
                )
                .child(
                    command_row(
                        "audio-setup",
                        "Audio setup",
                        &SOUND,
                        main(),
                        (w - 14.) / 3.,
                        |s| s.open(Modal::AudioSetup),
                    )
                    .fill(raised())
                    .help("Outputs, latency and recording channels"),
                )
                .child(
                    command_row(
                        "audio-picker",
                        if w < 440. {
                            "Audio take"
                        } else {
                            "Record audio…"
                        },
                        &MIC,
                        main(),
                        (w - 14.) / 3.,
                        |s| s.open(Modal::Capture),
                    )
                    .fill(raised()),
                ),
        );
    if let Some(name) = s.midi_input.connected() {
        content = content.child(txt(format!("Connected · {name}"), 12., 570., mint()).w(w));
    }
    if let Some(track) = s.project().midi.track.and_then(|id| s.project().track(id)) {
        content = content.child(
            txt(
                format!("MIDI pinned · {}", track.name),
                12.,
                570.,
                lane(track.color),
            )
            .w(w),
        );
    }
    if let Some(port) = s.midi_input.output.connected() {
        content = content.child(
            txt(
                format!("Sending · {port} · Ch {}", s.midi_input.output.channel()),
                12.,
                570.,
                mint(),
            )
            .w(w),
        );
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
            .child(
                option(
                    "record-snap",
                    "Snap keys",
                    103.,
                    s.ui.record_snap,
                    accent(),
                    |s| s.ui.record_snap = !s.ui.record_snap,
                )
                .help("Snap the next recording to the piano roll grid · Off keeps your timing"),
            )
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

pub(in crate::ui) fn keybed(s: &Studio, w: f32, inline: bool) -> El {
    let octave = s.ui.octave;
    let mut keyboard = panel(w, 65., base()).radius(6.).clip_rounded(6.);
    let width = (w - 4.) / 10.;
    for black in [false, true] {
        let mut index = 0;
        for (i, key) in crate::ui::TYPING_KEYS.chars().enumerate() {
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
            let active = s
                .selection
                .track
                .is_some_and(|track| s.held.contains_key(&(track, pitch)));
            let id = if inline { "first" } else { "input" };
            let key = action(format!("{id}-key-{i}"), &pitch_name(pitch), key_w, key_h)
                .fill(if active {
                    accent_for(s)
                } else if sharp {
                    base()
                } else if inline {
                    c(0xd2cec7)
                } else {
                    main()
                })
                .radius(3.)
                .child(
                    txt(
                        key.to_ascii_uppercase().to_string(),
                        11.,
                        650.,
                        if sharp && !active { main() } else { ink() },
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
    keyboard
}

fn timecode(seconds: f64) -> String {
    clock((seconds * 10.).floor() as u64)
}

pub(super) fn levels(w: f32, peak: [f32; 2]) -> El {
    let mut view = panel(w, 78., base()).radius(8.);
    let mut shape = Shape::new();
    let width = w - 57.;
    for (i, value) in peak.into_iter().enumerate() {
        let y = 12. + i as f32 * 22.;
        let gain = (1. + value.max(0.001).log10() / 3.).clamp(0., 1.);
        for j in 0..54 {
            let t = j as f32 / 54.;
            let color = if t > 0.94 {
                red()
            } else if t > 0.78 {
                accent()
            } else {
                mint()
            };
            shape = shape.rounded_rect(
                [34. + t * width, y, width / 54. - 2., 14.],
                1.5,
                color.alpha(if t < gain { 1. } else { 0.13 }),
            );
        }
        view = view.child(txt(if i == 0 { "L" } else { "R" }, 11., 650., sub()).absolute(12., y));
    }
    for db in [-60, -48, -36, -24, -12, -6, 0] {
        let x = 34. + (db + 60) as f32 / 60. * width;
        view = view.child(label(db.to_string(), 10.5, dim()).absolute(x - 7., 55.));
    }
    view.child(canvas(shape).size(w, 78.).absolute(0., 0.).inert())
}

fn record_button(
    key: &str,
    label: &str,
    icon: &'static Icon,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    action(key, label, 164., 36.)
        .gap(8.)
        .fill(red())
        .child(glyph(icon, 15., ink()))
        .child(txt(label, 13., 650., ink()))
        .on_press(f)
}

pub(super) fn capture(s: &Studio, w: f32) -> El {
    let beat = s.input.take.as_ref().map_or(s.status.beat, |t| t.beat);
    let bar = s.timeline().measure(beat);
    let at = format!(
        "Bar {} · beat {:.2}",
        bar.index + 1,
        (beat - bar.start) / bar.pulse() + 1.
    );
    let mut content = body(w);
    let Some(take) = &s.input.take else {
        let source = if let Some(name) = &s.input.fixture {
            heading(format!("Test input · {name}"))
        } else {
            let input = &s.audio.active.input;
            let name = input
                .port
                .as_ref()
                .map_or("System input", |p| p.name.as_str());
            line_of(w)
                .child(heading(format!("{} · {name}", input.channels.label())).max_w(w - 114.))
                .child(el().grow(1.))
                .child(chip(
                    "capture-setup",
                    "Audio setup",
                    102.,
                    raised(),
                    mint(),
                    |s| s.open(Modal::AudioSetup),
                ))
        };
        content = content.child(source)
            .child(info("Start recording opens the input without live monitoring. Every take is kept as a WAV in Imports, even if you set it aside.", w))
            .child(divider(w))
            .child(line_of(w).child(heading("Start at the playhead")).child(el().grow(1.)).child(txt(at, 13., 620., main())));
        let mut actions = line_of(w)
            .child(chip("capture-back", "Back", 76., raised(), main(), |s| {
                s.open(Modal::Input)
            }))
            .child(el().grow(1.));
        match s.capture_limits() {
            Ok((seconds, frames)) => {
                let backing = s.input.backing;
                let duration = seconds.min(frames as f64 / 48000.);
                content = content
                    .child(
                        line_of(w)
                            .child(option(
                                "backing",
                                if backing {
                                    "Play along · On"
                                } else {
                                    "Play along · Off"
                                },
                                134.,
                                backing,
                                mint(),
                                move |s| s.input.backing = !backing,
                            ))
                            .child(
                                txt(
                                    if backing {
                                        "Use headphones to avoid bleed"
                                    } else {
                                        "Pause the song while recording"
                                    },
                                    12.,
                                    500.,
                                    sub(),
                                )
                                .max_w(w - 145.),
                            ),
                    )
                    .child(info(
                        format!(
                            "Up to {} at 48 kHz · 22 MiB/min · Space stops",
                            timecode(duration)
                        ),
                        w,
                    ));
                actions = actions.child(record_button(
                    "start-capture",
                    "Start recording",
                    &DOT,
                    Studio::start_capture,
                ));
            }
            Err(e) => content = content.child(info(e.to_string(), w)),
        }
        content = content.child(actions);
        if s.audio_clip() {
            content = content.child(
                command_row(
                    "capture-takes",
                    "Punch & comp the selected lead…",
                    &REPEAT,
                    mint(),
                    w,
                    Studio::open_takes,
                )
                .fill(raised()),
            );
        }
        return content;
    };
    if let Some(sample) = &take.audio {
        let time = timecode(sample.seconds());
        let waveform = super::super::arrange::waveform(sample, w - 22., 66., mint(), 0., 1.);
        let mut wave = panel(w, 82., base()).radius(8.).child(
            canvas(waveform)
                .size(w - 22., 66.)
                .absolute(11., 8.)
                .inert(),
        );
        if take.audition {
            s.ui.live.audition_width.set(w - 22.);
            wave = wave.child(
                rule(11., 5., 2., 72.)
                    .fill(main())
                    .live_offset(&s.ui.live.audition),
            );
        }
        content = content
            .child(
                line_of(w)
                    .child(txt(&sample.name, 15., 650., main()))
                    .child(el().grow(1.))
                    .child(txt(
                        format!("{time}  ·  {:.1} kHz", sample.sample_rate as f32 / 1000.),
                        13.,
                        550.,
                        sub(),
                    )),
            )
            .child(wave)
            .child(heading(format!("WAV in Imports · New track at {at}")));
        if take
            .levels
            .is_some_and(|v| v.failed || v.dropped_frames > 0)
        {
            content = content.child(info(
                "Input interrupted. Review the partial take before adding it.",
                w,
            ));
        } else if take.peak > 0.995 {
            content = content.child(info("The input reached its limit. Listen for clipping.", w));
        } else if take.peak < 0.001 {
            content = content.child(info(
                "Very quiet take. Check the selected system input if you expected sound.",
                w,
            ));
        }
        return content.child(
            line_of(w)
                .child(
                    titled(
                        "audition-take",
                        if take.audition { "Stop" } else { "Listen" },
                        if take.audition { &STOP } else { &PLAY },
                        98.,
                        main(),
                        Studio::audition_capture,
                    )
                    .fill(raised()),
                )
                .child(el().grow(1.))
                .child(chip(
                    "discard-take",
                    "Set aside",
                    94.,
                    raised(),
                    red(),
                    Studio::discard_capture,
                ))
                .child(primary(
                    "use-take",
                    "Add to song",
                    128.,
                    Studio::use_capture,
                )),
        );
    }
    let phase = match take.phase {
        Phase::Opening => "Opening input…",
        Phase::Recording => "Recording",
        Phase::Finishing => "Finishing take…",
        Phase::Cancelling => "Closing input…",
        Phase::Review => "Review",
    };
    let time = timecode(take.levels.map_or(0., |v| v.seconds));
    content = content
        .child(
            line_of(w)
                .child(glyph(&DOT, 15., red()))
                .child(txt(phase, 14., 650., main()))
                .child(el().grow(1.))
                .child(txt(time, 22., 650., main()))
                .child(label(format!("/ {}", timecode(take.limit)), 12., sub())),
        )
        .child(levels(w, take.levels.map_or([0.; 2], |v| v.peak)))
        .child(heading(format!(
            "{at}  ·  Saving to Imports  ·  No monitoring"
        )));
    let mut actions = line_of(w);
    if s.input.fixture.is_none()
        && let Some(levels) = take.levels
    {
        content = content.child(info(
            format!(
                "{} · {} Hz · {} frames",
                s.audio.active.input.channels.label(),
                levels.sample_rate,
                levels.block_frames
            ),
            w,
        ));
    }
    if matches!(take.phase, Phase::Opening | Phase::Recording) {
        actions = actions
            .child(chip(
                "cancel-capture",
                "Set aside",
                94.,
                raised(),
                sub(),
                Studio::discard_capture,
            ))
            .child(el().grow(1.));
        if take.phase == Phase::Recording {
            actions = actions.child(record_button(
                "stop-capture",
                "Stop · Space",
                &STOP,
                Studio::stop_capture,
            ));
        }
    }
    content.child(actions)
}
