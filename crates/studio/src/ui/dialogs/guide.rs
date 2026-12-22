use super::*;

pub(super) fn help(s: &Studio, w: f32) -> El {
    let fitted = s.ui.beats >= s.timeline().length - 1e-6;
    let mut content = body(w)
        .child(
            line_of(w)
                .child(heading("Pan, scroll & zoom"))
                .child(el().grow(1.))
                .child(chip(
                    "help-fit",
                    if fitted { "Back · 0" } else { "Fit song · 0" },
                    96.,
                    raised(),
                    main(),
                    |s| {
                        s.dismiss();
                        s.toggle_fit();
                    },
                ))
                .child(chip(
                    "help-zoom",
                    "Zoom in · +",
                    96.,
                    accent().alpha(0.14),
                    accent(),
                    |s| {
                        s.dismiss();
                        s.zoom(0.5, 0.5);
                    },
                )),
        )
        .child(info(s.pan_hint(), w));
    for (title, rows) in [
        (
            "",
            &[
                ("Wheel over clips", "Down moves later, up moves earlier."),
                (
                    "Wheel over headers",
                    "Scroll through tracks when more are hidden.",
                ),
                ("Middle-drag", "Grab time and tracks, even on a clip."),
                ("Ctrl + wheel / pinch", "Zoom around the pointer."),
                (
                    "Shift + wheel",
                    "Pan time from anywhere in the arrangement.",
                ),
                (
                    "Two-finger scroll",
                    "Move across time and up or down the tracks.",
                ),
                (
                    "Fit / Back · 0",
                    "Fit the whole song or return to a closer view.",
                ),
                ("− / +", "Zoom out / in"),
                ("[ / ]", "Move the view earlier / later"),
                (
                    "Follow · \\",
                    "Follow the playhead. Panning time turns this off.",
                ),
                (
                    "Overview",
                    "Drag to pan, resize an edge to zoom. Shift-click to seek.",
                ),
                (
                    "Ctrl P",
                    "Find a command, track or clip, or type bar.pulse.",
                ),
                (
                    "Search by number",
                    "Type track 7 for a row or clip #25 for an ID.",
                ),
            ][..],
        ),
        (
            "Play & record",
            &[
                ("Space / Home", "Play or pause / rewind"),
                (
                    "Songbook",
                    "Click the title for the clip launcher, Audio, MIDI and Help.",
                ),
                (
                    "Master",
                    "Drag the volume slider. Peak shows stereo output.",
                ),
                ("A S D F G H J K", "Play the white keys"),
                ("W E T Y U", "Play the black keys"),
                ("R", "Record into the pinned or selected clip"),
                ("Ctrl I", "MIDI & Learn, Audio setup or Record audio"),
                (
                    "Ctrl P → Launcher",
                    "Play clips together and capture a new arrangement",
                ),
                ("Shift L", "Toggle loop"),
                ("Clock", "Click to jump to a bar, pulse or subdivision"),
                ("Arrow beside BPM", "Edit tempo changes, ramps and meters"),
                ("Ctrl K", "Play and arrange chords"),
                ("Ctrl F", "Hear, repeat and rearrange sections in Form"),
                (
                    "Ctrl M on audio",
                    "Try a solo voice, whistle or lead as editable notes",
                ),
                ("Ctrl Shift A", "Copy a task for an agent"),
            ][..],
        ),
        (
            "Arrange across tracks",
            &[
                (
                    "Click a clip",
                    "See its notes or audio. Drag in an empty lane to make a clip.",
                ),
                (
                    "Ctrl-click / drag",
                    "Toggle a clip / draw a selection box, even over clips",
                ),
                ("Shift-click", "Span rows and time from the first clip"),
                (
                    "Ctrl Shift + drag",
                    "Add another box · Hold at an edge to scroll",
                ),
                ("Alt + drag", "Copy the selection, keeping the gaps"),
                (
                    "N / Shift + drag",
                    "Free timing / fine grid. Ctrl after grabbing bypasses snap.",
                ),
                (
                    "Ctrl A / M",
                    "With clip focus, select all clips / mute the selection",
                ),
                (
                    "Right-click empty",
                    "Arrange tools · Isolate or ripple the ruler loop",
                ),
                ("Drag a header", "Move a track, including its automation"),
            ][..],
        ),
        (
            "Piano roll",
            &[
                ("Middle-drag", "Pan notes across time and pitch"),
                (
                    "Ctrl + wheel",
                    "Over notes: zoom time. Over keys: zoom pitch.",
                ),
                (
                    "Shift-click a key",
                    "Select that pitch · Alt adds another row",
                ),
                ("Fit / Back", "Frame the part or restore the previous view"),
                ("Guides", "Show a reference, highlight or fold to a scale"),
                ("Shift-drag in Vel", "Draw a velocity ramp through attacks"),
                (
                    "MIDI below the keys",
                    "Draw bend, modulation, expression, brightness or pressure.",
                ),
            ][..],
        ),
        (
            "Edit",
            &[
                ("Click / right-click", "Draw a note / erase a note"),
                ("Shift + drag", "Select notes in a rectangle"),
                ("Alt + drag", "Copy notes or a clip"),
                ("Ctrl A / Esc", "Select all notes / clear selection"),
                ("Ctrl C / X / V", "Copy, cut, paste at the playhead"),
                ("Delete", "Remove selected notes or a clicked clip"),
                ("Left / Right", "Move by one grid step · Alt for fine steps"),
                (
                    "No selection",
                    "Left / Right moves the playhead · Shift by bar",
                ),
                ("Shift Left / Right", "Shorten or lengthen"),
                (
                    "Up / Down",
                    "Pitch by semitone · Shift for octave. Move a clicked clip between tracks.",
                ),
                ("Ctrl L / Ctrl B", "Loop clip / split at the playhead"),
                ("Ctrl D / Q", "Duplicate / quantize"),
                ("Ctrl Z / Ctrl Shift Z", "Undo / redo"),
                (
                    "Right-click a clip",
                    "Clip tools, transpose, reverse and split",
                ),
                ("Right-click a track", "Rename, color, move or remove"),
                ("Ctrl G", "Open the modular instrument"),
                (
                    "Takes",
                    "Mark a punch range and combine passes on a lead recording.",
                ),
                (
                    "Mixer → Route",
                    "Group tracks, send to a return or choose a sidechain",
                ),
                (
                    "Stretch & pitch",
                    "Fit a loop to bars or retune it independently",
                ),
                (
                    "Audio waveform",
                    "Click to cue. Drag edges to trim or the top dots to fade.",
                ),
                (
                    "Alt + drag audio",
                    "Slide the trim window inside the source",
                ),
            ][..],
        ),
        (
            "Files",
            &[
                ("Ctrl N / Ctrl O", "New blank / open Songbook"),
                ("Ctrl S / Ctrl Shift S", "Save / save as"),
                (
                    "Ctrl E",
                    "Export a song, loop, clip selection or custom range as WAV, FLAC, stems or MIDI.",
                ),
                (
                    "Ctrl P → Browse",
                    "Preview samples or stack stems at the playhead",
                ),
                (
                    "Drop a file",
                    "Open a .cadence song or import audio or MIDI",
                ),
                (
                    "Drop a .cadenza",
                    "Review the source, add the tool, then try it as B",
                ),
            ][..],
        ),
    ] {
        let mut list = col().gap(7.);
        for &(keys, action) in rows {
            list = list.child(
                line_of(w)
                    .child(txt(keys, 12.5, 610., main()).w(149.))
                    .child(label(action, 12.5, sub()).w(w - 159.).wrap()),
            );
        }
        if !title.is_empty() {
            content = content.child(divider(w)).child(heading(title));
        }
        content = content.child(list);
    }
    content.child(
        line_of(w)
            .child(titled(
                "connect-agent",
                "Connect an agent",
                &AGENT,
                159.,
                lilac(),
                |s| s.open(Modal::Agent),
            ))
            .child(el().grow(1.))
            .child(primary("close-help", "Done", 90., Studio::dismiss)),
    )
}

pub(super) fn melody(s: &Studio, w: f32) -> El {
    if let Some(cue) = &s.cue
        && let Some(report) = &cue.melody
    {
        let count = report["notes"].as_u64().unwrap_or(0) as usize;
        let clarity = 100. * report["confidence"].as_f64().unwrap_or_default();
        let marked = report["uncertain"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| {
                let i = n.as_u64()? as usize;
                let pitch = report["pitches"][i].as_u64()? as u8;
                Some(format!("{}  {}", i + 1, pitch_name(pitch)))
            })
            .collect::<Vec<_>>();
        let mut summary = body(w)
            .child(heading(format!("{} on Sugar Reed  ·  {:.1} s of pitched sound", note_count(count),report["voiced_seconds"].as_f64().unwrap_or_default())))
            .child(info(format!("Pitch clarity {clarity:.0}% describes how steady the signal was. It is not the probability that any note is right."), w));
        if !marked.is_empty() {
            summary = summary
                .child(txt("Check the orange notes by ear", 13., 650., accent()))
                .child(info(marked.join("   ·   "), w));
        }
        if let Some(warning) = report["warning"]
            .as_str()
            .map(|v| {
                v.trim_start_matches("Check the less certain notes by ear.")
                    .trim()
            })
            .filter(|v| !v.is_empty())
        {
            summary = summary.child(info(warning, w));
        }
        return summary.child(info("Hear the phrase and switch between A and B. Keep B to edit the notes or Discard to return to the recording.",w))
            .child(primary("melody-close", "Back to the song",159.,Studio::dismiss));
    }
    if s.session.variation().is_some() {
        return body(w).child(info(
            "Keep or discard the current take before trying a melody.",
            w,
        ));
    }
    let Some(c) = s.clip().filter(|c| c.audio.is_some()) else {
        return body(w).child(info("Select an audio clip, then open Melody again.", w));
    };
    let seconds = s.project().duration(c.start, c.length);
    let color = accent_for(s);
    let wave = super::super::audio::miniature(s.project(), c, w - 24., 37., color);
    let mut content = body(w)
        .child(line_of(w)
            .child(txt(&c.name, 13., 650., main()).max_w(w - 90.))
            .child(el().grow(1.))
            .child(txt(format!("{seconds:.2} s"), 12., 580., sub())))
        .child(panel(w,51.,base()).radius(6.).child(rune::canvas(wave).size(w-24.,37.).absolute(12.,7.).inert()))
        .child(info("Use one voice, whistle or lead at a time. Cadence reads up to 30 seconds of this clip locally, before track effects.",w));
    if seconds > 30. + 1e-8 || seconds < 0.1 - 1e-8 {
        let message = if seconds > 30. {
            "Trim to 30 seconds or less, or click the waveform and press Ctrl B to split off a phrase."
        } else {
            "Choose a phrase at least 100 ms long."
        };
        return content
            .child(txt(message, 13., 590., accent()).w(w).wrap())
            .child(primary(
                "melody-back",
                "Back to the clip",
                145.,
                Studio::dismiss,
            ));
    }
    content = content.child(info("Take B mutes just this clip and plays the tune on Sugar Reed. Keep the notes to edit them, or switch back to A.",w));
    if s.melody_busy {
        return content.child(heading("Finding pitches in the clip…"));
    }
    let snap = s.ui.dialog.snap_melody;
    content.child(
        line_of(w)
            .child(
                option("timing-free", "Natural", 91., !snap, lilac(), |s| {
                    s.ui.dialog.snap_melody = false
                })
                .help("Follow the timing of the recording"),
            )
            .child(
                option("timing-snap", "Light snap", 106., snap, lilac(), |s| {
                    s.ui.dialog.snap_melody = true
                })
                .help("Nudge starts toward sixteenths by at most 25 ms"),
            )
            .child(el().grow(1.))
            .child(primary("melody-try", "Try as notes", 132., move |s| {
                s.act(Command::Melody { clip: None, snap });
            })),
    )
}

pub(super) fn ideas(s: &Studio, w: f32) -> El {
    if let Some(take) = s.session.variation() {
        return body(w).child(info(format!("“{}” is ready. Compare sides A and B above the arrangement, then keep it or discard it before making a new idea.",take.entry.label),w))
            .child(primary("idea-done","Back to the song",161.,Studio::dismiss));
    }
    let state = &s.ui.dialog;
    let form = titled("ideas-form", "Form", &FORM, 86., lilac(), |s| {
        s.open(Modal::Form)
    })
    .fill(lilac().alpha(0.12))
    .help("Hear, repeat and rearrange sections · Ctrl F");
    let chords = titled("ideas-chords", "Chords", &KEYS, 98., lilac(), |s| {
        s.open(Modal::Chords)
    })
    .fill(lilac().alpha(0.12))
    .help("Play and arrange chords · Ctrl K");
    if !s.project().media.is_empty() && s.project().note_count() == 0 {
        let mut actions = line_of(w).child(chords).child(form);
        if s.audio_clip() {
            actions = actions.child(
                titled("ideas-melody", "Melody", &NOTES, 118., lilac(), |s| {
                    s.open(Modal::Melody)
                })
                .fill(lilac().alpha(0.12)),
            );
        }
        return body(w)
            .child(info("Try chords over the recording. For a single voice, whistle or lead, select the audio clip and use Melody to try it as notes.", w))
            .child(actions)
            .child(primary("idea-done", "Back to the song", 161., Studio::dismiss));
    }
    let mut kinds = line_of(w);
    let tw = (w - 216.) * 0.5;
    for &kind in IdeaKind::ALL {
        if kind == IdeaKind::Answer && s.audio_clip() {
            continue;
        }
        if kind == IdeaKind::Start && s.project().note_count() != 0 {
            continue;
        }
        if kind != IdeaKind::Start && s.project().note_count() == 0 {
            continue;
        }
        kinds = kinds.child(option(
            format!("kind-{kind:?}"),
            kind.name(),
            tw,
            state.kind == kind,
            lilac(),
            move |s| s.ui.dialog.kind = kind,
        ));
    }
    kinds = kinds.child(el().grow(1.)).child(chords);
    if s.project().note_count() != 0 {
        kinds = kinds.child(form);
    }
    let mut choices = col().gap(6.);
    for (index, &style) in IdeaStyle::ALL.iter().enumerate() {
        let active = state.style == style;
        let color = [accent(), mint(), lilac()][index];
        let rhythm = [0x92a9u16, 0xaaaa, 0x8812][index];
        let mut dots = row().gap(2.).center_y();
        for i in 0..16 {
            let on = rhythm & (1 << (15 - i)) != 0;
            dots = dots.child(
                panel(
                    3.,
                    if on {
                        if i % 4 == 0 { 18. } else { 11. }
                    } else {
                        4.
                    },
                    if on { color } else { color.alpha(0.25) },
                )
                .radius(1.5),
            );
        }
        choices = choices.child(
            action(format!("style-{style:?}"), style.name(), w, 60.)
                .fill(if active { color.alpha(0.1) } else { base() })
                .border(1., if active { color.alpha(0.6) } else { clear() })
                .px(13.)
                .gap(14.)
                .child(dots)
                .child(
                    col()
                        .gap(3.)
                        .w(w - 160.)
                        .child(txt(style.name(), 14., 660., main()))
                        .child(label(style.help(), 12., sub()).w(w - 160.).wrap()),
                )
                .child(el().grow(1.))
                .child(glyph(&CHECK, 17., if active { color } else { clear() }))
                .on_press(move |s: &mut Studio| s.ui.dialog.style = style),
        );
    }
    let controls = line_of(w)
        .child(heading("Seed"))
        .child(
            tool("prev-seed", "Previous seed", &MINUS, sub(), |s| {
                s.ui.dialog.seed = s.ui.dialog.seed.saturating_sub(1)
            })
            .fill(raised()),
        )
        .child(txt(format!("{:02}", state.seed), 14., 640., main()).w(36.))
        .child(
            tool("next-seed", "Next seed", &PLUS, sub(), |s| {
                s.ui.dialog.seed = (s.ui.dialog.seed + 1) % 10000
            })
            .fill(raised()),
        )
        .child(el().grow(1.))
        .child(
            titled("make-idea", "Try as take B", &MAGIC, 151., ink(), |s| {
                let State {
                    style, kind, seed, ..
                } = s.ui.dialog;
                let clip = if kind == IdeaKind::Start {
                    None
                } else {
                    s.selection.clip
                };
                s.dismiss();
                s.act(Command::Idea {
                    kind,
                    style,
                    seed,
                    clip,
                });
                if s.session.variation().is_some() {
                    s.ui.dialog.seed = (seed + 1) % 10000;
                }
            })
            .fill(lilac()),
        );
    body(w).child(kinds).child(info(state.kind.help(),w)).child(choices)
        .child(controls).child(info("Generated here, as ordinary notes. Compare it with your original before keeping anything.",w))
}
