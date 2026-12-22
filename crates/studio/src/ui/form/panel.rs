use super::*;
use cadence_core::Track;
use rune::{Color, Icon, Shape, canvas, el};

fn button(key: &str, label: &str, icon: &'static Icon, f: impl Fn(&mut Studio) + 'static) -> El {
    action(format!("form-{key}"), label, 28., 28.)
        .fill(raised())
        .child(glyph(icon, 15., sub()))
        .on_press(f)
}

fn stepper(
    key: &str,
    label: &str,
    icon: &'static Icon,
    enabled: bool,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    if enabled {
        button(key, label, icon, f)
    } else {
        el().size(28., 28.)
            .center()
            .key(format!("form-{key}"))
            .label(label)
            .role("button")
            .disabled(true)
            .child(glyph(icon, 15., dim().alpha(0.5)))
    }
}

fn bars(p: &Project, beats: f64) -> String {
    let bar = p.measure(beats);
    if beats == bar.start {
        format!("{}", bar.index)
    } else {
        format!(
            "{:.2}",
            bar.index as f64 + (beats - bar.start) / (bar.end - bar.start)
        )
    }
}

fn range(p: &Project, b: &Block) -> String {
    if p.measure(b.start).start == b.start && p.measure(b.end()).start == b.end() {
        let first = p.measure(b.start).index + 1;
        let last = p.bars_until(b.end());
        if first == last {
            format!("Bar {first}")
        } else {
            format!("Bars {first}–{last}")
        }
    } else {
        format!("Beat {} + {} beats", decimal(b.start), decimal(b.beats))
    }
}

fn decimal(value: f64) -> String {
    format!("{value:.3}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

fn toolbar(p: &Project, clock: &Project, o: &Order, w: f32) -> El {
    let narrow = w < 600.;
    let blocks = o.blocks();
    let chart = &o.chart;
    let mut line = row().size(w, 30.).center_y().gap(4.);
    for (key, title, active, suggest) in [
        ("original", "Original", blocks == chart.original, false),
        ("suggest", chart.shape, blocks == chart.suggested, true),
    ] {
        let fg = if active { lilac() } else { sub() };
        let mut pick = action(
            format!("form-{key}"),
            if suggest {
                "Load an editable new order"
            } else {
                "Restore the original order"
            },
            if suggest { 95. } else { 72. },
            30.,
        )
        .gap(6.)
        .fill(if active {
            lilac().alpha(0.15)
        } else {
            raised()
        });
        if suggest {
            pick = pick.child(glyph(&MAGIC, 15., fg));
        }
        line = line.child(pick.child(txt(title, 12.5, 630., fg)).on_press(
            move |s: &mut Studio| {
                change(s, |o| {
                    o.load(suggest);
                    Ok(())
                });
            },
        ));
    }
    let units = chart.bars;
    let min = p
        .bars_until(p.length)
        .div_ceil(MAX_BLOCKS)
        .min(u16::MAX as usize) as u16;
    let small = (units / 2).max(min);
    let large = units.saturating_mul(2).min(4096_u16.max(min));
    line = line.child(el().w(if narrow { 3. } else { 15. }));
    if !narrow {
        line = line.child(txt("Split by", 12., 530., sub()));
    }
    line = line
        .child(stepper(
            "smaller",
            "Reset to shorter sections",
            &MINUS,
            units > small,
            move |s| layout(s, small),
        ))
        .child(el().size(55., 28.).center().child(txt(
            format!("{units} bar{}", if units == 1 { "" } else { "s" }),
            12.,
            620.,
            main(),
        )))
        .child(stepper(
            "larger",
            "Reset to longer sections",
            &PLUS,
            chart.original.len() > 1 && units < large,
            move |s| layout(s, large),
        ))
        .child(el().grow(1.));
    let length = o.at(o.slots.len());
    let time = clock.seconds_at(length).round() as usize;
    let old = if length == p.length {
        String::new()
    } else {
        format!("{} → ", bars(p, p.length))
    };
    let duration = if narrow {
        String::new()
    } else {
        format!("   ·   {}:{:02}", time / 60, time % 60)
    };
    let unit = if length == clock.bar_start(1) {
        "bar"
    } else {
        "bars"
    };
    line.child(
        txt(
            format!("{old}{} {unit}{duration}", bars(clock, length)),
            13.,
            660.,
            main(),
        )
        .shrink(),
    )
}

struct Grid {
    rail: f32,
    col: f32,
    row: f32,
    head: f32,
    first: usize,
    count: usize,
    top: usize,
    visible: usize,
}

fn overview(s: &Studio, o: &Order, g: &Grid, w: f32) -> El {
    let width = w / o.slots.len() as f32;
    let mut strip = row().size(w, 25.);
    for (i, slot) in o.slots.iter().enumerate() {
        let layers = &o.chart.sections[slot.source].layers;
        let mut mark = Shape::new();
        let step = 17. / o.chart.layers.len() as f32;
        for (j, t) in s.session.project().tracks.iter().enumerate() {
            if layers.contains(&t.id) && !slot.mute.contains(&t.id) {
                mark = mark.rect(
                    [
                        0.,
                        j as f32 * step,
                        (width - 2.).max(1.),
                        (step - 0.7).max(1.),
                    ],
                    lane(t.color),
                );
            }
        }
        let bg = if (g.first..g.first + g.count).contains(&i) {
            line()
        } else {
            base()
        };
        strip = strip.child(
            action(
                format!("form-map-{i}"),
                &format!("Jump to section {} · {}", i + 1, slot.name),
                width,
                25.,
            )
            .fill(bg)
            .radius(2.)
            .border(1., if i == o.selected { lilac() } else { base() })
            .child(canvas(mark).size(width - 2., 17.).inert())
            .on_press(move |s: &mut Studio| focus(s, i)),
        );
    }
    if let Some(play) = &s.ui.form.playing {
        play.width.set(w);
        strip = strip.child(crate::ui::live::cursor(25., &play.overview, false));
    }
    strip
}

fn thumb(p: &Project, t: &Track, block: &Block, color: Color, w: f32, h: f32) -> El {
    let mut shape = Shape::new();
    let sx = |at: f64| ((at - block.start) / block.beats).clamp(0., 1.) as f32 * w;
    let mut count = 0;
    for c in &t.clips {
        let end = c.start + c.length;
        if c.muted || c.start >= block.end() || end <= block.start {
            continue;
        }
        if let Some(a) = c.audio
            && let Some(sample) = p.sample(a.source)
        {
            let lo = sx(c.start);
            let hi = sx(end);
            let mut x = lo;
            while x < hi && count < 400 {
                let mut peak = 0_f32;
                for j in 0..12 {
                    let time = block.start + f64::from((x + j as f32 / 6.) / w) * block.beats;
                    if time >= end {
                        break;
                    }
                    let secs = p.seconds_between(c.start, time).max(0.);
                    let left = p.duration(c.start, c.length) - secs;
                    let source = a.offset + if a.reverse { left } else { secs } * a.speed;
                    if let Some([l, r]) = sample
                        .frames
                        .get((source * f64::from(sample.sample_rate)) as usize)
                    {
                        peak = peak.max(l.abs().max(r.abs()) * a.gain_at(secs, left));
                    }
                }
                let height = (h * peak.sqrt()).clamp(1., h);
                shape = shape.rect([x, (h - height) * 0.5, (hi - x).min(1.25), height], color);
                x += 2.;
                count += 1;
            }
        }
        let mut lo = 127;
        let mut hi = 0;
        for n in &c.notes {
            lo = lo.min(n.pitch);
            hi = hi.max(n.pitch);
        }
        for n in &c.notes {
            if count >= 400 {
                break;
            }
            let a = sx(c.start + n.start);
            let b = sx(c.start + n.start + n.length);
            if b > a && n.velocity > 0. {
                let thickness = (h * 0.14).clamp(1.5, 3.);
                let y =
                    (h - thickness) * (0.5 + f32::from(hi - n.pitch)) / (1. + f32::from(hi - lo));
                let length = (b - a - 0.45).max(1.6).min(w - a);
                shape = shape.rounded_rect(
                    [a, y, length, thickness],
                    0.6,
                    color.alpha(0.43 + 0.57 * n.velocity),
                );
                count += 1;
            }
        }
    }
    canvas(shape).size(w, h).inert()
}

fn header(s: &Studio, clock: &Project, o: &Order, g: &Grid, i: usize) -> El {
    let slot = &o.slots[i];
    let selected = i == o.selected;
    let target =
        s.ui.form
            .drag
            .is_some_and(|(from, to)| to == i && from != to);
    let bar = o.at(i);
    let at = if bar == clock.measure(bar).start {
        format!("Bar {}", clock.measure(bar).index + 1)
    } else {
        clock.stamp(bar)
    };
    let name = format!(
        "{} · {} · Drag to move · From {}",
        slot.name,
        at,
        range(s.session.project(), &o.chart.original[slot.source])
    );
    let width = g.col;
    let fg = if target || selected { ink() } else { main() };
    let bg = if target {
        mint()
    } else if selected {
        lilac()
    } else {
        raised()
    };
    action(format!("form-section-{i}"), &name, width - 3., g.head - 3.)
        .fill(bg)
        .child(
            col()
                .w(width - 8.)
                .center()
                .gap(2.)
                .child(
                    txt(&slot.name, if width < 66. { 11. } else { 12.5 }, 660., fg)
                        .max_w(width - 8.),
                )
                .child(
                    txt(
                        at,
                        10.5,
                        540.,
                        if target || selected { ink() } else { sub() },
                    )
                    .max_w(width - 8.),
                ),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            drag(s, i, width, d);
        })
        .on_key(move |s: &mut Studio, k, _| {
            if k.key != Key::Enter {
                return false;
            }
            focus(s, i);
            true
        })
}

fn cell(p: &Project, o: &Order, t: &Track, g: &Grid, i: usize) -> El {
    let slot = &o.slots[i];
    let w = g.col - 3.;
    let h = g.row - 3.;
    if !o.chart.sections[slot.source].layers.contains(&t.id) {
        return panel(w, h, surface()).radius(5.);
    }
    let id = t.id;
    let off = slot.mute.contains(&id);
    let color = lane(t.color);
    let name = format!(
        "{} · Section {} · {}",
        t.name,
        i + 1,
        if off { "Bring in" } else { "Drop out" }
    );
    let mut tile = action(format!("form-cell-{i}-{id}"), &name, w, h).radius(5.);
    if off {
        tile = tile.fill(base()).child(glyph(&MUTE, 14., dim()));
    } else {
        tile = tile
            .fill(base().mix(color, if o.selected == i { 0.29 } else { 0.17 }))
            .child(thumb(
                p,
                t,
                &o.chart.original[slot.source],
                color,
                w - 8.,
                h - 8.,
            ));
    }
    tile.on_press(move |s: &mut Studio| mute(s, i, id))
}

fn matrix(s: &Studio, clock: &Project, d: &Draft, g: &Grid, w: f32) -> El {
    let p = s.session.project();
    let o = &d.order;
    let height = g.head + g.visible as f32 * g.row;
    let mut rail = col().size(g.rail, height);
    let title = if p.tracks.len() > g.visible {
        let step = g.visible;
        let top = g.top;
        let n = p.tracks.len();
        row()
            .size(g.rail - 4., g.head)
            .gap(3.)
            .center_y()
            .child(button("tracks-up", "Previous layers", &UP, move |s| {
                if let Some(d) = &mut s.ui.form.draft {
                    d.row = if top == 0 {
                        (n - 1) / step * step
                    } else {
                        top.saturating_sub(step)
                    };
                }
            }))
            .child(el().grow(1.).center().child(txt(
                format!("{}/{}", top / step + 1, n.div_ceil(step)),
                11.,
                600.,
                sub(),
            )))
            .child(button("tracks-down", "Next layers", &CHEVRON, move |s| {
                if let Some(d) = &mut s.ui.form.draft {
                    d.row = if top + step >= n { 0 } else { top + step };
                }
            }))
    } else {
        row()
            .size(g.rail, g.head)
            .center_y()
            .gap(6.)
            .child(glyph(&MIX, 15., dim()))
            .child(txt("Layers", 12., 580., sub()))
    };
    rail = rail.child(title);
    let solo = p.tracks.iter().any(|t| t.solo);
    for t in p.tracks.iter().skip(g.top).take(g.visible) {
        let off = t.muted || solo && !t.solo;
        let label = t.name.split(" · ").next().unwrap_or(&t.name);
        let icon = if off {
            &MUTE
        } else if t.clips.iter().any(|c| c.audio.is_some()) {
            &SOUND
        } else {
            instrument(t.patch.instrument)
        };
        rail = rail.child(
            row()
                .size(g.rail - 6., g.row)
                .center_y()
                .gap(6.)
                .child(glyph(icon, 15., if off { dim() } else { lane(t.color) }))
                .child(txt(label, 12., 600., if off { dim() } else { main() }).shrink()),
        );
    }
    let mut columns = row().size(w - g.rail, height).clip_rounded(0.);
    for i in g.first..g.first + g.count {
        let mut col = col()
            .size(g.col, height)
            .gap(3.)
            .child(header(s, clock, o, g, i));
        for t in p.tracks.iter().skip(g.top).take(g.visible) {
            col = col.child(cell(p, o, t, g, i));
        }
        if i == o.selected {
            col = col.child(
                panel(g.col - 3., height - 3., clear())
                    .absolute(0., 0.)
                    .border(1.5, lilac())
                    .radius(6.)
                    .inert(),
            );
        }
        columns = columns.child(col);
    }
    if let Some(play) = &s.ui.form.playing {
        play.strip.set((g.first, g.count, g.col));
        columns = columns.child(crate::ui::live::cursor(height, &play.cursor, true));
    }
    row().size(w, height).child(rail).child(columns)
}

fn tools(p: &Project, d: &Draft, w: f32) -> El {
    let o = &d.order;
    let slot = &o.slots[o.selected];
    let narrow = w < 600.;
    let block = &o.chart.original[slot.source];
    let multiple = o.chart.original.len() > 1;
    let source = if p.measure(block.start).start != block.start
        || p.measure(block.end()).start != block.end()
    {
        col()
            .center()
            .child(txt(
                format!("Beat {}", decimal(block.start)),
                11.,
                540.,
                sub(),
            ))
            .child(txt(
                format!("+{} beats", decimal(block.beats)),
                11.,
                640.,
                main(),
            ))
    } else {
        let label = range(p, block);
        txt(
            if !multiple && narrow {
                format!("From {label}")
            } else {
                label
            },
            12.,
            640.,
            main(),
        )
        .shrink()
    };
    let mut line = row().size(w, 30.).center_y().gap(5.);
    if !narrow {
        line = line.child(txt("Source", 12., 560., sub()));
    }
    if multiple {
        line = line
            .child(button(
                "prev-source",
                "Replace with previous source · Up",
                &BACK,
                |s| replace(s, -1),
            ))
            .child(
                el().size(if narrow { 78. } else { 119. }, 28.)
                    .center()
                    .child(source),
            )
            .child(button(
                "next-source",
                "Replace with next source · Down",
                &NEXT,
                |s| replace(s, 1),
            ));
    } else {
        line = line.child(source.max_w(130.));
    }
    line = line.child(el().grow(1.));
    if !narrow {
        line = line.child(txt("Move", 12., 540., sub()));
    }
    line.child(stepper(
        "earlier",
        "Move earlier · Shift Left",
        &BACK,
        o.selected > 0,
        |s| shift(s, -1, true),
    ))
    .child(stepper(
        "later",
        "Move later · Shift Right",
        &NEXT,
        o.selected + 1 < o.slots.len(),
        |s| shift(s, 1, true),
    ))
    .child(
        action("form-repeat", "Repeat this section · Ctrl D", 81., 28.)
            .fill(raised())
            .gap(5.)
            .child(glyph(&DUP, 14., sub()))
            .child(txt("Repeat", 12., 600., main()))
            .on_press(repeat),
    )
    .child(
        action("form-remove", "Remove this section · Delete", 80., 28.)
            .fill(raised())
            .gap(5.)
            .child(glyph(&TRASH, 14., sub()))
            .child(txt("Remove", 12., 600., main()))
            .on_press(remove),
    )
    .child(
        action("form-undo", "Undo a Form change · Ctrl Z", 69., 28.)
            .fill(raised())
            .gap(5.)
            .child(glyph(&UNDO, 14., sub()))
            .child(txt(
                "Undo",
                12.,
                600.,
                if d.undo.is_empty() { dim() } else { main() },
            ))
            .on_press(undo),
    )
}

fn footer(s: &Studio, d: &Draft, w: f32) -> El {
    let o = &d.order;
    let unchanged = o.blocks() == o.chart.original;
    let running = s.ui.form.playing.is_some();
    let missing = o
        .chart
        .original
        .iter()
        .enumerate()
        .filter(|(i, _)| !o.slots.iter().any(|slot| slot.source == *i))
        .count();
    let note = if missing > 0 {
        format!(
            "Omits {missing} section{}",
            if missing == 1 { "" } else { "s" }
        )
    } else if o.chart.looping {
        "Loop whole song".into()
    } else {
        "Loop stays off".into()
    };
    let mut play = action("form-play", "Listen from this section · Space", 147., 34.)
        .fill(if running { mint().alpha(0.14) } else { base() })
        .gap(6.)
        .child(glyph(if running { &STOP } else { &PLAY }, 15., mint()))
        .child(txt(
            if running { "Stop" } else { "Hear from here" },
            12.5,
            620.,
            main(),
        ));
    if running {
        play = play.child(txt("Space", 11., 550., sub()));
    }
    let mut line = row().size(w, 34.).center_y().gap(8.).child(play);
    if w >= 600. {
        line = line.child(txt(
            if running { "Draft only" } else { "Space" },
            12.,
            530.,
            dim(),
        ));
    }
    line.child(el().grow(1.))
        .child(txt(note, 12., 560., if missing > 0 { accent() } else { sub() }).shrink())
        .child(el().grow(1.))
        .child(
            action(
                "form-propose",
                "Compare with the original · Ctrl Enter",
                145.,
                34.,
            )
            .fill(if unchanged { raised() } else { lilac() })
            .gap(8.)
            .hover_brightness(1.1)
            .child(txt(
                "Try as take B",
                13.,
                670.,
                if unchanged { dim() } else { ink() },
            ))
            .child(glyph(&ARROW, 16., if unchanged { dim() } else { ink() }))
            .on_press(propose),
        )
}

pub(super) fn editor(s: &Studio, d: &Draft, w: f32) -> El {
    let p = s.session.project();
    let o = &d.order;
    let h = s.ui.live.layout.get().h;
    let compact = h < 550.;
    let gap = if compact { 6. } else { 12. };
    let rail = if w < 600. { 94. } else { 134. };
    let head = if compact { 43. } else { 49. };
    let count = o.slots.len().min(if w < 600. { 8 } else { 9 });
    let paged = o.slots.len() > count;
    let extra = if paged { 25. + gap } else { 0. };
    let budget = h - 112. - (30. + 18. + head + 30. + 34. + gap * 4. + extra);
    let visible = p.tracks.len().min((budget / 25.).floor().max(1.) as usize);
    let first = d.left.get().clamp(
        (o.selected + 1).saturating_sub(count),
        o.selected.min(o.slots.len() - count),
    );
    d.left.set(first);
    let g = Grid {
        rail,
        col: (w - rail) / count as f32,
        row: (budget / visible as f32).clamp(24., 49.),
        head,
        first,
        count,
        top: d.row.min(p.tracks.len() - 1) / visible * visible,
        visible,
    };
    let (hint, color) = if let Some((reason, _, true)) = &s.notice {
        (reason.as_str(), red())
    } else if w < 600. {
        ("Tap a part to mute · Drag a title to move", sub())
    } else {
        (
            "Click a part to mute it here. Drag a section title to move it.",
            sub(),
        )
    };
    let mut intro = row()
        .size(w, 18.)
        .center_y()
        .gap(8.)
        .child(txt(hint, 12., 520., color).max_w(w - 125.))
        .child(el().grow(1.));
    intro = intro.child(txt(
        format!("Section {} of {}", o.selected + 1, o.slots.len()),
        12.,
        610.,
        main(),
    ));
    let (bpm, conductor) =
        score::timing(p, &o.blocks()).unwrap_or_else(|_| (p.bpm, p.conductor.clone()));
    let clock = Project {
        bpm,
        conductor,
        ..Default::default()
    };
    let mut content = col()
        .w(w)
        .gap(gap)
        .child(toolbar(p, &clock, o, w))
        .child(intro);
    if paged {
        content = content.child(overview(s, o, &g, w));
    }
    content
        .child(matrix(s, &clock, d, &g, w))
        .child(tools(p, d, w))
        .child(footer(s, d, w))
}
