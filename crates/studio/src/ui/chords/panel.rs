use super::*;
use cadence_core::NoteInput;

fn tint(degree: u8) -> Color {
    lane([4, 2, 6, 1, 0, 5, 3][degree as usize - 1])
}

fn spelling(name: &str) -> String {
    name.replace("dim", "°")
}

fn range(d: &Draft) -> String {
    let beats = d.palette.beats;
    if beats % 4. == 0. {
        if beats == 4. {
            "1 bar".into()
        } else {
            format!("{} bars", beats as usize / 4)
        }
    } else if beats == 1. {
        "1 beat".into()
    } else {
        let span = format!("{beats:.2}");
        format!("{} beats", span.trim_end_matches('0').trim_end_matches('.'))
    }
}

fn keys(d: &Draft, w: f32) -> El {
    let p = &d.palette;
    let minor = p.minor;
    let title = match p.suggested_key.as_ref() {
        Some(k) if *k == p.key => "Suggested key",
        None if p.key == "C" => "Starting key",
        _ => "Your key",
    };
    let tonic = p.key.trim_end_matches('m');
    let mut strip = row()
        .size(w, 32.)
        .center_y()
        .gap(7.)
        .child(txt(title, 12., 600., sub()).w(92.))
        .child(
            row()
                .h(32.)
                .radius(6.)
                .fill(base())
                .center_y()
                .child(tool(
                    "chords-prev",
                    "Lower the key by a semitone",
                    &BACK,
                    sub(),
                    move |s| transpose(s, 11, minor),
                ))
                .child(
                    el().size(32., 32.)
                        .center()
                        .child(txt(tonic, 16., 680., main())),
                )
                .child(tool(
                    "chords-next",
                    "Raise the key by a semitone",
                    &NEXT,
                    sub(),
                    move |s| transpose(s, 1, minor),
                )),
        );
    for (mode, name) in [(false, "Major"), (true, "Minor")] {
        let active = minor == mode;
        strip = strip.child(chip(
            format!("chords-{name}"),
            name,
            58.,
            if active {
                lilac().alpha(0.16)
            } else {
                raised()
            },
            if active { lilac() } else { sub() },
            move |s| transpose(s, 0, mode),
        ));
    }
    strip.child(el().grow(1.)).child(
        action("chords-reset", "Reset the key and progression", 73., 28.)
            .gap(5.)
            .child(glyph(&REPEAT, 14., sub()))
            .child(txt("Reset", 12., 580., sub()))
            .on_press(reset),
    )
}

fn keyboard(chord: &Chord, w: f32, h: f32, tint: Color) -> El {
    let keys = chord.pitches.map(|p| p % 12);
    let step = w / 7.;
    let mut shape = Shape::new();
    for (i, pitch) in [0, 2, 4, 5, 7, 9, 11].into_iter().enumerate() {
        let color = if keys.contains(&pitch) {
            tint
        } else {
            main().alpha(0.27)
        };
        shape = shape.rounded_rect([i as f32 * step, 0., step - 0.9, h], 1.1, color);
    }
    for (i, pitch) in [(1, 1), (2, 3), (4, 6), (5, 8), (6, 10)] {
        let x = i as f32 * step - step * 0.36 - 0.45;
        shape = shape.rounded_rect([x, 0., step * 0.72, h * 0.61], 0.8, base());
        if keys.contains(&pitch) {
            shape = shape.rounded_rect([x + 0.8, 0., step * 0.72 - 1.6, h * 0.61 - 1.2], 0.6, tint);
        }
    }
    canvas(shape).size(w, h).inert()
}

fn pad(s: &Studio, chord: &Chord, w: f32, short: bool, suggested: bool) -> El {
    let degree = chord.degree;
    let shade = tint(degree);
    let narrow = w < 73.;
    let title = spelling(&chord.name);
    let names = chord.notes.join(" ");
    let label = format!("{degree} · {title} · {} · {names}", chord.mood);
    let hot = matches!(s.ui.chords.sound, Some(Sound::Chord { degree: n, .. }) if n == degree);
    let h = if short { 100. } else { 142. };
    let mut info = col()
        .w(w)
        .center()
        .gap(if short { 2. } else { 5. })
        .child(txt(
            title,
            if narrow || short { 18. } else { 22. },
            690.,
            shade,
        ))
        .child(txt(
            chord.mood,
            if narrow { 10.5 } else { 12. },
            600.,
            main(),
        ));
    if !short {
        info = info.child(el().h(5.));
    }
    info = info
        .child(keyboard(
            chord,
            w - if narrow { 11. } else { 20. },
            if short { 16. } else { 23. },
            shade,
        ))
        .child(txt(names, if narrow { 10. } else { 11.5 }, 540., sub()).max_w(w - 3.));
    let mut tile = action(format!("chords-pad-{degree}"), &label, w, h)
        .fill(if hot {
            base().mix(shade, 0.32)
        } else {
            base().mix(shade, 0.055)
        })
        .border(1., if hot { shade } else { shade.alpha(0.23) })
        .radius(9.)
        .child(txt(degree.to_string(), 11., 650., shade).absolute(7., 4.))
        .child(el().size(w, h - 13.).center().absolute(0., 13.).child(info))
        .on_drag(move |s: &mut Studio, drag, tx| {
            tx.instant();
            match drag.phase {
                Phase::Down => pick(s, degree, Press::Pointer),
                Phase::Up => release(s, Press::Pointer, drag.cancelled()),
                _ => (),
            }
        })
        .on_key(move |s: &mut Studio, k, _| {
            if k.key != Key::Enter {
                return false;
            }
            pick(s, degree, Press::Tap);
            true
        });
    if suggested {
        tile = tile.child(glyph(&MAGIC, 14., shade).absolute(w - 21., 4.));
    }
    tile
}

fn roll(notes: &[NoteInput], start: f64, step: f64, w: f32, h: f32, color: Color) -> El {
    let mut shape = Shape::new();
    for i in 1..4 {
        shape = shape.rect([(w * i as f32 / 4.).round(), 0., 1., h], main().alpha(0.08));
    }
    let thickness = (h / 10.).clamp(2., 4.);
    let lo = notes.iter().map(|n| n.pitch).min().unwrap_or(48);
    let hi = notes.iter().map(|n| n.pitch).max().unwrap_or(70);
    let span = f32::from(hi - lo + 4);
    for n in notes
        .iter()
        .filter(|n| n.start >= start && n.start < start + step)
    {
        let x = ((n.start - start) / step) as f32 * w;
        let y = f32::from(hi - n.pitch + 2) / span * (h - thickness);
        let length = ((n.length / step) as f32 * w - 1.).max(2.).min(w - x);
        shape = shape.rounded_rect(
            [x, y, length, thickness],
            1.,
            color.alpha(0.46 + 0.71 * n.velocity),
        );
    }
    canvas(shape).size(w, h).inert()
}

fn progression(s: &Studio, d: &Draft, w: f32, short: bool) -> El {
    let gap = 6.;
    let cw = (w + gap) / d.degrees.len() as f32 - gap;
    let h = if short { 62. } else { 86. };
    let notes = d.palette.notes(&d.degrees, d.feel).unwrap_or_default();
    let mut strip = row().size(w, h).gap(gap);
    for (i, &degree) in d.degrees.iter().enumerate() {
        let color = tint(degree);
        let active = i == d.cursor;
        let name = spelling(&d.palette.chords[degree as usize - 1].name);
        let label = format!("Step {} · {name} · Listen and choose this step", i + 1);
        let head = row()
            .size(cw - 22., 23.)
            .center_y()
            .gap(7.)
            .child(txt(
                format!("{:02}", i + 1),
                11.,
                610.,
                if active { main() } else { dim() },
            ))
            .child(txt(name, 16., 650., color))
            .child(el().grow(1.))
            .child(glyph(&PENCIL, 14., if active { main() } else { clear() }));
        let plot = roll(
            &notes,
            i as f64 * d.step(),
            d.step(),
            cw - 22.,
            h - 36.,
            color,
        );
        let item = action(format!("chords-slot-{i}"), &label, cw, h)
            .fill(if active {
                base().mix(color, 0.13)
            } else {
                base()
            })
            .border(
                if active { 1.5 } else { 1. },
                if active { color } else { line() },
            )
            .radius(8.)
            .child(col().gap(2.).child(head).child(plot))
            .on_press(move |s: &mut Studio| focus(s, i));
        strip = strip.child(item);
    }
    if let Some(Sound::Loop { needle, width, .. }) = &s.ui.chords.sound {
        width.set(w - 2.);
        strip = strip.child(crate::ui::live::cursor(h, needle, false));
    }
    strip
}

fn controls(s: &Studio, d: &Draft, w: f32) -> El {
    let compact = w < 580.;
    let mut bottom = row().size(w, 34.).center_y().gap(6.);
    for f in d.palette.feels {
        let active = d.feel == f;
        let (icon, hint) = match f {
            Feel::Hold => (&NOTES, "Hold the notes together"),
            Feel::Pulse => (&SOUND, "Play short, syncopated chords"),
            Feel::Ripple => (&ARP, "Let the notes ring out one by one"),
        };
        let fg = if active { mint() } else { sub() };
        let mut button = action(
            format!("chords-feel-{f:?}"),
            hint,
            if compact { 60. } else { 81. },
            32.,
        )
        .fill(if active { mint().alpha(0.13) } else { raised() })
        .gap(6.);
        if !compact {
            button = button.child(glyph(icon, 15., fg));
        }
        bottom = bottom.child(
            button
                .child(txt(f.name(), 12., 600., fg))
                .on_press(move |s: &mut Studio| feel(s, f)),
        );
    }
    let running = looping(s);
    let play = if running { "Stop" } else { "Hear loop" };
    bottom
        .child(el().grow(1.))
        .child(
            action(
                "chords-listen",
                "Play or stop with the song · Space",
                if compact { 105. } else { 147. },
                34.,
            )
            .fill(if running { mint().alpha(0.14) } else { base() })
            .gap(6.)
            .child(glyph(if running { &STOP } else { &PLAY }, 15., mint()))
            .child(txt(play, 12.5, 610., main()))
            .child(txt(if compact { "" } else { "Space" }, 11., 540., dim()))
            .on_press(toggle),
        )
        .child(
            action(
                "chords-propose",
                "Try on a new track as take B",
                if compact { 123. } else { 141. },
                34.,
            )
            .fill(lilac())
            .gap(8.)
            .hover_brightness(1.1)
            .child(txt("Try as take B", 13., 670., ink()))
            .child(glyph(&ARROW, 16., ink()))
            .on_press(propose),
        )
}

pub(super) fn palette(s: &Studio, w: f32, d: &Draft) -> El {
    let short = s.ui.live.layout.get().h < 555.;
    let narrow = w < 580.;
    let gap = if narrow { 5. } else { 7. };
    let pad_width = (w - gap * 6.) / 7.;
    let mut pads = row().w(w).gap(gap);
    for chord in &d.palette.chords {
        let suggested = chord.degree == d.palette.suggested[d.cursor];
        pads = pads.child(pad(s, chord, pad_width, short, suggested));
    }
    let mut hint = row()
        .size(w, 20.)
        .center_y()
        .gap(6.)
        .child(txt(
            if narrow {
                "Click or press 1–7 to fill each step"
            } else {
                "Click a chord or press 1–7 to fill each step"
            },
            12.,
            560.,
            main(),
        ))
        .child(el().grow(1.));
    let recommended = d.palette.suggested[d.cursor];
    let name = spelling(&d.palette.chords[recommended as usize - 1].name);
    let source = match d.palette.basis {
        Basis::Blank => format!("Try {name} here"),
        Basis::Clip => format!("From the phrase · {name}"),
        Basis::Song => format!("From the song · {name}"),
    };
    hint = hint.child(glyph(&MAGIC, 14., tint(recommended))).child(txt(
        source,
        11.5,
        590.,
        tint(recommended),
    ));
    let mut title = row()
        .size(w, 26.)
        .center_y()
        .gap(8.)
        .child(txt(
            format!("Step {} of {}", d.cursor + 1, d.degrees.len()),
            12.5,
            650.,
            main(),
        ))
        .child(txt("·", 12., 600., dim()))
        .child(txt("Pick a step, then a chord", 12., 510., sub()));
    if !narrow && d.degrees.len() > 1 {
        let n = d.degrees.len();
        for (delta, icon, label) in [(n - 1, &BACK, "Previous step"), (1, &NEXT, "Next step")] {
            let index = (d.cursor + delta) % n;
            title = title.child(
                action(format!("chords-{label}"), label, 26., 26.)
                    .fill(raised())
                    .child(glyph(icon, 14., sub()))
                    .on_press(move |s: &mut Studio| focus(s, index)),
            );
        }
    }
    title = title
        .child(el().grow(1.))
        .child(txt(range(d), 12., 560., sub()))
        .child(
            action("chords-undo", "Undo last pick · Backspace", 96., 26.)
                .gap(6.)
                .fill(raised())
                .child(glyph(&UNDO, 14., sub()))
                .child(txt(
                    "Undo pick",
                    11.5,
                    560.,
                    if d.undo.is_empty() { dim() } else { main() },
                ))
                .on_press(undo),
        );
    let mut content = col()
        .w(w)
        .gap(if short { 6. } else { 12. })
        .child(keys(d, w))
        .child(hint)
        .child(pads)
        .child(title)
        .child(progression(s, d, w, short))
        .child(controls(s, d, w));
    if !short {
        let phrase = s.clip().map_or("Loop", |c| c.name.as_str());
        content = content.child(
            row()
                .size(w, 18.)
                .center_y()
                .gap(6.)
                .child(glyph(&NOTES, 14., sub()))
                .child(txt(phrase, 12., 560., sub()).max_w(w - 330.))
                .child(el().grow(1.))
                .child(txt(
                    format!("New track · {} · Keep to edit the notes", harmony::PRESET),
                    12.,
                    500.,
                    sub(),
                )),
        );
    }
    content
}
