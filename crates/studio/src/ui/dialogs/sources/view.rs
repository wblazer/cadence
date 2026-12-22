use super::*;

pub(super) fn rows(s: &Studio, h: f32) -> usize {
    let available = match s.sources().tab {
        Tab::Chosen => s.sources().files.len(),
        Tab::Imports => s.catalog.imports.len(),
        Tab::Song => s.project().sources().count(),
    };
    let capacity = ((h - 324.) / 30.).floor().clamp(3., 14.) as usize;
    capacity.min(available.max(5))
}

pub(in crate::ui::dialogs) fn search(s: &Studio, w: f32) -> El {
    text_input(&s.ui.dialog.input, TextStyle::new(13., 520.))
        .key("source-search")
        .label("Find by name or format")
        .placeholder("Find by name or format", sub())
        .single_line()
        .autofocus()
        .color(main())
        .fill(base())
        .border(1., line())
        .radius(7.)
        .focus_ring(1.5, 0., accent())
        .padding(8.)
        .size(w, 31.)
        .on_edit(|s: &mut Studio| &mut s.ui.dialog.input)
        .on_submit(|s: &mut Studio, _| {
            if s.sources().audio.is_some() {
                s.toggle_source();
            } else if let Some(&i) = s.matching_sources().first() {
                s.select_source(i);
            }
        })
}

fn top(s: &Studio, w: f32) -> El {
    let mut tools = line_of(w);
    for (tab, title, count) in [
        (Tab::Chosen, "Chosen", s.sources().files.len()),
        (Tab::Imports, "Imports", s.catalog.imports.len()),
        (Tab::Song, "In song", s.project().sources().count()),
    ] {
        let text = if count > 0 {
            format!("{title}  {count}")
        } else {
            title.to_owned()
        };
        tools = tools.child(option(
            title,
            &text,
            ((w - 161.) / 3.).min(128.),
            s.sources().tab == tab,
            mint(),
            move |s| s.source_tab(tab),
        ));
    }
    tools.child(el().grow(1.)).child(
        action(
            "choose-files",
            "Choose local audio or MIDI files",
            133.,
            32.,
        )
        .fill(accent())
        .gap(7.)
        .child(glyph(&OPEN, 16., ink()))
        .child(txt("Choose files…", 12.5, 660., ink()))
        .on_press(Studio::choose_sources),
    )
}

fn files(s: &Studio, w: f32, count: usize, matches: &[usize], first: usize) -> El {
    let b = s.sources();
    let mut pool = col()
        .key("source-files")
        .size(w, count as f32 * 30.)
        .fill(base())
        .clip_rounded(7.);
    if matches.is_empty() {
        let hint = if !s.ui.dialog.input.text.is_empty() {
            "No matches. Try a shorter name or another format."
        } else {
            match b.tab {
                Tab::Chosen => "Choose files or drop them here to listen before adding.",
                Tab::Imports => "Recordings and files in your Imports folder will appear here.",
                Tab::Song => "Audio from this song will appear here for reuse.",
            }
        };
        if b.tab == Tab::Chosen && s.ui.dialog.input.text.is_empty() {
            pool = pool
                .cursor(rune::Cursor::Pointer)
                .on_press(Studio::choose_sources);
        }
        return pool
            .center()
            .gap(6.)
            .child(glyph(&SOUND, 23., mint()))
            .child(txt(hint, 13., 570., main()).max_w(w - 24.));
    }
    for &i in matches.iter().skip(first).take(count) {
        let Some(item) = s.source_item(i) else {
            continue;
        };
        let active = b.selected == Some(i);
        let tint = if item.midi() { lilac() } else { mint() };
        let detail = match &item.source {
            Source::Ready(sample) => clock((sample.seconds() * 10.).round() as u64),
            _ => item
                .name
                .rsplit_once('.')
                .map_or_else(String::new, |(_, ext)| ext.to_ascii_uppercase()),
        };
        let mut entry = action(format!("source-{i}"), &item.name, w, 30.)
            .fill(if active { tint.alpha(0.16) } else { clear() })
            .px(10.)
            .gap(10.)
            .child(glyph(if item.midi() { &NOTES } else { &SOUND }, 16., tint))
            .child(
                txt(
                    item.name.as_ref(),
                    13.,
                    if active { 660. } else { 510. },
                    if active { tint } else { main() },
                )
                .max_w(w - 142.),
            )
            .child(el().grow(1.))
            .child(txt(detail, 11., 620., sub()))
            .child(glyph(
                if active { &CHECK } else { &NEXT },
                14.,
                if active { tint } else { dim() },
            ))
            .on_press(move |s: &mut Studio| s.select_source(i));
        if let Source::Chosen(path) = item.source {
            entry = entry.help(path.display().to_string());
        }
        pool = pool.child(entry);
    }
    let end = matches.len().saturating_sub(count);
    pool.on_wheel(move |s: &mut Studio, e, tx| {
        tx.instant();
        if e.dy == 0. {
            return false;
        }
        let step = (-e.dy / 30.).round() as isize;
        let step = if step == 0 {
            -e.dy.signum() as isize
        } else {
            step
        };
        s.ui.dialog.sources.first = first.saturating_add_signed(step).min(end);
        true
    })
}

fn directory(s: &Studio, w: f32, count: usize, matches: &[usize], first: usize) -> El {
    let n = matches.len();
    let mut bar = line_of(w).h(28.);
    match s.sources().tab {
        Tab::Chosen => {
            if !s.sources().files.is_empty() {
                bar = bar.child(
                    chip("clear-sources", "Clear list", 82., raised(), main(), |s| {
                        s.source_tab(Tab::Chosen);
                        s.ui.dialog.sources.files.clear();
                    })
                    .help("Forget these choices · Does not remove any files or clips"),
                );
            }
            if n > 1
                && matches
                    .iter()
                    .all(|&i| s.source_item(i).is_some_and(|item| !item.midi()))
            {
                bar = bar.child(
                    chip(
                        "source-stack",
                        &format!("Stack {n} tracks"),
                        129.,
                        mint().alpha(0.15),
                        mint(),
                        Studio::stack_sources,
                    )
                    .help(
                        "Place all matching files at the playhead, each on a new track · One Undo",
                    ),
                );
            } else {
                bar = bar.child(heading("Only files you choose · This session"));
            }
        }
        Tab::Imports => {
            bar = bar
                .child(chip("refresh", "Refresh", 75., raised(), main(), |s| {
                    s.source_tab(Tab::Imports);
                    s.act(Command::Files);
                }))
                .child(
                    copy_path("import-path", root(s).join("imports"), (w - 285.).max(150.)).h(28.),
                );
        }
        Tab::Song => bar = bar.child(heading("Full dry sources · Before clip edits")),
    }
    if n > count {
        let end = n - count;
        bar = bar
            .child(el().grow(1.))
            .child(heading(format!("{}–{} of {n}", first + 1, first + count)))
            .child(
                tool("sources-prev", "Previous page", &BACK, main(), move |s| {
                    s.ui.dialog.sources.first = first.saturating_sub(count);
                })
                .h(28.),
            )
            .child(
                tool("sources-next", "Next page", &NEXT, main(), move |s| {
                    s.ui.dialog.sources.first = (first + count).min(end);
                })
                .h(28.),
            );
    }
    bar
}

fn waveform(s: &Studio, audio: &Audio, w: f32) -> El {
    let live = &s.ui.live;
    let width = w - 16.;
    live.audition_width.set(width);
    s.position_source_cursor();
    let wave = crate::ui::arrange::waveform(&audio.sample, width, 45., mint(), 0., 1.);
    panel(w, 55., base())
        .key("source-wave")
        .radius(7.)
        .help("Click or drag to cue · Only Listen starts playback")
        .label("Cue source audio")
        .cursor(rune::Cursor::Pointer)
        .child(rune::canvas(wave).size(width, 45.).absolute(8., 5.).inert())
        .child(
            rule(8., 3., 2., 49.)
                .fill(main())
                .live_offset(&live.audition),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if !d.cancelled() {
                s.seek_source(((d.x - 8.) / width) as f64);
            }
        })
}

fn inspect(s: &Studio, w: f32) -> El {
    let b = s.sources();
    let details = col().w(w).h(119.).gap(7.);
    if let Some(problem) = &b.problem {
        return details.child(txt(problem, 13., 580., red()).w(w).wrap_anywhere());
    }
    if b.pending.is_some() {
        return details
            .child(
                line_of(w)
                    .child(heading(format!("Preparing audio · {}%", b.percent)))
                    .child(el().grow(1.))
                    .child(chip(
                        "source-cancel",
                        "Cancel",
                        78.,
                        raised(),
                        main(),
                        Studio::close_sources,
                    )),
            )
            .child(panel(w, 4., raised()).child(panel(w * b.percent as f32 / 100., 4., mint())));
    }
    let at = s.timeline().stamp(s.status.beat);
    if let Some(audio) = &b.audio {
        let sample = &audio.sample;
        let layout = if audio.channels == 1 {
            "Mono"
        } else {
            "Stereo"
        };
        let time = if sample.seconds() < 1. {
            format!("{} ms", (sample.seconds() * 1000.).round() as usize)
        } else {
            clock((sample.seconds() * 10.).round() as u64)
        };
        let time = if b.offset > 0. && sample.seconds() >= 1. {
            format!("{} / {time}", clock((b.offset * 10.).floor() as u64))
        } else {
            time
        };
        let meta = format!(
            "{}  ·  {layout}  ·  {} kHz  ·  {time}",
            audio.format,
            sample.sample_rate as f64 / 1000.
        );
        let mut buttons = line_of(w)
            .child(
                titled(
                    "source-play",
                    if b.listening { "Pause" } else { "Listen" },
                    if b.listening { &PAUSE } else { &PLAY },
                    86.,
                    mint(),
                    Studio::toggle_source,
                )
                .fill(mint().alpha(0.15)),
            )
            .child(tool(
                "source-rewind",
                "Return to start",
                &HOME,
                sub(),
                |s| s.seek_source(0.),
            ));
        buttons = buttons.child(el().grow(1.)).child(
            titled("source-sampler", "Sampler", &KEYS, 96., main(), |s| {
                s.place_source(None, true)
            })
            .fill(raised())
            .help("New sampler track · Play from C4 or draw notes"),
        );
        if let Some(track) = s.track() {
            let id = track.id;
            let title = if w > 550. {
                format!("On {}", track.name)
            } else {
                "On track".to_owned()
            };
            let width = if w > 550. { 132. } else { 79. };
            buttons = buttons.child(
                action("source-insert", &title, width, 32.)
                    .fill(raised())
                    .child(txt(title, 12., 600., main()).max_w(width - 14.))
                    .on_press(move |s: &mut Studio| s.place_source(Some(id), false))
                    .help(format!(
                        "Add to {} at {at} · Keeps its sound and clips",
                        track.name
                    )),
            );
        }
        buttons = buttons.child(
            chip(
                "source-place",
                &format!("New track · {at}"),
                135.,
                accent(),
                ink(),
                |s| s.place_source(None, false),
            )
            .h(32.),
        );
        return details
            .key("audio-preview")
            .child(
                line_of(w)
                    .h(18.)
                    .child(txt(&sample.name, 14., 650., main()).max_w(w - 286.))
                    .child(el().grow(1.))
                    .child(heading(meta)),
            )
            .child(waveform(s, audio, w))
            .child(buttons);
    }
    if let Some(item) = b.selected.and_then(|i| s.source_item(i)).filter(Item::midi) {
        return details
            .child(txt(item.name, 14., 650., main()).max_w(w))
            .child(info(
                "MIDI · Add notes as editable tracks, then choose their sounds.",
                w,
            ))
            .child(
                chip(
                    "source-midi",
                    &format!("Add tracks · {at}"),
                    149.,
                    accent(),
                    ink(),
                    |s| s.place_source(None, false),
                )
                .h(32.),
            );
    }
    details.key("source-hints").child(divider(w)).child(txt("WAV   ·   FLAC   ·   MP3   ·   AIFF   ·   Ogg Vorbis   ·   MIDI", 13., 610., main()))
        .child(info(format!("Select audio to see its waveform. Listen when you’re ready, then place it at the playhead ({at}) or load a sampler."), w))
        .child(heading("↑ ↓  Browse      Enter  Listen or pause      Ctrl Enter  New track"))
}

pub(in crate::ui::dialogs) fn view(s: &Studio, w: f32, h: f32) -> El {
    let matches = s.matching_sources();
    let count = rows(s, h);
    let first = s.sources().first.min(matches.len().saturating_sub(count));
    col()
        .w(w)
        .gap(9.)
        .on_drop_files(|s: &mut Studio, paths, _| s.drop_paths(paths))
        .child(top(s, w))
        .child(files(s, w, count, &matches, first))
        .child(directory(s, w, count, &matches, first))
        .child(inspect(s, w))
}
