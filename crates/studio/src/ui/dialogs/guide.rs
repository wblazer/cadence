use super::*;

pub(super) fn help(w: f32) -> El {
    let mut content=body(w).child(info("Space starts or pauses. Click a clip to see its notes; drag in an empty lane to make a new one.",w));
    for (title, rows) in [
        (
            "Play & record",
            &[
                ("Space / Home", "Play or pause / rewind"),
                ("A S D F G H J K", "Play the white keys"),
                ("W E T Y U", "Play the black keys"),
                ("R", "Record keys into the selected clip"),
                ("Shift L", "Toggle loop"),
                ("Ctrl K", "Play and arrange chords"),
                ("Ctrl Shift A", "Copy a task for an agent"),
            ][..],
        ),
        (
            "Edit",
            &[
                ("Click / right-click", "Draw a note / erase a note"),
                ("Shift + drag", "Select notes in a rectangle"),
                ("Alt + drag", "Copy notes or a clip"),
                ("Ctrl D / Q", "Duplicate / quantize"),
                ("Ctrl Z / Ctrl Shift Z", "Undo / redo"),
                ("Ctrl + wheel", "Zoom the timeline under the pointer"),
                (
                    "Right-click a clip",
                    "Clip tools, transpose, reverse and split",
                ),
                ("Right-click a track", "Rename, color, move or remove"),
                ("Ctrl G", "Open the modular instrument"),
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
                ("Ctrl E", "Export WAV, stems ZIP or MIDI"),
                ("Drop a file", "Import WAV, MIDI or .cadence"),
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
        content = content.child(divider(w)).child(heading(title)).child(list);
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

pub(super) fn ideas(s: &Studio, w: f32) -> El {
    if let Some(take) = s.session.variation() {
        return body(w).child(info(format!("“{}” is ready. Compare sides A and B above the arrangement, then keep it or discard it before making a new idea.",take.entry.label),w))
            .child(primary("idea-done","Back to the song",161.,Studio::dismiss));
    }
    let state = &s.ui.dialog;
    let chords = titled("ideas-chords", "Chords", &KEYS, 125., lilac(), |s| {
        s.open(Modal::Chords)
    })
    .fill(lilac().alpha(0.12))
    .help("Play and arrange chords · Ctrl K");
    if !s.project().media.is_empty() && s.project().note_count() == 0 {
        return body(w)
            .child(info("Try chords over this recording, or add a MIDI phrase first to make a melodic answer.", w))
            .child(chords)
            .child(primary("idea-done", "Back to the song", 161., Studio::dismiss));
    }
    let mut kinds = line_of(w);
    let tw = (w - 16.) / 3.;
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
