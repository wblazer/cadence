use super::*;

fn miniature(p: &Project, c: &Clip, w: f32, h: f32, color: Color) -> El {
    let mut marks = Shape::new();
    if let Some(a) = c.audio {
        if let Some(sample) = p.sample(a.source) {
            let duration = p.duration(c.start, c.length);
            let bins = (w / 3.).ceil() as usize;
            for i in 0..bins {
                let time = i as f64 / bins as f64 * duration;
                let source = a.offset + if a.reverse { duration - time } else { time } * a.speed;
                let frame = (source * sample.sample_rate as f64) as usize;
                let peak = sample.peaks(frame..frame + 24).height();
                let size = (h * peak.sqrt()).clamp(1.5, h);
                marks =
                    marks.rounded_rect([i as f32 * 3., (h - size) * 0.5, 1.9, size], 0.8, color);
            }
        }
    } else {
        let (mut lo, mut hi) = (127, 0);
        for n in c.notes.iter().take(256) {
            lo = lo.min(n.pitch);
            hi = hi.max(n.pitch);
        }
        for n in c.notes.iter().take(256) {
            let x = (n.start / c.length) as f32 * w;
            let y = (h - 2.5) * (0.5 + f32::from(hi - n.pitch)) / (1. + f32::from(hi - lo));
            let width = ((n.length / c.length) as f32 * w - 0.8).max(1.8).min(w - x);
            marks = marks.rounded_rect(
                [x, y, width, 2.5],
                1.,
                color.alpha(0.38 + 0.62 * n.velocity),
            );
        }
    }
    canvas(marks).size(w, h).inert()
}

struct Cells<'a> {
    s: &'a Studio,
    j: &'a Jam,
    row: usize,
    track: &'a Track,
    live: Option<Step>,
    queued: Option<Step>,
    w: f32,
    h: f32,
}

impl Cells<'_> {
    fn label(&self, w: f32) -> El {
        let Self {
            s,
            j,
            track: t,
            live,
            queued,
            h,
            ..
        } = *self;
        let p = s.session.project();
        let id = t.id;
        let muted = j.board.muted(t);
        let fg = if muted { dim() } else { lane(t.color) };
        let subtitle = if muted {
            "Muted".into()
        } else if let Some(q) = queued {
            format!(
                "{} {}",
                if q.clip.is_some() { "Next" } else { "Stop" },
                p.stamp(q.beat)
            )
        } else if let Some((_, c)) = live.and_then(|step| j.board.clip(p, step.clip?)) {
            c.name.clone()
        } else if j.stopped {
            format!("{} cues", j.events(id).len())
        } else {
            "Stopped".into()
        };
        let color = if queued.is_some() {
            accent()
        } else if live.is_some() {
            mint()
        } else {
            dim()
        };
        let pending = queued.is_some_and(|q| q.clip.is_none());
        let mut left = row()
            .size(w - 5., h)
            .gap(6.)
            .center_y()
            .child(panel(3., h - 8., fg).radius(1.5));
        if w > 166. {
            left = left.child(glyph(
                if muted {
                    &MUTE
                } else {
                    instrument(t.patch.instrument)
                },
                16.,
                fg,
            ));
        }
        left.child(
            col()
                .gap(3.)
                .grow(1.)
                .shrink()
                .child(txt(&t.name, 12.5, 650., if muted { sub() } else { main() }))
                .child(txt(subtitle, 10.5, 540., color)),
        )
        .child(
            tool(
                format!("launch-mute-{id}"),
                if pending {
                    "Cancel stop"
                } else {
                    "Stop on the grid"
                },
                if pending { &UNDO } else { &STOP },
                if live.is_some() || pending {
                    color
                } else {
                    dim()
                },
                move |s| {
                    if pending {
                        s.perform(Act::Cancel { track: Some(id) });
                    } else {
                        s.perform(Act::Stop {
                            track: Some(id),
                            grid: None,
                        });
                    }
                },
            )
            .fill(if pending {
                accent().alpha(0.13)
            } else {
                surface()
            }),
        )
    }

    fn cell(&self, index: usize) -> El {
        let Self {
            s,
            j,
            row: r,
            track: t,
            live,
            queued,
            w,
            h,
        } = *self;
        let p = s.session.project();
        let pad_id = j.board.scenes[index].pad(j.board.rows[r]);
        let focused = r == s.ui.launch.row && index == s.ui.launch.scene;
        let focus = if focused { lilac() } else { clear() };
        let key = format!("pad-{}-{index}", t.id);
        let Some((_, c)) = pad_id.and_then(|id| j.board.clip(p, id)) else {
            return action(key, "Empty · Stop this track", w, h)
                .fill(surface().alpha(0.62))
                .border(1.5, focus)
                .child(glyph(&STOP, 10., dim().alpha(0.38)))
                .on_press(move |s: &mut Studio| pad(s, r, index, false));
        };
        let playing = live.filter(|step| step.clip == pad_id);
        let next = queued.is_some_and(|q| q.clip == pad_id);
        let muted = !j.board.playable(t, c);
        let fg = lane(t.color);
        let color = if muted {
            dim()
        } else if next {
            accent()
        } else if playing.is_some() {
            mint()
        } else {
            fg
        };
        let bg = if muted {
            raised().alpha(0.66)
        } else if next {
            Color::srgb(0x583927)
        } else if playing.is_some() {
            Color::srgb(0x21493f)
        } else {
            fg.alpha(0.13)
        };
        let border = if focused {
            lilac()
        } else if playing.is_some() || next {
            color
        } else {
            clear()
        };
        let symbol = if muted {
            &MUTE
        } else if next {
            &CLOCK
        } else if playing.is_some() {
            &REPEAT
        } else {
            &PLAY
        };
        let tiny = h < 50.;
        let title = if muted { dim() } else { main() };
        let detail = if muted {
            if c.muted || j.board.muted(t) {
                "Muted".into()
            } else if c.audio.is_some() {
                "Unavailable".into()
            } else {
                "Empty".into()
            }
        } else if next {
            format!("Next {}", p.stamp(queued.unwrap().beat))
        } else if let Some(step) = playing {
            if step.once {
                "Once".into()
            } else {
                "Playing".into()
            }
        } else if c.audio.is_some() {
            format!("{:.2} s", p.duration(c.start, c.length))
        } else {
            let len = format!("{:.2}", c.length);
            format!("{} bt", len.trim_end_matches('0').trim_end_matches('.'))
        };
        let mut body = col().size(w - 16., h - 8.).center_y().gap(4.).child(
            row()
                .w(w - 16.)
                .center_y()
                .gap(6.)
                .child(glyph(symbol, 12., color))
                .child(txt(&c.name, if w > 145. { 13. } else { 12. }, 650., title).shrink()),
        );
        if !tiny || next || muted || playing.is_some() {
            let mut line = row().w(w - 16.).gap(6.).center_y();
            if w >= 125. || (!next && !muted) {
                let shape_width = (w - 16. - if next || muted { 89. } else { 53. }).max(12.);
                line = line.child(miniature(
                    p,
                    c,
                    shape_width,
                    (h - 37.).clamp(7., 31.),
                    color,
                ));
            }
            body = body.child(line.child(txt(&detail, 10.5, 600., color).shrink()));
        }
        let mut tile = action(key, &format!("{} · {} · {}", t.name, c.name, detail), w, h)
            .fill(bg)
            .border(1.6, border)
            .clip_rounded(6.)
            .child(body)
            .on_press(move |s: &mut Studio| pad(s, r, index, false));
        if let Some(step) = playing {
            let x = step.phase(p, c, s.status.beat);
            tile = tile.child(panel(w * x, 3., mint()).absolute(0., h - 3.).inert());
        }
        tile
    }
}

fn reveal(anchor: &Cell<usize>, focus: usize, visible: usize, total: usize) -> usize {
    let index = anchor
        .get()
        .min(focus)
        .max((focus + 1).saturating_sub(visible))
        .min(total.saturating_sub(visible));
    anchor.set(index);
    index
}

fn page(key: &str, icon: &'static Icon, title: &str, dx: isize, dy: isize) -> El {
    tool(format!("launch-{key}"), title, icon, main(), move |s| {
        select(s, dx, dy)
    })
    .fill(raised())
    .size(24., 27.)
}

pub(super) fn grid(s: &Studio, j: &Jam, w: f32, h: f32) -> El {
    let p = s.session.project();
    let rail = (w * 0.19).clamp(125., 208.);
    let head = if h < 260. { 39. } else { 51. };
    let n = j.board.rows.len();
    let cols = j.board.scenes.len();
    let visible = ((h - head) / if h < 250. { 46. } else { 60. })
        .floor()
        .max(1.) as usize;
    let count = ((w - rail) / if w < 640. { 103. } else { 136. })
        .floor()
        .max(1.) as usize;
    let (visible, count) = (visible.min(n), count.min(cols));
    let row_h = ((h - head) / visible as f32).min(96.).floor();
    let col_w = ((w - rail) / count as f32).floor();
    let v = &s.ui.launch;
    let top = reveal(&v.top, v.row, visible, n);
    let left = reveal(&v.left, v.scene, count, cols);
    let mut header = row().size(w, head).center_y();
    let mut nav = row().size(rail, head).gap(4.).center_y();
    let pages = cols > count;
    let scroll = n > visible;
    if pages {
        nav = nav
            .child(page("left", &BACK, "Previous scenes", -(count as isize), 0))
            .child(page("right", &NEXT, "Next scenes", count as isize, 0));
    }
    if scroll {
        nav = nav
            .child(page("up", &UP, "Previous tracks", 0, -(visible as isize)))
            .child(page("down", &CHEVRON, "Next tracks", 0, visible as isize));
    }
    if rail > 173. || !scroll || !pages {
        nav = nav.child(
            txt(
                if pages || scroll {
                    format!("{}/{}", v.scene + 1, cols)
                } else {
                    "SCENES".into()
                },
                11.,
                660.,
                sub(),
            )
            .shrink(),
        );
    }
    header = header.child(nav);
    for i in left..left + count {
        let scene_data = &j.board.scenes[i];
        let name = if let Some(start) = scene_data.start {
            let m = p.measure(start);
            if start == m.start {
                format!("Bar {}", m.index + 1)
            } else {
                p.stamp(start)
            }
        } else {
            format!("Mix {}", i + 1 - j.board.columns)
        };
        let highlight = scene_data.start.is_none();
        let color = if highlight { lilac() } else { sub() };
        header = header.child(
            el().w(col_w).child(
                action(
                    format!("launch-scene-{i}"),
                    &format!("Launch scene {} · Empty tracks stop", i + 1),
                    col_w - 5.,
                    head - 10.,
                )
                .fill(if highlight {
                    lilac().alpha(0.16)
                } else {
                    raised()
                })
                .gap(7.)
                .child(glyph(&PLAY, 12., color))
                .child(txt(format!("{:02}", i + 1), 12.5, 680., main()))
                .child(txt(name, 11., 540., color).max_w(col_w - 61.))
                .on_press(move |s: &mut Studio| scene(s, i, false)),
            ),
        );
    }
    let mut body = col().size(w, h).child(header).clip_rounded(0.);
    for r in top..top + visible {
        let t = &p.tracks[j.board.rows[r]];
        let (live, queued) = j.state(p, t.id, s.status.beat);
        let cells = Cells {
            s,
            j,
            row: r,
            track: t,
            live,
            queued,
            w: col_w - 5.,
            h: row_h - 5.,
        };
        let mut line = row().size(w, row_h).gap(5.).child(cells.label(rail));
        for i in left..left + count {
            line = line.child(cells.cell(i));
        }
        body = body.child(line);
    }
    body.on_wheel(move |s: &mut Studio, e, tx| {
        tx.instant();
        let horizontal = e.mods.shift || e.dx.abs() > e.dy.abs() || !scroll;
        let delta = if e.dx.abs() > e.dy.abs() { e.dx } else { e.dy };
        let amount = s.ui.launch.wheel - e.ticks.unwrap_or(delta / 42.);
        s.ui.launch.wheel = amount.fract();
        let step = amount.trunc() as isize;
        if horizontal {
            select(s, step, 0);
        } else {
            select(s, 0, step);
        }
        true
    })
}
