use super::*;
use crate::{
    capture::Phase,
    takes::{Editor, Listen, Roll},
};
use rune::{Key, KeyEvent};

mod lanes;
#[cfg(test)]
mod tests;

fn state(s: &mut Studio) -> &mut Editor {
    s.input.editor.as_mut().unwrap()
}

pub(in crate::ui) fn key(s: &mut Studio, k: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.key_repeat() {
        return true;
    }
    if k.key == Key::Escape {
        let idle = s
            .input
            .take
            .as_ref()
            .is_none_or(|t| t.phase == Phase::Review);
        let e = state(s);
        if e.paint.is_some() {
            e.paint = None;
            tx.cancel_pointer();
        } else if e.browse.is_some() {
            e.browse = None;
        } else if e.setup && idle {
            e.setup = false;
        } else if e.confirm {
            e.confirm = false;
        } else {
            s.cancel_takes();
        }
        return true;
    }
    let space = matches!(&k.key,Key::Text(t) if t==" ");
    if s.input
        .take
        .as_ref()
        .is_some_and(|t| t.phase != Phase::Review)
    {
        if space {
            s.stop_capture();
        }
        return true;
    }
    let e = state(s);
    if e.confirm || e.browse.is_some() || e.setup {
        return false;
    }
    if space {
        if s.status.playing {
            s.stop_review();
        } else {
            s.hear(Listen::Comp);
        }
    } else if k.key == Key::Command('z') {
        s.revise_takes(None);
    } else {
        return false;
    }
    true
}

fn bar(w: f32) -> El {
    row().w(w).gap(5.).center_y()
}
fn toggle(key: &str, name: &str, w: f32, on: bool, f: impl Fn(&mut Studio) + 'static) -> El {
    chip(
        key,
        name,
        w,
        if on { mint().alpha(0.14) } else { raised() },
        if on { mint() } else { main() },
        f,
    )
}

fn transport(s: &Studio, e: &Editor, w: f32) -> El {
    let playing = s.status.playing;
    let compact = w < 576.;
    let play = titled(
        "takes-hear",
        if playing { "Stop" } else { "Comp" },
        if playing { &STOP } else { &PLAY },
        86.,
        mint(),
        move |s| {
            if playing {
                s.stop_review();
            } else {
                s.hear(Listen::Comp);
            }
        },
    )
    .fill(mint().alpha(0.13))
    .help("Listen to your comp · Space starts and stops");
    let mut line = bar(w).child(play);
    if !compact {
        line = line.child(txt(&e.lead().name, 13., 630., main()).max_w(w - 528.));
    }
    line.child(el().grow(1.))
        .child(
            toggle(
                "takes-solo",
                if e.solo { "Solo" } else { "Mix" },
                52.,
                e.solo,
                |s| {
                    let e = state(s);
                    e.solo = !e.solo;
                    replay(s)
                },
            )
            .help("Toggle between lead solo and the full song"),
        )
        .child(
            toggle(
                "takes-context",
                if compact { "± 1" } else { "Context" },
                if compact { 49. } else { 76. },
                e.context,
                |s| {
                    let e = state(s);
                    e.context = !e.context;
                    s.stop_review();
                    s.hear(Listen::Comp)
                },
            )
            .help("Loop an extra beat on each side"),
        )
        .child(
            titled("takes-clip", "Clip", &PLUS, 69., main(), |s| {
                s.stop_review();
                state(s).browse = Some(0);
            })
            .fill(raised())
            .help("Use an existing audio clip as a take"),
        )
        .child(
            titled("takes-record", "Punch…", &MIC, 96., red(), |s| {
                s.stop_review();
                state(s).setup = true;
            })
            .fill(red().alpha(0.11))
            .help("Set up a punch or loop recording · Does not open input"),
        )
}

fn replay(s: &mut Studio) {
    if let Some(mode) = state(s).listening.take() {
        s.hear(mode);
    }
}

fn change_range(s: &mut Studio, range: [f64; 2]) {
    s.stop_review();
    let e = state(s);
    e.range = range;
    e.note.clear();
    if range[0] < e.view[0] || range[1] > e.view[1] {
        let a = e.axis();
        e.view = [a.start, a.end];
    }
}

fn marks(e: &Editor, w: f32) -> El {
    let a = e.axis();
    let loop_start = e.doc.loop_start.max(a.start);
    let loop_end = e.doc.loop_end.min(a.end);
    let zoom = e.view != [a.start, a.end];
    let region = if let Some((crate::takes::Brush::Range, x, y)) = e.paint {
        [x.min(y), x.max(y)]
    } else {
        e.range
    };
    let mut line = bar(w)
        .child(
            txt(
                format!(
                    "{}   →   {}",
                    e.doc.stamp(region[0]),
                    e.doc.stamp(region[1])
                ),
                12.,
                620.,
                accent(),
            )
            .max_w((w - 278.).max(100.)),
        )
        .child(el().grow(1.));
    if loop_end - loop_start >= 1. / 16. {
        line = line.child(
            chip("take-loop", "Loop", 50., raised(), main(), move |s| {
                change_range(s, [loop_start, loop_end])
            })
            .help("Mark the song loop"),
        );
    }
    line.child(chip("take-all", "All", 42., raised(), main(), move |s| {
        change_range(s, [a.start, a.end])
    }))
    .child(
        toggle(
            "take-snap",
            if e.snap { "Snap" } else { "Free" },
            56.,
            e.snap,
            |s| state(s).snap = !state(s).snap,
        )
        .help("Snap to the piano roll grid · Shift-drag for free timing"),
    )
    .child(
        toggle(
            "take-focus",
            if zoom { "Fit" } else { "Zoom" },
            58.,
            zoom,
            move |s| {
                let e = state(s);
                e.view = if zoom { [a.start, a.end] } else { e.range };
            },
        )
        .help("Focus the marked range, or show the entire clip"),
    )
}

fn edits(e: &Editor, w: f32) -> El {
    let lane = e.selected;
    let ms = e
        .stack()
        .map_or(12., |t| t.blend * 1000. / e.axis().scale.abs());
    let mut line = bar(w);
    if e.count() > 0 {
        line = line
            .child(chip(
                "blend-minus",
                "−",
                26.,
                raised(),
                main(),
                move |s| {
                    s.revise_takes(Some(CompAction::Blend {
                        ms: (ms / 2.).clamp(1., 250.),
                    }))
                },
            ))
            .child(txt(format!("Fade {ms:.0} ms"), 11.5, 610., sub()).w(75.))
            .child(chip("blend-plus", "+", 26., raised(), main(), move |s| {
                s.revise_takes(Some(CompAction::Blend {
                    ms: (ms * 2.).clamp(1., 250.),
                }))
            }));
        if lane != 0 {
            line = line.child(el().grow(1.));
            if w >= 555. {
                line = line.child(heading(format!("Take {lane}")));
            }
            for (label, ms) in [("−10", -10.), ("−1", -1.), ("+1", 1.), ("+10", 10.)] {
                line = line.child(
                    chip(
                        format!("nudge-{ms}"),
                        label,
                        33.,
                        raised(),
                        main(),
                        move |s| s.revise_takes(Some(CompAction::Nudge { lane, ms })),
                    )
                    .help(format!("Nudge take {lane} by {ms} ms")),
                );
            }
            if w >= 504. {
                line = line.child(label("ms", 11.5, sub()));
            }
        }
        line = line.child(el().grow(1.)).child(
            chip(
                "take-use",
                if lane == 0 { "Restore" } else { "Use range" },
                86.,
                raised(),
                mint(),
                move |s| {
                    let e = state(s);
                    match e.phrase(lane, e.range) {
                        Ok(a) => s.revise_takes(Some(a)),
                        Err(e) => s.error(e.to_string()),
                    }
                },
            )
            .help("Fill the marked range with the selected take · Lead restores the original"),
        );
    } else {
        line = line.child(info(
            "Mark a range above. Add a clip or choose Punch to record.",
            w,
        ));
    }
    line
}

fn footer(e: &Editor, w: f32, rows: usize) -> El {
    let mut line = bar(w);
    let start = e.scroll.min(e.count().saturating_sub(rows));
    let end = (start + rows).min(e.count());
    if e.count() > rows {
        line = line
            .child(tool("takes-up", "Earlier takes", &UP, main(), move |s| {
                let e = state(s);
                e.scroll = start.saturating_sub(rows);
            }))
            .child(label(
                format!("{}–{} / {}", start + 1, end, e.count()),
                11.5,
                sub(),
            ))
            .child(tool("takes-down", "Later takes", &DOWN, main(), move |s| {
                let e = state(s);
                e.scroll = end.min(e.count().saturating_sub(rows));
            }));
    }
    line = line.child(el().grow(1.));
    if e.can_undo() {
        line = line.child(tool(
            "takes-undo",
            "Undo comp edit · Ctrl Z",
            &UNDO,
            main(),
            |s| s.revise_takes(None),
        ));
    }
    if !e.changed() && e.stack().is_some() {
        line = line.child(
            titled(
                "takes-print",
                "Print",
                &EXPORT,
                80.,
                main(),
                Studio::print_takes,
            )
            .fill(raised())
            .help("Print to a regular clip, keeping the muted comp underneath"),
        );
    }
    line = line.child(chip(
        "takes-close",
        if e.changed() { "Cancel" } else { "Close" },
        66.,
        raised(),
        sub(),
        Studio::cancel_takes,
    ));
    if e.changed() {
        let label = if e.stack().is_some_and(|t| !t.picks.is_empty()) {
            "Keep comp"
        } else {
            "Bank takes"
        };
        line =
            line.child(primary("takes-keep", label, 104., Studio::keep_takes).help(
                "Keep all takes and painted phrases in one Undo · Unpainted takes stay silent",
            ));
    }
    line
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let Some(e) = &s.input.editor else {
        return info("Select an audio lead first", w);
    };
    if e.confirm {
        return body(w)
            .child(heading("Set these comp edits aside?"))
            .child(info(
                "Your song stays unchanged. Recordings remain as WAVs in Imports.",
                w,
            ))
            .child(
                bar(w)
                    .child(chip(
                        "comp-drop",
                        "Set aside",
                        106.,
                        raised(),
                        red(),
                        Studio::cancel_takes,
                    ))
                    .child(el().grow(1.))
                    .child(primary("comp-stay", "Keep editing", 115., |s| {
                        state(s).confirm = false
                    })),
            );
    }
    if let Some(t) = s.input.take.as_ref().filter(|t| t.phase != Phase::Review) {
        return recording(s, e, t, w);
    }
    if e.setup {
        return setup(s, e, w);
    }
    let h = if matches!(s.notice, Some((_, _, true))) {
        h - 40.
    } else {
        h
    };
    if let Some(i) = e.browse {
        return browse(e, w, h, i);
    }
    let avail = (h - 303.).clamp(109., 488.);
    let rows = (((avail - 66.) / 44.) as usize).clamp(1, 8);
    let row_h = ((avail - 26.) / (2 + rows.min(e.count())) as f32).clamp(32., 63.);
    let mut content = col()
        .w(w)
        .gap(6.)
        .child(transport(s, e, w))
        .child(marks(e, w))
        .child(lanes::view(s, e, w, row_h, rows));
    if e.count() > 0 {
        let hint = if !e.note.is_empty() {
            &e.note
        } else if w >= 620. {
            "Drag ruler to mark   ·   Click a lane to hear it   ·   Drag to choose phrases   ·   Slide seams in Comp"
        } else {
            "Drag ruler to mark · Click to hear · Drag to choose"
        };
        content = content.child(txt(hint, 11.5, 510., sub()).w(w));
    }
    content.child(edits(e, w)).child(footer(e, w, rows))
}

fn browse(e: &Editor, w: f32, h: f32, offset: usize) -> El {
    let mute = e.mute_source;
    let alignment = bar(w)
        .child(
            titled("take-back", "Back", &BACK, 76., main(), |s| {
                state(s).browse = None
            })
            .fill(raised()),
        )
        .child(el().grow(1.))
        .child(
            toggle("mute-source", "Mute source", 105., mute, move |s| {
                state(s).mute_source = !mute
            })
            .help("Mute just the original audio clip so it doesn’t play twice"),
        )
        .child(toggle("take-align", "At punch in", 99., e.align, |s| {
            state(s).align = true
        }))
        .child(toggle("take-sync", "As arranged", 107., !e.align, |s| {
            state(s).align = false
        }));
    let mut content = col().w(w).gap(7.).child(alignment).child(info(
        "Choose a clip to add a lane. To bring in a file, import it to the song first.",
        w,
    ));
    let rows = (((h - 240.) / 43.) as usize).clamp(2, 12);
    let mut n = 0;
    for t in &e.doc.tracks {
        for c in &t.clips {
            if c.id == e.clip || c.audio.is_none() || c.takes.is_some() {
                continue;
            }
            let i = n;
            n += 1;
            if i < offset || i >= offset + rows {
                continue;
            }
            let at = e.align.then_some(e.range[0]);
            let id = c.id;
            let title = format!("{}   ·   {}", t.name, c.name);
            content = content.child(
                action(format!("take-add-{id}"), &title, w, 36.)
                    .gap(9.)
                    .fill(raised())
                    .child(glyph(&PLUS, 14., mint()))
                    .child(txt(&title, 12.5, 600., main()).w(w - 157.))
                    .child(
                        label(
                            format!(
                                "{:.2} s · {}",
                                e.doc.duration(c.start, c.length),
                                e.doc.stamp(c.start)
                            ),
                            11.5,
                            sub(),
                        )
                        .w(99.),
                    )
                    .on_press(move |s: &mut Studio| {
                        s.revise_takes(Some(CompAction::Add { take: id, at, mute }))
                    }),
            );
        }
    }
    if n == 0 {
        content = content.child(heading("No other audio clips yet."));
    }
    if n > rows {
        content = content.child(
            bar(w)
                .child(tool(
                    "clip-prev",
                    "Previous page",
                    &BACK,
                    main(),
                    move |s| state(s).browse = Some(offset.saturating_sub(rows)),
                ))
                .child(heading(format!(
                    "{}–{} of {n}",
                    offset + 1,
                    (offset + rows).min(n)
                )))
                .child(tool("clip-next", "Next page", &NEXT, main(), move |s| {
                    state(s).browse = Some((offset + rows).min(n - rows))
                })),
        );
    }
    content
}

fn setup(s: &Studio, e: &Editor, w: f32) -> El {
    let [a, b] = e.range;
    let range = format!(
        "{}  →  {}   ·   {:.2} s per pass",
        e.doc.stamp(a),
        e.doc.stamp(b),
        e.doc.seconds_between(a, b)
    );
    let mode = bar(w)
        .child(toggle("pass-once", "Punch once", 103., !e.cycle, |s| {
            state(s).cycle = false
        }))
        .child(toggle("pass-cycle", "Loop passes", 108., e.cycle, |s| {
            state(s).cycle = true
        }))
        .child(el().grow(1.))
        .child(toggle("pass-click", "Click", 63., e.click, |s| {
            let e = state(s);
            e.click = !e.click;
        }));
    let roll = bar(w)
        .child(toggle(
            "pass-count",
            "Count 1 bar",
            109.,
            e.roll == Roll::Count,
            |s| state(s).roll = Roll::Count,
        ))
        .child(toggle(
            "pass-roll",
            "Pre-roll + click",
            125.,
            e.roll == Roll::Backing,
            |s| state(s).roll = Roll::Backing,
        ))
        .child(toggle(
            "pass-off",
            "No lead-in",
            97.,
            e.roll == Roll::Off,
            |s| state(s).roll = Roll::Off,
        ));
    let help = "Your lead drops out at punch in. The backing plays; use headphones. Space stops. Pre-roll starts from the previous bar or counts at the song start.";
    let mut content = body(w)
        .child(heading(range))
        .child(mode)
        .child(roll)
        .child(info(help, w));
    let mut actions = bar(w)
        .child(chip("pass-back", "Back", 76., raised(), main(), |s| {
            state(s).setup = false
        }))
        .child(el().grow(1.));
    match s.capture_limits() {
        Ok(_) => {
            let help = if s.input.fixture.is_some() {
                "Start plays test input. All passes go to one WAV in Imports."
            } else {
                "Start opens audio input without monitoring. All passes, including lead-in, go to one WAV in Imports."
            };
            content = content.child(info(help, w));
            actions = actions.child(
                titled(
                    "start-punch",
                    "Start recording",
                    &DOT,
                    154.,
                    ink(),
                    Studio::start_punch,
                )
                .fill(red()),
            );
        }
        Err(err) => content = content.child(info(err.to_string(), w)),
    }
    content.child(actions)
}

fn recording(s: &Studio, e: &Editor, t: &crate::capture::Take, w: f32) -> El {
    let seconds = t.levels.map_or(0., |l| l.seconds);
    let progress = e.progress(seconds);
    let title = match t.phase {
        Phase::Opening => "Opening input…".into(),
        Phase::Recording if e.count_left() > 0 => format!("Count in   ·   {}", e.count_left()),
        Phase::Recording if progress.is_none_or(|v| v < 0.) => "Pre-roll".into(),
        Phase::Recording if e.cycle => {
            format!("Pass {:02}", progress.unwrap().floor() as usize + 1)
        }
        Phase::Recording => "Punching in".into(),
        _ => "Closing input…".into(),
    };
    let progress = progress.map_or(0., |v| {
        if e.cycle {
            v.max(0.).fract()
        } else {
            v.clamp(0., 1.)
        }
    });
    let mut content = body(w)
        .child(
            bar(w)
                .child(glyph(&DOT, 14., red()))
                .child(txt(title, 18., 640., main()))
                .child(el().grow(1.))
                .child(heading(e.doc.stamp(s.status.beat)))
                .child(heading(format!(" ·  {seconds:.1} s"))),
        )
        .child(
            panel(w, 7., base())
                .radius(4.)
                .child(panel(w * progress as f32, 7., red()).radius(4.)),
        )
        .child(input::levels(w, t.levels.map_or([0.; 2], |l| l.peak)))
        .child(heading("Saving WAV in Imports · No monitoring"));
    if matches!(t.phase, Phase::Opening | Phase::Recording) {
        content = content.child(
            bar(w)
                .child(chip(
                    "pass-aside",
                    "Set aside",
                    96.,
                    raised(),
                    main(),
                    Studio::discard_capture,
                ))
                .child(el().grow(1.))
                .child(
                    titled(
                        "pass-stop",
                        "Stop · Space",
                        &STOP,
                        144.,
                        ink(),
                        Studio::stop_capture,
                    )
                    .fill(red()),
                ),
        );
    }
    content
}
