use super::*;

pub(super) fn view(s: &Studio, j: &Jam, w: f32, h: f32) -> El {
    let beat = s.status.beat;
    let p = s.session.project();
    let m = p.measure(beat);
    let bar = col()
        .size(w, h)
        .fill(surface())
        .radius(8.)
        .clip_rounded(8.)
        .px(12.)
        .center_y();
    let mut queue = 0;
    let mut at = f64::INFINITY;
    for &i in &j.board.rows {
        if let (_, Some(step)) = j.state(p, p.tracks[i].id, beat) {
            queue += 1;
            at = at.min(step.beat);
        }
    }
    let title = if !j.started {
        "Timeline paused"
    } else if j.stopped {
        "Captured"
    } else {
        "Capture"
    };
    let status = if !j.started {
        p.stamp(j.back)
    } else if let Some(end) = j.end.filter(|_| !j.stopped) {
        format!("Finish at {}", p.stamp(end))
    } else if j.stopped {
        format!("{:.2} s", p.seconds_at(beat))
    } else if queue > 0 {
        format!("{queue} queued · {}", p.stamp(at))
    } else {
        format!("Next bar · {}", p.stamp(m.end))
    };
    let active = if queue > 0 || j.finishing && !j.stopped {
        accent()
    } else {
        mint()
    };
    let mut top = row()
        .size(w - 24., 24.)
        .center_y()
        .gap(8.)
        .child(glyph(
            if !j.started {
                &PAUSE
            } else if j.stopped {
                &CHECK
            } else {
                &DOT
            },
            10.,
            if j.started { mint() } else { dim() },
        ))
        .child(txt(title, 12., 660., main()));
    let message = if !j.started && w > 780. {
        "Play one pad or launch a whole column. Empty slots stop their track. Pin mix saves a combination for this jam."
    } else if !j.started {
        "Play a pad or a scene to begin."
    } else if j.stopped {
        "Make take B to compare, keep or discard."
    } else if w > 620. {
        "Saving cues for this jam · No audio input"
    } else {
        "Moves only"
    };
    top = top.child(txt(message, 11.5, 520., sub()).shrink());
    top = top
        .child(el().grow(1.))
        .child(txt(status, 12., 640., active));
    let width = w - 24.;
    let height = h - 34.;
    let mut shape = Shape::new().rounded_rect([0., 0., width, height], 4., base());
    let span = if !j.started {
        p.length
    } else if j.stopped {
        beat.max(0.25)
    } else {
        p.bar_start(m.index + 2).max(0.25)
    };
    let sx = |b: f64| ((b / span).clamp(0., 1.) as f32 * width).round();
    let rows = j.board.rows.len();
    let visible = rows.min((height / 3.).max(1.) as usize);
    let first = s.ui.launch.top.get().min(rows - visible);
    let stride = height / visible as f32;
    let bars = p.bars_until(span);
    let bar_stride = bars.div_ceil(128).max(1);
    for n in (1..bars).step_by(bar_stride) {
        let x = sx(p.bar_start(n));
        shape = shape.rect([x, 0., 1., height], line());
    }
    for (i, &t) in j.board.rows.iter().skip(first).take(visible).enumerate() {
        let track = &p.tracks[t];
        let events = j.events(track.id);
        let y = i as f32 * stride;
        let color = lane(track.color);
        if !j.started {
            for c in &track.clips {
                let x = sx(c.start);
                let w = (sx(c.start + c.length) - x - 2.).max(1.);
                let tint = if j.board.playable(track, c) {
                    0.72
                } else {
                    0.17
                };
                shape = shape.rounded_rect([x, y + 0.75, w, stride - 1.5], 1., color.alpha(tint));
            }
            continue;
        }
        let mut last = -1.;
        for (k, step) in events.iter().enumerate() {
            let Some((_, clip)) = step.clip.and_then(|id| j.board.clip(p, id)) else {
                continue;
            };
            let x = sx(step.beat);
            if x == last {
                continue;
            }
            last = x;
            let mut end = events.get(k + 1).map_or(span, |next| next.beat);
            if step.once {
                end = end.min(clip.cycle_at(p, step.beat, 1));
            }
            if step.beat < beat {
                let w = (sx(end.min(beat)) - x - 1.).max(1.);
                shape = shape.rounded_rect([x, y + 0.75, w, stride - 1.5], 1., color.alpha(0.84));
            } else if !j.stopped {
                shape = shape.rect([x, y + 0.75, 3., stride - 1.5], accent());
            }
        }
    }
    let x = sx(if j.started {
        s.ui.launch.end.unwrap_or(beat)
    } else {
        j.back
    });
    if j.stopped && x < width {
        shape = shape.rect([x, 0., width - x, height], base().alpha(0.78));
    }
    shape = shape.rect([x.min(width - 2.), 0., 2., height], main());
    bar.child(top).child(canvas(shape).size(width, height))
}
