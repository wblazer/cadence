use super::*;
use anyhow::{Context, Result, ensure};
use cadence_audio::Bounce;

pub(super) struct Editor {
    range: ExportRange,
    tail: ExportTail,
    start: TextEdit,
    end: TextEdit,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            range: ExportRange::Song,
            tail: ExportTail::Release,
            start: TextEdit::new(""),
            end: TextEdit::new(""),
        }
    }
}

fn position(p: &Project, text: &str) -> Result<f64> {
    let text = text.trim();
    if let Some(bar) = text.strip_prefix('#') {
        let index = bar.parse::<usize>().context("Use #1 for the first bar.")?;
        Ok(p.bar_start(index.checked_sub(1).context("Bars start at #1.")?))
    } else {
        text.parse()
            .context("Enter a beat from zero or a bar like #3.")
    }
}

impl Editor {
    fn span(&self, s: &Studio) -> Result<ExportSpan> {
        let p = s.session.project();
        let (start, end) = if self.range == ExportRange::Custom {
            (
                Some(position(p, &self.start.text)?),
                Some(position(p, &self.end.text)?),
            )
        } else {
            (None, None)
        };
        Ok(s.export_span(self.range, start, end)?.0)
    }

    fn choose(s: &mut Studio, range: ExportRange) {
        let current = &s.ui.dialog.export;
        if range == current.range {
            return;
        }
        let initial = (range == ExportRange::Custom
            && current.start.text.is_empty()
            && current.end.text.is_empty())
        .then(|| {
            current
                .span(s)
                .unwrap_or_else(|_| ExportSpan::song(s.session.project()))
        });
        let e = &mut s.ui.dialog.export;
        if let Some(span) = initial {
            e.start = TextEdit::new(span.start.to_string());
            e.end = TextEdit::new(span.end.to_string());
        }
        if (e.range == ExportRange::Song) != (range == ExportRange::Song) {
            e.tail = if range == ExportRange::Song {
                ExportTail::Release
            } else {
                ExportTail::Exact
            };
        }
        e.range = range;
        s.notice = None;
    }
}

pub(super) fn command(s: &Studio, name: String, overwrite: bool) -> Result<Command> {
    let d = &s.ui.dialog;
    let e = &d.export;
    let span = e.span(s)?;
    let report = preview(s, span)?;
    let custom = e.range == ExportRange::Custom;
    Ok(Command::Export {
        name: Some(name),
        format: d.format,
        sample_rate: Some(d.rate),
        range: e.range,
        if_side: None,
        start: custom.then_some(span.start),
        end: custom.then_some(span.end),
        tail: (d.format != Format::Midi).then_some(e.tail),
        max_zip_bytes: report.zip_budget,
        preview: false,
        overwrite,
    })
}

pub(super) fn source(s: &Studio, w: f32) -> El {
    let p = s.session.project();
    let (side, color) = match s.session.variation() {
        Some(v) if v.side == Side::B => (format!("B  ·  {}", v.entry.label), lilac()),
        Some(_) => ("A  ·  Original song".into(), mint()),
        None => (p.name.clone(), sub()),
    };
    let solo = p.tracks.iter().filter(|t| t.solo).count();
    let scope = if solo > 0 {
        format!("Solo ×{solo}")
    } else if s.ui.dialog.format == Format::Midi {
        "Score".into()
    } else {
        "Full mix".into()
    };
    row()
        .gap(10.)
        .center_y()
        .child(txt(side, 12.5, 610., color).max_w((w - 236.).max(48.)))
        .child(panel(1., 14., line()))
        .child(txt(
            scope,
            12.,
            660.,
            if solo > 0 { accent() } else { main() },
        ))
}

fn input(e: &Editor, first: bool, w: f32) -> El {
    let (field, key, title) = if first {
        (&e.start, "export-start", "From")
    } else {
        (&e.end, "export-end", "To")
    };
    let width = if first { 39. } else { 23. };
    line_of(w).child(heading(title).w(width)).child(
        text_input(field, TextStyle::new(13., 600.))
            .key(key)
            .label(title)
            .single_line()
            .color(main())
            .fill(base())
            .radius(6.)
            .focus_ring(1.5, 0., mint())
            .padding(7.)
            .size(w - width - 7., 31.)
            .on_edit(move |s: &mut Studio| {
                let e = &mut s.ui.dialog.export;
                if first { &mut e.start } else { &mut e.end }
            })
            .on_submit(|s: &mut Studio, _| s.submit_dialog()),
    )
}

fn audio(s: &Studio, w: f32) -> El {
    let d = &s.ui.dialog;
    let mut row = line_of(w);
    let tail_w = (w * 0.45).min(228.);
    for (rate, label) in [(44100, "44.1 kHz"), (48000, "48 kHz"), (96000, "96 kHz")] {
        row = row.child(
            option(
                format!("rate-{rate}"),
                label,
                (w - tail_w - 29.) / 3.,
                d.rate == rate,
                accent(),
                move |s| s.ui.dialog.rate = rate,
            )
            .help(format!("{rate} Hz")),
        );
    }
    let x = d.export.tail;
    let seconds = release(s);
    row.child(panel(1., 17., line()))
        .child(
            option(
                "export-exact",
                "Exact",
                (tail_w - 7.) * 0.39,
                x == ExportTail::Exact,
                mint(),
                |s| s.ui.dialog.export.tail = ExportTail::Exact,
            )
            .help("Only the marked frames. No padding or fade."),
        )
        .child(
            option(
                "export-tail",
                &format!("Tails +{seconds}s"),
                (tail_w - 7.) * 0.61,
                x == ExportTail::Release,
                mint(),
                |s| s.ui.dialog.export.tail = ExportTail::Release,
            )
            .help(
                "Stop notes and audio at the end. Print releases and effects; fade the last 80 ms.",
            ),
        )
}

fn release(s: &Studio) -> String {
    let p = s.session.project();
    let rate = s.ui.dialog.rate;
    let extra = cadence_audio::export_frames(p, rate) - p.sample_at(p.length, rate);
    let text = format!("{:.2}", extra as f64 / rate as f64);
    text.trim_end_matches('0').trim_end_matches('.').into()
}

struct Preview {
    seconds: f64,
    detail: String,
    hint: String,
    warn: bool,
    zip_budget: Option<u64>,
}

fn preview(s: &Studio, span: ExportSpan) -> Result<Preview> {
    let p = s.session.project();
    let d = &s.ui.dialog;
    if d.format == Format::Midi {
        let ticks = crate::midi::tick(span.end - span.start);
        ensure!(ticks != 0, "Choose at least one MIDI tick (1/960 beat).");
        let notes = crate::midi::has_notes_in(p, span);
        return Ok(Preview {
            seconds: p.seconds_between(span.start, span.end),
            detail: format!("{ticks} ticks  ·  960 PPQ"),
            hint: if notes {
                "Notes, controls & tempo map. Mute and solo apply. No audio."
            } else {
                "No MIDI notes here. Check mute and solo, or use WAV."
            }
            .into(),
            warn: !notes,
            zip_budget: None,
        });
    }
    p.require_audio()?;
    let bounce = Bounce::new(p, d.rate, span, d.export.tail)?;
    let frames = bounce.frames();
    let seconds = frames as f64 / d.rate as f64;
    if d.format == Format::Stems {
        let plan = bounce.stem_plan(&root(s).join("exports"))?;
        plan.check()?;
        let large = !plan.fits_zip32();
        let mut detail = format!("Up to {}", plan.size_label());
        if large && let Some(free) = plan.available_bytes {
            detail.push_str(&format!(
                " · {:.2} GiB free",
                free as f64 / (1u64 << 30) as f64
            ));
        }
        let hint = if large {
            let t = plan.render_seconds.ceil() as u64;
            format!(
                "ZIP64 possible · {}:{:02} at 1× · {}s write at 100 MiB/s",
                t / 60,
                t % 60,
                plan.write_seconds()
            )
        } else {
            "Float32 outputs + FX. Play the 24-bit master separately.".into()
        };
        return Ok(Preview {
            seconds,
            detail,
            hint,
            warn: large,
            zip_budget: Some(plan.upper_bytes),
        });
    }
    ensure!(
        d.format != Format::Wav || frames * 6 + 128 <= u32::MAX as u64,
        "Over 4 GiB WAV limit. Shorten the range or lower the rate."
    );
    let hint = if d.export.range == ExportRange::Selection {
        "Clip bounds set the time only. Other audible parts stay in."
    } else if d.export.tail == ExportTail::Exact {
        "Exact mix excerpt. Includes earlier sound. No fade or padding."
    } else {
        "Notes stop at the end. Releases and FX ring out, then fade."
    };
    Ok(Preview {
        seconds,
        detail: format!("{frames} frames  ·  24-bit"),
        hint: hint.into(),
        warn: false,
        zip_budget: None,
    })
}

fn destination(s: &Studio, width: f32) -> El {
    let d = &s.ui.dialog;
    let name = d.input.text.trim();
    let suffix = format!(".{}", d.format.extension());
    let stem = name.strip_suffix(&suffix).unwrap_or(name);
    let folder = root(s).join("exports").display().to_string();
    let title = format!("Copy exports folder · {folder}");
    action("save-dir", &title, width, 34.)
        .fill(base())
        .gap(6.)
        .px(10.)
        .child(label("exports /", 12., dim()))
        .child(txt(format!("{stem}{suffix}"), 12., 580., sub()).max_w(width - 112.))
        .child(el().grow(1.))
        .child(glyph(&DUP, 15., sub()))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.copy(folder.clone());
            s.message("Exports folder path copied");
        })
}

fn summary(s: &Studio, span: ExportSpan, preview: Preview, w: f32, compact: bool) -> El {
    let p = s.session.project();
    let ms = (preview.seconds * 1000.).round() as u64;
    let time = format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000);
    let bounds = format!("{}  →  {}", p.stamp(span.start), p.stamp(span.end));
    let pad = if compact { 0. } else { 12. };
    let width = w - pad * 2.;
    let mut card = col().w(w).gap(if compact { 3. } else { 8. });
    if !compact {
        let scale = width as f64 / p.seconds_at(p.length);
        let x = (p.seconds_at(span.start) * scale) as f32;
        let length = ((p.seconds_between(span.start, span.end) * scale) as f32).max(2.);
        let bar = panel(width, 4., line()).radius(2.).child(
            panel(length, 4., mint())
                .radius(2.)
                .absolute(x.min(width - length), 0.),
        );
        card = card.padding(pad).fill(base()).radius(8.).child(bar);
    }
    card.child(
        line_of(width)
            .child(txt(bounds, 12., 620., mint()).max_w(width * 0.4))
            .child(el().grow(1.))
            .child(txt(time, if compact { 13. } else { 15. }, 690., main()))
            .child(label(preview.detail, 11.5, sub())),
    )
    .child(
        txt(
            preview.hint,
            12.,
            510.,
            if preview.warn { accent() } else { sub() },
        )
        .w(width)
        .wrap(),
    )
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let compact = h < 485.;
    let d = &s.ui.dialog;
    let e = &d.export;
    let name = entry(s, w, "Name")
        .size(w, if compact { 33. } else { 41. })
        .padding(if compact { 7. } else { 11. });
    let mut form = body(w)
        .gap(if h < 400. {
            5.
        } else if compact {
            8.
        } else {
            12.
        })
        .child(name);
    let mut formats = line_of(w);
    for (kind, title) in [
        (Format::Wav, "WAV"),
        (Format::Flac, "FLAC"),
        (Format::Stems, "Stems ZIP"),
        (Format::Midi, "MIDI"),
    ] {
        formats = formats.child(option(
            kind.extension(),
            title,
            (w - 21.) / 4.,
            kind == d.format,
            accent(),
            move |s| s.ui.dialog.format = kind,
        ));
    }
    let count = s.clip_ids().len();
    let selected = if count > 1 {
        format!("{count} clips")
    } else {
        "Clip".into()
    };
    let mut ranges = line_of(w);
    for (range, title) in [
        (ExportRange::Song, "Whole song"),
        (ExportRange::Loop, "Loop"),
        (ExportRange::Selection, &selected),
        (ExportRange::Custom, "Custom"),
    ] {
        ranges = ranges.child(
            option(
                format!("export-{range:?}"),
                title,
                (w - 21.) / 4.,
                range == e.range,
                mint(),
                move |s| Editor::choose(s, range),
            )
            .help(match range {
                ExportRange::Song => "From beat zero to the end of this side",
                ExportRange::Loop => "The saved loop markers, even when looping is off",
                ExportRange::Selection => {
                    "Use clip bounds without soloing. Includes all audible parts."
                }
                ExportRange::Custom => "Type zero-based quarter beats or #bar. End is excluded.",
            }),
        );
    }
    form = form.child(formats).child(ranges);
    if e.range == ExportRange::Custom {
        let field = (w - 122.) / 2.;
        form = form.child(
            line_of(w)
                .child(input(e, true, field))
                .child(input(e, false, field))
                .child(label("Beat 0 or #bar", 11.5, sub())),
        );
    }
    if d.format != Format::Midi {
        form = form.child(audio(s, w));
    }
    let report = e.span(s).and_then(|span| Ok((span, preview(s, span)?)));
    let valid = report.is_ok();
    form = form.child(match report {
        Ok((span, data)) => summary(s, span, data, w, compact),
        Err(err) => txt(err.to_string(), 12.5, 580., red()).w(w).wrap_anywhere(),
    });
    let button = if valid {
        primary(
            "confirm-save",
            &format!("Export .{}", d.format.extension()),
            127.,
            Studio::submit_dialog,
        )
    } else {
        panel(127., 34., raised())
            .radius(6.)
            .center()
            .child(heading("Export"))
    };
    form.child(line_of(w).child(destination(s, w - 134.)).child(button))
}
