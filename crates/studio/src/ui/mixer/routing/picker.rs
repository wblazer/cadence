use super::*;

pub(super) fn pages(state: &State, n: usize, size: usize) -> (usize, El) {
    if n <= size {
        return (0, el().size(0., 0.));
    }
    let offset = state.offset.min(n.saturating_sub(1)) / size * size;
    let last = (n - 1) / size * size;
    let page = row()
        .center_y()
        .gap(2.)
        .child(tool(
            "route-prev",
            "Previous page",
            &BACK,
            sub(),
            move |s| s.ui.dialog.routing.offset = if offset == 0 { last } else { offset - size },
        ))
        .child(
            txt(
                format!("{}/{}", offset / size + 1, last / size + 1),
                11.5,
                560.,
                sub(),
            )
            .max_w(70.),
        )
        .child(tool("route-next", "Next page", &NEXT, sub(), move |s| {
            s.ui.dialog.routing.offset = if offset == last { 0 } else { offset + size }
        }));
    (offset, page)
}

pub(super) fn incoming(p: &Project, id: u64) -> impl Iterator<Item = &Track> {
    p.tracks.iter().filter(move |t| {
        t.routing.output == Some(id)
            || t.routing.sends.iter().any(|s| s.target == id)
            || t.routing.duck.is_some_and(|d| d.source == id)
    })
}

fn create_group(s: &mut Studio) {
    let state = &s.ui.dialog.routing;
    let text = state.name.text.trim();
    let name = if text.is_empty() {
        format!("Bus {}", s.project().tracks.len() + 1)
    } else {
        text.to_string()
    };
    let tracks = s
        .project()
        .tracks
        .iter()
        .filter(|t| state.members.contains(&t.id))
        .map(|t| t.id)
        .collect();
    s.route_edit(
        "Group tracks",
        Edit::AddBus {
            id: None,
            name: Some(name),
            tracks,
            return_fx: None,
        },
        Page::Home,
    );
}

pub(super) fn returns(t: &Track, w: f32) -> El {
    let id = t.id;
    let mut list = col().w(w).gap(7.).child(back("New parallel return", w));
    for (kind, label, detail) in [
        (
            EffectKind::Reverb,
            "Reverb",
            "Add space around the dry track",
        ),
        (EffectKind::Delay, "Delay", "Echoes in time with the song"),
        (
            EffectKind::Compressor,
            "Compressor",
            "Blend in parallel compression",
        ),
        (EffectKind::Chorus, "Chorus", "Widen a voice or keys"),
        (EffectKind::Drive, "Drive", "Mix in some grit"),
    ] {
        list = list.child(
            action(format!("new-return-{label}"), label, w, 32.)
                .fill(raised())
                .gap(10.)
                .child(txt(label, 12.5, 640., mint()).w(108.))
                .child(txt(detail, 12., 510., sub()).w(w - 174.))
                .child(glyph(&PLUS, 15., mint()))
                .on_press(move |s: &mut Studio| {
                    s.route_edit(
                        "Add FX return",
                        Edit::AddBus {
                            id: None,
                            name: Some(format!("{label} {}", s.project().tracks.len() + 1)),
                            tracks: vec![id],
                            return_fx: Some(kind),
                        },
                        Page::Home,
                    );
                    if !matches!(s.notice, Some((_, _, true))) {
                        s.route_focus(id);
                    }
                }),
        );
    }
    list.child(
        txt(
            "100% wet • −12 dB post-fader send. Click the new send’s name to edit its return.",
            12.,
            480.,
            sub(),
        )
        .w(w)
        .wrap(),
    )
}

fn choose(s: &mut Studio, from: u64, id: u64, page: Page) {
    match page {
        Page::Group => {
            let members = &mut s.ui.dialog.routing.members;
            if !members.remove(&id) {
                members.insert(id);
            }
        }
        Page::Key => {
            let duck = s.track().and_then(|t| t.routing.duck).unwrap_or_default();
            s.route_edit(
                "Set sidechain",
                Edit::Duck {
                    track: from,
                    sidechain: Some(Ducker { source: id, ..duck }),
                },
                Page::Dynamics,
            );
        }
        Page::Output => s.route_edit(
            "Route output",
            Edit::Output {
                track: from,
                target: Some(id),
            },
            Page::Home,
        ),
        Page::Send => s.route_edit(
            "Add send",
            Edit::Send {
                track: from,
                target: id,
                db: Some(-12.),
                pre: false,
            },
            Page::Home,
        ),
        _ => s.route_focus(id),
    }
}

fn relation(s: &Studio, from: u64, t: &Track, page: Page) -> String {
    if page == Page::Inputs {
        let mut links = Vec::new();
        if t.routing.output == Some(from) {
            links.push("Output".into());
        }
        if let Some(send) = t.routing.sends.iter().find(|send| send.target == from) {
            links.push(format!(
                "{} {:+.1} dB",
                if send.pre { "Pre" } else { "Post" },
                send.db
            ));
        }
        if t.routing.duck.is_some_and(|d| d.source == from) {
            links.push("Duck target".into());
        }
        links.join(" + ")
    } else if page == Page::Channel {
        let mut detail = format!("→ {}", destination(s, t.routing.output).0);
        if let Some(first) = t.routing.sends.first() {
            let target = destination(s, Some(first.target)).0;
            detail.push_str(&format!("   ·   {target} {:+.1} dB", first.db));
            if t.routing.sends.len() > 1 {
                detail.push_str(&format!("  +{}", t.routing.sends.len() - 1));
            }
        }
        if let Some(d) = t.routing.duck {
            detail.push_str(&format!(
                "   ·   Duck: {}",
                destination(s, Some(d.source)).0
            ));
        }
        detail
    } else {
        format!("→ {}", destination(s, t.routing.output).0)
    }
}

fn line_item(s: &Studio, from: u64, t: &Track, index: usize, w: f32) -> El {
    let state = &s.ui.dialog.routing;
    let page = state.page;
    let id = t.id;
    let selected = match page {
        Page::Group => state.members.contains(&id),
        Page::Key => s
            .track()
            .and_then(|t| t.routing.duck)
            .is_some_and(|d| d.source == id),
        Page::Output => s.track().is_some_and(|t| t.routing.output == Some(id)),
        Page::Channel => id == from,
        _ => false,
    };
    let fg = lane(t.color);
    let marker = if selected {
        glyph(&CHECK, 16., mint())
    } else if page == Page::Group {
        panel(14., 14., base()).border(1., dim()).radius(4.)
    } else {
        glyph(&NEXT, 14., dim())
    };
    let title = format!("{}    {}", index + 1, t.name);
    let name_w = (w - 78.) * if page == Page::Channel { 0.36 } else { 0.5 };
    action(format!("route-pick-{id}"), &title, w, 30.)
        .gap(9.)
        .fill(if selected {
            mint().alpha(0.09)
        } else {
            raised()
        })
        .child(panel(4., 17., fg).radius(2.))
        .child(txt(&title, 12.5, 590., main()).w(name_w))
        .child(txt(relation(s, from, t, page), 11.5, 520., sub()).w(w - 78. - name_w))
        .child(marker)
        .on_press(move |s: &mut Studio| choose(s, from, id, page))
}

pub(super) fn view(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let from = t.id;
    let state = &s.ui.dialog.routing;
    let page = state.page;
    let title = match page {
        Page::Channel => "All channels  ·  Outputs, sends & sidechains",
        Page::Output => "Main output",
        Page::Group => "Group tracks through a new bus",
        Page::Send => "Send a copy • −12 dB post-fader",
        Page::Key => "Choose the track that triggers ducking",
        Page::Inputs => "Inputs & sidechain destinations",
        _ => return el(),
    };
    let mut list = col().w(w).gap(6.).child(back(title, w));
    if page == Page::Group {
        let name = text_input(&state.name, TextStyle::new(13., 520.))
            .key("route-name")
            .placeholder("Bus name", dim())
            .label("Bus name")
            .single_line()
            .fill(base())
            .radius(6.)
            .color(main())
            .padding(8.)
            .focus_ring(1., 0., mint())
            .size(w - 157., 31.)
            .on_edit(|s: &mut Studio| &mut s.ui.dialog.routing.name)
            .on_submit(|s: &mut Studio, _| create_group(s));
        let count = state.members.len();
        list = list.child(row().w(w).gap(7.).center_y().child(name).child(chip(
            "route-create",
            &format!("Create bus  ·  {count}"),
            150.,
            mint(),
            ink(),
            create_group,
        )));
    } else if page == Page::Output {
        list = list.child(chip(
            "route-main",
            "Master • Direct",
            w,
            mint().alpha(0.1),
            mint(),
            move |s| {
                s.route_edit(
                    "Route to Master",
                    Edit::Output {
                        track: from,
                        target: None,
                    },
                    Page::Home,
                );
            },
        ));
    }
    let query = state.search.text.trim().to_lowercase();
    let linked: HashSet<_> = if page == Page::Inputs {
        incoming(s.project(), from).map(|t| t.id).collect()
    } else {
        HashSet::new()
    };
    let sent: HashSet<_> = t.routing.sends.iter().map(|s| s.target).collect();
    let matches: Vec<_> = s
        .project()
        .tracks
        .iter()
        .enumerate()
        .filter(|(i, other)| {
            let available = match page {
                Page::Group | Page::Channel => true,
                Page::Inputs => linked.contains(&other.id),
                Page::Send => {
                    other.id != from
                        && !sent.contains(&other.id)
                        && t.routing.output != Some(other.id)
                }
                Page::Output => other.id != from && !sent.contains(&other.id),
                _ => other.id != from,
            };
            available
                && (query.is_empty()
                    || other.name.to_lowercase().contains(&query)
                    || (i + 1).to_string() == query)
        })
        .collect();
    let size = ((h - if matches!(page, Page::Group | Page::Output) {
        173.
    } else {
        134.
    }) / 36.)
        .floor()
        .clamp(2., 10.) as usize;
    let (offset, pages) = pages(state, matches.len(), size);
    let search = text_input(&state.search, TextStyle::new(12.5, 510.))
        .key("route-search")
        .placeholder("Find by name or channel number", dim())
        .label("Find a track")
        .single_line()
        .color(main())
        .fill(base())
        .radius(6.)
        .padding(8.)
        .focus_ring(1., 0., mint())
        .size(if matches.len() > size { w - 146. } else { w }, 30.)
        .on_edit(|s: &mut Studio| {
            s.ui.dialog.routing.offset = 0;
            &mut s.ui.dialog.routing.search
        });
    list = list.child(row().w(w).center_y().gap(8.).child(search).child(pages));
    if matches.is_empty() {
        let message = match page {
            Page::Inputs if query.is_empty() => {
                "No receives yet. Route another channel here, or use Group bus."
            }
            Page::Send if query.is_empty() => {
                "No other destinations yet. Use + FX return to create one."
            }
            _ => "No matching channels.",
        };
        list = list.child(txt(message, 12., 530., sub()).w(w).wrap());
    }
    for &(i, t) in matches.iter().skip(offset).take(size) {
        list = list.child(line_item(s, from, t, i, w));
    }
    list
}
