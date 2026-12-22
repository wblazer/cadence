use super::*;
use cadence_audio::devices::{Channels, Port, Profile};

#[cfg(test)]
mod tests;

fn name(port: &Option<Port>) -> &str {
    port.as_ref().map_or("System default", |p| p.name.as_str())
}

fn db(peak: f32) -> String {
    if peak < 0.0001 {
        "—".into()
    } else {
        format!("{:.1}", 20. * peak.log10())
    }
}

fn pick(s: &Studio, w: f32, input: bool) -> El {
    let (title, selected, ports) = if input {
        (
            "Recording input",
            &s.audio.draft.input.port,
            &s.audio.ports.inputs,
        )
    } else {
        (
            "Playback output",
            &s.audio.draft.output.port,
            &s.audio.ports.outputs,
        )
    };
    let mut list = body(w).child(
        line_of(w)
            .child(
                titled("ports-back", "Back", &BACK, 72., main(), |s| {
                    s.audio.picker = None
                })
                .fill(raised()),
            )
            .child(heading(title))
            .child(el().grow(1.))
            .child(chip(
                "ports-rescan",
                if s.audio.scanning() {
                    "Scanning…"
                } else {
                    "Refresh"
                },
                89.,
                raised(),
                main(),
                move |s| s.scan_audio(input),
            )),
    );
    if input {
        list = list.child(info(
            "Browsing names only. Check levels or start recording to open an input.",
            w,
        ));
    } else if s.status.device.is_some() {
        list = list.child(info(
            "The current output stays on until the new one is ready. Apply to switch.",
            w,
        ));
    } else {
        list = list.child(info(
            "Choose a new output and Apply, or return to Retry.",
            w,
        ));
    }
    for (i, port) in std::iter::once(None)
        .chain(ports.iter().map(Some))
        .enumerate()
    {
        let color = if port == selected.as_ref() {
            mint()
        } else {
            main()
        };
        let label = port.map_or("System default", |p| p.name.as_str());
        let detail = port.map_or("Follow the system route", |p| p.id.as_str());
        let choice = port.cloned();
        let mut item = action(format!("port-{i}"), label, w, 48.)
            .fill(base())
            .px(12.)
            .gap(10.)
            .child(glyph(if input { &MIC } else { &VOLUME }, 16., color))
            .child(
                col()
                    .w(w - 82.)
                    .gap(3.)
                    .child(txt(label, 13., 620., color).w(w - 82.))
                    .child(txt(detail, 11.5, 500., sub()).w(w - 82.)),
            )
            .child(el().grow(1.))
            .help(format!("{label} · {detail}"))
            .on_press(move |s: &mut Studio| {
                if s.setup_locked() {
                    return;
                }
                if input {
                    if s.audio.draft.input.port != choice {
                        s.audio.draft.input.channels = Channels::Auto;
                        s.audio.reset_level();
                    }
                    s.audio.draft.input.port = choice.clone();
                } else {
                    s.audio.draft.output.port = choice.clone();
                }
                s.audio.picker = None;
            });
        if port == selected.as_ref() {
            item = item.child(glyph(&CHECK, 16., mint()));
        }
        list = list.child(item);
    }
    if !s.audio.scanning() && ports.is_empty() {
        list = list.child(info(
            "No named ports found. The system default may still work.",
            w,
        ));
    }
    if !input && s.status.device.is_some() {
        list = list.child(divider(w))
            .child(info("Exclusive device busy? Release the current output first. The song clock continues silently until you reconnect.", w))
            .child(chip("release-output", "Release output", 133., raised(), accent(), Studio::release_output));
    }
    list
}

fn port(s: &Studio, w: f32, input: bool) -> El {
    let (key, icon, title, selected) = if input {
        (
            "input-device",
            &MIC,
            "Record from",
            &s.audio.draft.input.port,
        )
    } else {
        (
            "output-device",
            &VOLUME,
            "Play through",
            &s.audio.draft.output.port,
        )
    };
    let title_color = if input { lilac() } else { mint() };
    let mut row = action(key, &format!("{title} · {}", name(selected)), w, 38.)
        .px(11.)
        .gap(9.)
        .fill(base())
        .child(glyph(icon, 16., title_color))
        .child(txt(title, 12., 620., title_color).w(84.))
        .child(txt(name(selected), 13., 610., main()).max_w(w - 181.))
        .child(el().grow(1.))
        .child(glyph(&CHEVRON, 15., sub()))
        .on_press(move |s: &mut Studio| s.scan_audio(input));
    if let Some(port) = selected {
        row = row.help(format!("{} · {}", port.name, port.id));
    }
    row
}

fn output(s: &Studio, w: f32) -> El {
    let setup = &s.audio;
    let choice = &setup.draft.output;
    let mut content = col().w(w).gap(8.).child(port(s, w, false));
    if let Some(actual) = s.engine.as_ref().and_then(|e| e.output_info()) {
        let ms = 1000. * actual.frames as f64 / actual.sample_rate as f64;
        let peak = s.status.master[0].max(s.status.master[1]);
        let mut actual_text = format!(
            "{} Hz · {} fr · {ms:.2} ms/block",
            actual.sample_rate, actual.frames
        );
        if w >= 480. {
            actual_text = format!("{} · {actual_text}", actual.backend);
        }
        let level = if peak < 0.0001 {
            "Idle".into()
        } else {
            format!("{} dB", db(peak))
        };
        let playing = s.status.playing;
        let details = format!(
            "{} · {} · {} xruns",
            name(&setup.active.output.port),
            if actual.channels == 1 {
                "Mono"
            } else {
                "Stereo 1 + 2"
            },
            actual.xruns
        );
        let warning = actual.frames != setup.active.output.profile.frames() || actual.xruns > 0;
        content = content.child(
            line_of(w)
                .child(
                    titled(
                        "audio-play",
                        if playing { "Pause" } else { "Play song" },
                        if playing { &PAUSE } else { &PLAY },
                        97.,
                        main(),
                        Studio::toggle_play,
                    )
                    .fill(raised()),
                )
                .child(
                    col()
                        .gap(3.)
                        .w(w - 179.)
                        .child(
                            txt(actual_text, 12., 610., mint()).w(w - 179.).help(
                                "Active output · Last callback duration, not round-trip latency",
                            ),
                        )
                        .child(
                            txt(&details, 11.5, 530., if warning { accent() } else { sub() })
                                .w(w - 179.)
                                .help(details),
                        ),
                )
                .child(el().grow(1.))
                .child(txt(level, 12., 620., if peak > 0.99 { red() } else { sub() }).max_w(65.)),
        );
        if warning {
            content = content.child(info(
                if actual.xruns > 0 {
                    "Dropouts reported. Try Mix for more headroom."
                } else {
                    "Device chose a different buffer. The live block size is shown above."
                },
                w,
            ));
        }
    } else if setup.opening() {
        content = content.child(info("Connecting output…", w));
    } else {
        let message = if setup.released {
            "Output released"
        } else {
            "No output"
        };
        content = content.child(
            line_of(w)
                .child(txt(message, 12.5, 620., accent()))
                .child(el().grow(1.))
                .child(chip(
                    "audio-retry",
                    "Retry",
                    72.,
                    raised(),
                    main(),
                    Studio::retry_audio,
                ))
                .child(chip(
                    "audio-default",
                    "Use system default",
                    150.,
                    raised(),
                    mint(),
                    Studio::default_output,
                )),
        );
        if let Some(problem) = &setup.output_problem {
            content = content.child(txt(problem, 12., 530., accent()).w(w).wrap_anywhere());
        } else if !setup.released {
            content = content.child(info(
                "Output stopped responding. The clock still works silently.",
                w,
            ));
        }
    }
    let mut profiles = line_of(w).child(heading("Buffer").w(68.));
    for (mode, title) in [
        (Profile::Live, "Live · 128"),
        (Profile::Normal, "Normal · 256"),
        (Profile::Mix, "Mix · 512"),
    ] {
        profiles = profiles.child(
            option(
                format!("profile-{}", mode.frames()),
                title,
                (w - 89.) / 3.,
                mode == choice.profile,
                mint(),
                move |s| {
                    if !s.setup_locked() {
                        s.audio.draft.output.profile = mode;
                        s.audio.reset_level();
                    }
                },
            )
            .help("Requested frames per block · Live for playing, Mix for busy songs"),
        );
    }
    let mut rates = line_of(w).child(heading("Out · kHz").w(68.));
    for (rate, title) in [
        (None, "Auto"),
        (Some(44100), "44.1"),
        (Some(48000), "48"),
        (Some(96000), "96"),
    ] {
        rates = rates.child(
            option(
                format!("rate-{title}"),
                title,
                (w - 96.) / 4.,
                rate == choice.rate,
                mint(),
                move |s| {
                    if !s.setup_locked() {
                        s.audio.draft.output.rate = rate;
                        s.audio.failure = None;
                    }
                },
            )
            .help("Playback sample rate · Does not change the song, recording rate or export"),
        );
    }
    content.child(profiles).child(rates)
}

fn choose(s: &mut Studio, channels: Channels) {
    if !s.setup_locked() && channels.required().is_ok() {
        s.audio.draft.input.channels = channels;
        s.audio.reset_level();
    }
}

fn channel_row(s: &Studio, w: f32) -> El {
    let channels = s.audio.draft.input.channels;
    let (n, stereo) = match channels {
        Channels::Auto => (1, false),
        Channels::Mono(n) => (n, false),
        Channels::Stereo(n) => (n, true),
    };
    let mut row = line_of(w)
        .child(option(
            "ch-auto",
            "Auto",
            63.,
            channels == Channels::Auto,
            lilac(),
            |s| choose(s, Channels::Auto),
        ))
        .child(
            option(
                "ch-mono",
                "Mono",
                68.,
                matches!(channels, Channels::Mono(_)),
                lilac(),
                move |s| choose(s, Channels::Mono(n)),
            )
            .help("Center one channel in both ears"),
        )
        .child(
            option("ch-stereo", "Stereo", 74., stereo, lilac(), move |s| {
                choose(s, Channels::Stereo(n))
            })
            .help("Record adjacent channels as left and right"),
        )
        .child(el().grow(1.));
    if channels == Channels::Auto {
        return row.child(label("1 or 1 + 2", 12., sub()));
    }
    let display = if stereo {
        format!("{n} + {}", n + 1)
    } else {
        n.to_string()
    };
    for step in [-1, 1] {
        let down = step < 0;
        if !down {
            row = row.child(txt(display.clone(), 12.5, 630., main()).max_w(w - 321.));
        }
        row = row.child(
            tool(
                if down { "ch-less" } else { "ch-more" },
                if down {
                    "Previous channel"
                } else {
                    "Next channel"
                },
                if down { &MINUS } else { &PLUS },
                if down && n == 1 { dim() } else { main() },
                move |s| {
                    let n = n.saturating_add_signed(step);
                    choose(
                        s,
                        if stereo {
                            Channels::Stereo(n)
                        } else {
                            Channels::Mono(n)
                        },
                    );
                },
            )
            .fill(raised()),
        );
    }
    row
}

fn input(s: &Studio, w: f32) -> El {
    let setup = &s.audio;
    let mut content = col()
        .w(w)
        .gap(8.)
        .child(port(s, w, true))
        .child(channel_row(s, w));
    if setup.checking() {
        let level = setup.level;
        let remain = (8. - level.map_or(0., |l| l.seconds)).ceil().max(0.);
        return content
            .child(
                line_of(w)
                    .child(txt(
                        format!("Input open · {remain:.0} s left"),
                        13.,
                        640.,
                        red(),
                    ))
                    .child(el().grow(1.))
                    .child(chip("stop-check", "Stop check", 110., red(), ink(), |s| {
                        s.audio.stop_check()
                    })),
            )
            .child(input::levels(w, level.map_or([0.; 2], |l| l.peak)))
            .child(info("Levels only · No monitoring or file", w));
    }
    content = content.child(
        line_of(w)
            .child(
                col()
                    .gap(3.)
                    .w(w - 159.)
                    .child(txt("Input closed", 12.5, 620., main()))
                    .child(label("Check opens it · No monitor or file", 11.5, sub()).w(w - 159.)),
            )
            .child(el().grow(1.))
            .child(
                chip(
                    "audio-check",
                    "Check level · 8 s",
                    144.,
                    lilac().alpha(0.18),
                    lilac(),
                    Studio::check_input,
                )
                .help("Open this input for up to 8 seconds. No monitoring or saving."),
            ),
    );
    if let Some(level) = setup.level {
        let [l, r] = setup.peak;
        let tip = if l.max(r) >= 0.995 {
            " · Near clipping"
        } else if l.max(r) < 0.001 {
            " · Very quiet"
        } else {
            ""
        };
        content = content.child(
            txt(
                format!(
                    "Last check · {} Hz · {} fr · L {} / R {} dBFS{tip}",
                    level.sample_rate,
                    level.block_frames,
                    db(l),
                    db(r)
                ),
                12.,
                570.,
                if tip.is_empty() { mint() } else { accent() },
            )
            .w(w)
            .wrap(),
        );
    }
    content
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let setup = &s.audio;
    if s.silent || s.engine.is_none() {
        return body(w).child(info("Silent mode · Audio devices stay closed. Launch Cadence without --silent to use playback and recording devices.",w))
            .child(primary("audio-done","Done",90., Studio::dismiss));
    }
    if s.recording.is_some() || s.input.take.is_some() {
        return body(w).child(info("Finish the take before changing devices. Recording continues with the original settings.",w));
    }
    let mut content = body(w);
    if let Some(input) = setup.picker {
        content = content.child(pick(s, w, input));
    } else {
        let short = h < 560.;
        if short && !setup.checking() {
            content = content.child(
                line_of(w)
                    .child(option(
                        "audio-out-tab",
                        "Playback",
                        (w - 7.) * 0.5,
                        !setup.input_tab,
                        mint(),
                        |s| s.audio.input_tab = false,
                    ))
                    .child(option(
                        "audio-in-tab",
                        "Recording",
                        (w - 7.) * 0.5,
                        setup.input_tab,
                        lilac(),
                        |s| s.audio.input_tab = true,
                    )),
            );
        }
        if (!short || !setup.input_tab) && !setup.checking() {
            content = content.child(output(s, w));
        }
        if !short && !setup.checking() {
            content = content.child(divider(w));
        }
        if !short || setup.input_tab || setup.checking() {
            content = content.child(input(s, w));
        }
        if setup.opening() {
            content = content.child(info("Opening the requested output…", w));
        } else if !setup.checking() {
            let dirty = setup.active != setup.draft;
            let buttons = if dirty {
                line_of(w)
                    .child(chip(
                        "audio-revert",
                        "Revert",
                        81.,
                        raised(),
                        main(),
                        Studio::init_audio_panel,
                    ))
                    .child(label("Not applied", 12., accent()))
                    .child(el().grow(1.))
                    .child(primary("audio-apply", "Apply", 109., Studio::apply_audio))
            } else {
                line_of(w)
                    .child(
                        chip(
                            "audio-record",
                            "Record audio…",
                            126.,
                            raised(),
                            main(),
                            |s| s.open(Modal::Capture),
                        )
                        .help("Open recording options · Input stays closed"),
                    )
                    .child(el().grow(1.))
                    .child(label("All songs · This app", 11.5, sub()))
                    .child(primary("audio-done", "Done", 86., Studio::dismiss))
            };
            content = content.child(buttons);
        }
    }
    if let Some(error) = &setup.failure {
        content = content.child(txt(error, 12., 560., red()).w(w).wrap_anywhere());
    }
    content
}
