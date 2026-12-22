use super::*;
use cadence_audio::PrintSpan;

impl Studio {
    pub(crate) fn open_print(&mut self) {
        self.open(Modal::Print);
    }
}

fn pair(s: &Studio) -> Option<(&Track, &Track)> {
    let t = s.track()?;
    let p = s.project();
    if t.muted {
        let mut copies = p
            .tracks
            .iter()
            .filter(|u| u.print_source == Some(t.id) && !u.muted);
        let print = copies.next()?;
        return copies.next().is_none().then_some((print, t));
    }
    let source = p.track(t.print_source?)?;
    source.muted.then_some((t, source))
}

pub(super) fn title(s: &Studio) -> &'static str {
    if pair(s).is_some() {
        "Return to source"
    } else {
        "Print track to audio"
    }
}

fn strip(t: &Track, state: &str, color: Color, w: f32) -> El {
    row()
        .size(w, 40.)
        .center_y()
        .gap(10.)
        .px(11.)
        .radius(7.)
        .fill(base())
        .child(panel(4., 20., lane(t.color)).radius(2.))
        .child(txt(&t.name, 14., 630., main()).max_w(w - 165.))
        .child(el().grow(1.))
        .child(txt(state, 12., 600., color))
}

fn restore(s: &Studio, print: &Track, original: &Track, w: f32) -> El {
    let (track, source) = (print.id, original.id);
    let mut view = body(w)
        .child(strip(print, "Mute print", sub(), w))
        .child(strip(original, "Use source", mint(), w))
        .child(info("Both tracks keep their own edits. Solo and any sidechain keys follow the source. The audio won’t update when you edit.", w));
    let check = s
        .project()
        .print_source(track)
        .and_then(|_| s.project().print_source(source))
        .and_then(|t| cadence_clap::check(&t.plugins));
    if let Err(e) = check {
        view = view.child(txt(format!("{e:#}"), 13., 550., red()).w(w).wrap_anywhere());
    } else {
        view = view.child(primary("print-return", "Return to source", w, move |s| {
            s.act(Command::ReturnToSource { track, source });
        }));
    }
    view
}

pub(super) fn view(s: &Studio, w: f32) -> El {
    if let Some((job, pct, author)) = s.printing.progress() {
        return body(w)
            .child(heading(if s.printing.returning() {
                "Checking source audio and plug-ins…".to_owned()
            } else {
                format!("Rendering stereo audio  ·  {pct}%")
            }))
            .child(
                panel(w, 6., base())
                    .radius(3.)
                    .child(panel(w * pct as f32 / 100., 6., mint()).radius(3.)),
            )
            .child(info(
                if author == Author::You {
                    "Keep this window open. Closing it cancels the operation."
                } else {
                    "An agent started this print. Opening this dialog interrupts it."
                },
                w,
            ))
            .child(primary("print-cancel", "Cancel", w, move |s| {
                s.act(Command::CancelPrint { job });
                s.dismiss();
            }));
    }
    if s.session.variation().is_some() {
        return info("Keep or discard take B first.", w);
    }
    if let Some((print, original)) = pair(s) {
        return restore(s, print, original, w);
    }
    let Some(t) = s.track() else {
        return info("Choose a track first.", w);
    };
    let track = t.id;
    let p = s.project();
    let rate = s.status.sample_rate;
    let mut view = body(w).child(strip(t, "Source", sub(), w));
    let check = p
        .print_source(track)
        .and_then(|t| cadence_clap::check(&t.plugins))
        .and_then(|_| PrintSpan::Track.frames(p, rate));
    let frames = match check {
        Err(e) => return view.child(info(format!("{e:#}"), w)),
        Ok(n) => n,
    };
    if t.muted {
        return view.child(info("Unmute this source to print it. To switch back, select the active print and choose Return to source.", w));
    }
    let seconds = p.seconds_at(p.length);
    let release = frames as f64 / f64::from(rate) - seconds;
    let disk =
        frames > (30 * rate as usize).min(MAX_SAMPLE_FRAMES.saturating_sub(p.sample_frames()));
    let storage = if disk {
        "Share the .media folder too"
    } else {
        "Embedded audio"
    };
    let details = if t.plugins.iter().any(|slot| !slot.bypass) {
        "Records notes, instrument Grid, clips and plug-ins. FX Grid, inserts, mix automation and sends stay live. Plug-in latency stays aligned."
    } else {
        "Records all notes, instrument Grid and audio clips. FX Grid, inserts, mixer automation and sends stay live."
    };
    view = view.child(line_of(w)
        .child(txt(format!("{}  +  {release:.1} s release", clock((seconds * 10.).round() as u64)), 13., 590., main()))
        .child(el().grow(1.))
        .child(label(format!("Stereo  ·  {rate} Hz"), 12., sub())))
        .child(divider(w))
        .child(info(details, w))
        .child(info("The original stays muted. Sidechain keys follow the print. Use Track → Return to source to switch back.", w))
        .child(line_of(w)
            .child(txt(storage, 12., 580., mint()))
            .child(el().grow(1.))
            .child(primary("print-start", "Print audio", 134., move |s| {
                s.act(Command::PrintTrack { track });
            })));
    view
}
