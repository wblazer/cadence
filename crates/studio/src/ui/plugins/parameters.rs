use super::*;

const PAGE: usize = 64;

fn change(slot: &mut Plugin, p: &Parameter) -> usize {
    if let Some(i) = slot.params.iter().position(|v| v.id == p.id) {
        return i;
    }
    slot.params.push(PluginParam {
        id: p.id,
        value: p.default,
        motion: None,
    });
    slot.params.len() - 1
}

fn mapping(s: &mut Studio, i: usize, p: &Parameter) {
    s.rack_edit("Map plug-in to Motion", |rack| {
        if let Some(slot) = rack.get_mut(i) {
            let j = change(slot, p);
            let v = &mut slot.params[j];
            v.motion = match v.motion {
                Some(_) => None,
                None => Some(if v.value == p.max { p.min } else { p.max }),
            };
        }
    })
}

fn number(n: f64) -> String {
    if n.fract() == 0. {
        format!("{n:.0}")
    } else if n.abs() < 0.001 {
        format!("{n:.2e}")
    } else {
        format!("{n:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

fn bar(slot: usize, p: &Parameter, val: f64, end: bool, fg: Color, w: f32) -> El {
    let p = p.clone();
    let caption = if p.id == u32::MAX {
        format!("{}%", (val * 100.).round())
    } else {
        number(val)
    };
    let ratio = ((val - p.min) / (p.max - p.min)).clamp(0., 1.);
    let help = format!(
        "{} · {} to {} · Shift for fine control · double-click to reset",
        p.name,
        number(p.min),
        number(p.max)
    );
    panel(w, 24., base())
        .key(format!("plug-slider-{slot}-{}-{end}", p.id))
        .radius(4.)
        .clip_rounded(4.)
        .cursor(Cursor::Pointer)
        .label(&help)
        .help(&help)
        .child(panel(w * ratio as f32, 24., fg.alpha(0.21)).absolute(0., 0.))
        .child(panel(2., 20., fg).absolute((w - 2.) * ratio as f32, 2.))
        .child(
            txt(caption, 11.5, 640., main())
                .max_w(w - 10.)
                .absolute(6., 5.),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Up {
                s.end_trial("Adjust plug-in", d);
                return;
            }
            if d.phase == Phase::Down {
                d.data = ratio as f32;
            }
            let Some(t) = s.track() else { return };
            let track = t.id;
            let mut plugins = t.plugins.clone();
            let Some(device) = plugins.get_mut(slot) else {
                return;
            };
            let mut value = if d.clicks >= 2 {
                p.default
            } else {
                let pos = if d.press_mods.shift {
                    d.data + (d.dx - d.dy) / (d.w.max(1.) * 8.)
                } else {
                    d.x / d.w.max(1.)
                };
                let ratio = f64::from(pos.clamp(0., 1.));
                (p.min + ratio * (p.max - p.min)).clamp(p.min, p.max)
            };
            if p.stepped {
                value = value.round();
            }
            if p.id == u32::MAX {
                device.wet = value as f32;
            } else {
                let j = change(device, &p);
                if end {
                    device.params[j].motion = Some(value);
                } else {
                    device.params[j].value = value;
                }
            }
            s.ui.value_tip = Some(format!("{} · {}", p.name, number(value)));
            s.trial(&[Edit::PluginRack { track, plugins }]);
        })
}

fn control(i: usize, device: &Plugin, p: &Parameter, w: f32) -> El {
    let current = device.params.iter().find(|v| v.id == p.id);
    let start = current.map_or(p.default, |v| v.value);
    let goal = current.and_then(|v| v.motion);
    let c = color(device);
    let mut top = row()
        .size(w - 16., 18.)
        .center_y()
        .child(txt(&p.name, 12., 610., main()).max_w(w - 22.));
    if !p.module.is_empty() && w >= 330. {
        top = top
            .child(el().grow(1.))
            .child(label(&p.module, 10.5, dim()).max_w((w * 0.3).min(110.)));
    }
    let mut bottom = row().size(w - 16., 28.).gap(4.).center_y();
    let space = w - 16. - if p.automatable { 36. } else { 0. };
    if let Some(end) = goal {
        let bw = (space - 22.) * 0.5;
        bottom = bottom
            .child(bar(i, p, start, false, c, bw))
            .child(glyph(&NEXT, 14., lilac()))
            .child(bar(i, p, end, true, lilac(), bw));
    } else {
        bottom = bottom.child(bar(i, p, start, false, c, space));
    }
    if p.automatable {
        let spec = p.clone();
        bottom = bottom.child(tool(format!("plug-map-{i}-{}",p.id),
            "Map to Motion · left value at 0, right value at 1 · draw the Motion lane in Automation",
            &MOTION, if goal.is_some(){lilac()}else{dim()},move |s| mapping(s,i,&spec)).h(26.));
    }
    col()
        .key(format!("plug-param-{}", p.id))
        .size(w, 55.)
        .px(8.)
        .py(4.)
        .radius(6.)
        .fill(raised())
        .child(top)
        .child(bottom)
}

fn shift(s: &mut Studio, i: usize, j: usize) {
    s.rack_edit("Move plug-in", |rack| {
        if i < rack.len() && j < rack.len() {
            rack.swap(i, j);
        }
    });
    s.select_slot(j);
}

pub(super) fn view(s: &Studio, track: &Track, i: usize, w: f32, h: f32) -> El {
    let slot = &track.plugins[i];
    let entry = cadence_clap::lookup(&slot.id);
    let health = s.engine.as_ref().and_then(|e| e.plugin_health(track.id));
    let c = color(slot);
    let (status, fg) = if slot.bypass {
        ("Bypassed".into(), dim())
    } else if entry.is_none() {
        ("Missing · restore this build or bypass".into(), red())
    } else if let Some(error) = health.as_ref().and_then(|x| x.error.clone()) {
        (error, red())
    } else if track.muted {
        ("Source muted".into(), dim())
    } else if let Some(health) = health
        && health.ready
    {
        if health.missed == 0 {
            let ms = health.aligned_frames as f64 * 1000. / s.status.sample_rate.max(1) as f64;
            (format!("Live · {ms:.0} ms aligned"), mint())
        } else {
            (format!("Live · {} late blocks", health.missed), accent())
        }
    } else {
        ("Starting…".into(), dim())
    };
    let mut actions = row().gap(2.).center_y();
    if slot.kind == PluginKind::Effect {
        if i > 0 && track.plugins[i - 1].kind == PluginKind::Effect {
            actions = actions.child(tool("plug-up", "Earlier in chain", &UP, sub(), move |s| {
                shift(s, i, i - 1)
            }));
        }
        if i + 1 < track.plugins.len() {
            actions = actions.child(tool(
                "plug-down",
                "Later in chain",
                &CHEVRON,
                sub(),
                move |s| shift(s, i, i + 1),
            ));
        }
    }
    actions = actions.child(tool(
        "plug-clear",
        "Remove plug-in",
        &TRASH,
        sub(),
        move |s| {
            s.rack_edit("Remove plug-in", |rack| {
                if i < rack.len() {
                    rack.remove(i);
                }
            });
            s.select_slot(i.saturating_sub(1));
        },
    ));
    let mix = Parameter {
        id: u32::MAX,
        min: 0.,
        max: 1.,
        default: 1.,
        name: "Mix".into(),
        module: String::new(),
        stepped: false,
        automatable: false,
    };
    let mut head = row().size(w, 39.).gap(8.).center_y().child(
        col()
            .gap(2.)
            .w((w - if w >= 470. { 250. } else { 118. }).max(140.))
            .child(txt(&slot.name, 15., 660., main()))
            .child(txt(&status, 11., 570., fg).help(&status)),
    );
    head = head.child(el().grow(1.));
    if w >= 470. {
        head = head.child(label("Mix", 11., dim())).child(bar(
            i,
            &mix,
            slot.wet as f64,
            false,
            c,
            88.,
        ));
    }
    let mut body = col().size(w, h).gap(6.).child(head.child(actions));
    let Some(entry) = entry else {
        return body
            .child(label(
                "Drop the original .clap file or .vst3 bundle to reconnect.",
                13.,
                sub(),
            ))
            .child(label(
                format!("Identity  ·  {}", &slot.id[..16]),
                11.,
                dim(),
            ));
    };
    let params = &entry.descriptor.params;
    let pages = params.len().div_ceil(PAGE).max(1);
    let page = s.plugins.page.min(pages - 1);
    let mut list = col()
        .size(w, h - 48.)
        .gap(5.)
        .key(format!("plugin-controls-{}-{i}-{page}", track.id))
        .scroll(ScrollSpec::default());
    if w < 470. {
        list = list.child(
            row()
                .size(w - 8., 26.)
                .center_y()
                .gap(8.)
                .child(label("Mix", 12., sub()))
                .child(bar(i, &mix, slot.wet as f64, false, c, w - 55.)),
        );
    }
    if pages > 1 {
        list = list.child(
            row()
                .gap(6.)
                .center_y()
                .child(tool(
                    "plug-prev",
                    "Previous parameters",
                    &BACK,
                    sub(),
                    move |s| s.plugins.page = page.saturating_sub(1),
                ))
                .child(label(format!("{} / {pages}", page + 1), 11., sub()))
                .child(tool(
                    "plug-next",
                    "Next parameters",
                    &NEXT,
                    sub(),
                    move |s| s.plugins.page = (page + 1).min(pages - 1),
                )),
        );
    }
    let columns = if w >= 1110. {
        3
    } else if w >= 610. {
        2
    } else {
        1
    };
    let width = (w - 8. - (columns - 1) as f32 * 6.) / columns as f32;
    for chunk in params[page * PAGE..params.len().min((page + 1) * PAGE)].chunks(columns) {
        let mut line = row()
            .key(format!("plug-row-{}", chunk[0].id))
            .size(w - 8., 55.)
            .gap(6.);
        for p in chunk {
            line = line.child(control(i, slot, p, width));
        }
        list = list.child(line);
    }
    list = list.child(
        label(
            format!(
                "{}  ·  {}  ·  {}  ·  {} {}",
                entry.binary.format().label(),
                entry.descriptor.vendor,
                entry.descriptor.version,
                params.len(),
                if params.len() == 1 {
                    "control"
                } else {
                    "controls"
                }
            ),
            11.,
            dim(),
        )
        .max_w(w - 8.),
    );
    body = body.child(list);
    body
}
