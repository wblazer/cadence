use super::*;

pub(super) fn draw(s: &Studio, spec: &Roll, clip: &Clip, mut grid: Shape) -> (El, Shape) {
    let width = spec.width();
    let h = spec.ruler;
    let r = spec.clone();
    let mut ticks = panel(width, h, c(0x202026))
        .key("note-ruler")
        .clip_rounded(0.)
        .role("slider")
        .label("Song bars and beats · Click to cue here")
        .help("Click to cue · Ctrl bypasses snap · Ctrl V pastes here")
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Up || s.hand_editing() || s.recording.is_some() {
                return;
            }
            if let Some(c) = s.clip().filter(|c| c.id == r.clip) {
                let time = r.time(d.x);
                let free = d.press_mods.ctrl || d.press_mods.cmd;
                let local = if free {
                    time
                } else {
                    (time / r.grid).round() * r.grid
                };
                s.act(Command::Seek {
                    beat: c.start + local.clamp(0., c.length),
                });
            }
        });

    let height = spec.height();
    let pixels = width as f64 / spec.span;
    let mut step = spec.grid;
    while step * pixels < 7. {
        step *= 2.;
    }
    let from = (spec.start / step).ceil() as usize;
    let to = ((spec.start + spec.span) / step).floor() as usize;
    for i in from..=to {
        let x = spec.x(i as f64 * step).round();
        grid = grid.rect([x, 0., 1., height], c(0x303038));
    }
    let p = s.timeline();
    let left = clip.start + spec.start;
    let right = left + spec.span;
    let first_bar = p.measure(left);
    let first = first_bar.index;
    let last = p.measure(right).index;
    let stride = (((last - first + 1) as f32 * 12. / width).ceil() as usize).next_power_of_two();
    let mut label_end = -1.;
    let mut lines = Shape::new();
    let mut label_tick = |x: f32, number: String, strong: bool| {
        let label_w = number.len() as f32 * 7. + 10.;
        if x >= 0. && x >= label_end && x + label_w < width {
            label_end = x + label_w;
            Some(
                txt(
                    number,
                    11.,
                    if strong { 670. } else { 480. },
                    if strong { main() } else { dim() },
                )
                .absolute(x + 4., (h - 14.) * 0.5)
                .inert(),
            )
        } else {
            None
        }
    };
    if (first_bar.click_at_or_after(left) - left) * pixels > 75.
        && let Some(label) = label_tick(0., p.stamp(left), false)
    {
        ticks = ticks.child(label);
    }
    let mut meter = None;
    for index in (first..=last).step_by(stride) {
        let bar = p.measure(p.bar_start(index));
        let pulse = bar.pulse();
        let px = pulse * pixels;
        let pulses = if px < 8. { 1 } else { bar.numerator as usize };
        for i in 0..pulses {
            let beat = bar.start + i as f64 * pulse;
            if beat >= bar.end || beat > right {
                break;
            }
            if beat < left {
                continue;
            }
            let x = spec.x(beat - clip.start).round();
            let strong = i == 0;
            let tint = if strong { c(0x5c5b63) } else { c(0x414149) };
            grid = grid.rect([x, 0., 1., height], tint);
            lines = lines.rect(
                [
                    x,
                    if strong { 3. } else { h - 7. },
                    1.,
                    if strong { h - 3. } else { 7. },
                ],
                tint,
            );
            if strong || (px >= 54. && pixels * (bar.end - beat) >= 54.) {
                let signature = (bar.numerator, bar.denominator);
                let number = if strong
                    && meter != Some(signature)
                    && (signature != (4, 4) || meter.is_some())
                    && px * bar.numerator as f64 >= 120.
                {
                    format!("{}   {}/{}", bar.index + 1, bar.numerator, bar.denominator)
                } else if strong {
                    format!("{}", bar.index + 1)
                } else {
                    format!("{}.{}", bar.index + 1, i + 1)
                };
                if let Some(label) = label_tick(x, number, strong) {
                    if strong {
                        meter = Some(signature);
                    }
                    ticks = ticks.child(label);
                }
            }
        }
    }
    if spec.span < spec.length {
        let w = (width * (spec.span / spec.length) as f32).max(4.);
        let x = (width * (spec.start / spec.length) as f32).min(width - w);
        lines = lines
            .rect([0., 0., width, 2.], line())
            .rect([x, 0., w, 2.], accent_for(s));
    }
    ticks = ticks.child(canvas(lines).size(width, h).absolute(0., 0.).inert());
    if let Some(view) = spec.curve(s) {
        ticks = view.readout_bar(s, ticks);
    }
    if let Some(text) =
        s.ui.value_tip
            .as_ref()
            .filter(|_| s.ui.piano_drag.is_some())
    {
        let tw = (text.chars().count() as f32 * 6.6 + 18.).min(width);
        ticks = ticks.child(
            panel(tw, h, base())
                .center()
                .child(txt(text, 11.5, 620., accent()).max_w(tw - 10.))
                .absolute(width - tw, 0.)
                .inert(),
        );
    }
    (ticks, grid)
}
