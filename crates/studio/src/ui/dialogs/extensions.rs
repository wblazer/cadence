use super::*;
use cadence_extensions::{Control, Entry, Script, Target};
use rune::{Key, Phase};

mod workshop;

impl Studio {
    pub(crate) fn open_extensions(&mut self) {
        self.open(Modal::Extensions);
        if self.ui.modal != Some(Modal::Extensions) {
            return;
        }
        let target = if self.audio_clip() {
            Target::Clip
        } else if self.clip().is_some_and(|c| c.notes.is_empty()) {
            Target::Midi
        } else {
            Target::Notes
        };
        let state = &mut self.extensions;
        state.serial += 1;
        state.draft = None;
        if state.selected.is_empty()
            && let Some(e) = state
                .catalog
                .entries
                .iter()
                .find(|e| e.script.manifest.target == target)
        {
            state.choose(e.script.manifest.id.clone());
        }
        if self.services.is_some() && !state.busy {
            self.act(Command::Extensions { refresh: true });
        }
    }
}

fn run(s: &mut Studio) {
    let state = &s.extensions;
    if !state.busy
        && state.draft.is_none()
        && let Ok(entry) = state.catalog.get(&state.selected)
        && problem(s, entry).is_none()
        && let Some(clip) = s.selection.clip
    {
        s.act(Command::RunExtension {
            id: state.selected.clone(),
            generation: state.generation,
            clip,
            notes: s.selection.notes.clone(),
            params: state.params.clone(),
            seed: state.seed,
        });
    }
}

fn adjust(s: &mut Studio, i: usize, f: impl FnOnce(&Control, f64) -> f64) {
    let state = &mut s.extensions;
    if state.busy {
        return;
    }
    let Ok(entry) = state.catalog.get(&state.selected) else {
        return;
    };
    let Some(c) = entry.script.manifest.controls.get(i) else {
        return;
    };
    let current = state.params.get(&c.key).copied().unwrap_or(c.default);
    let new = f(c, current);
    if new.is_finite() {
        state.params.insert(c.key.clone(), c.snap(new));
        s.notice = None;
    }
}

fn number(v: f64) -> String {
    let value = format!("{v:.6}");
    value
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn control(s: &Studio, i: usize, c: &Control, w: f32, color: Color) -> El {
    let v = s
        .extensions
        .params
        .get(&c.key)
        .copied()
        .unwrap_or(c.default);
    let choice = !c.choices.is_empty();
    let value = if choice {
        c.choices[v as usize].clone()
    } else {
        format!("{} {}", number(v), c.unit).trim_end().into()
    };
    let label_w = (w * 0.32).clamp(87., 137.);
    let width = w - label_w - 68.;
    let x = ((v - c.min) / (c.max - c.min)) as f32;
    let help = format!(
        "{} · {value}   Drag or use arrows · Double-click resets",
        c.label
    );
    let mut slider = action(format!("ext-control-{i}"), &help, width, 30.)
        .role("slider")
        .label(&c.label)
        .range_value(v, c.min, c.max)
        .fill(base())
        .on_step(move |s: &mut Studio, step, _| adjust(s, i, |c, v| v + step as f64 * c.step))
        .on_set_value(move |s: &mut Studio, v, _| adjust(s, i, |_, _| v))
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = v as f32;
            }
            if d.cancelled() {
                adjust(s, i, |_, _| f64::from(d.data));
                return;
            }
            if d.phase == Phase::Down && d.clicks >= 2 {
                adjust(s, i, |c, _| c.default);
            } else if d.phase != Phase::Up {
                adjust(s, i, |c, _| {
                    if d.press_mods.shift {
                        d.data as f64 + (d.dx - d.dy) as f64 * c.step / 5.
                    } else {
                        c.min + (d.x / d.w).clamp(0., 1.) as f64 * (c.max - c.min)
                    }
                });
            }
        });
    if !choice {
        slider = slider
            .child(
                panel((x * width).max(1.), 30., color.alpha(0.18))
                    .radius(5.)
                    .absolute(0., 0.)
                    .inert(),
            )
            .child(
                panel((x * (width - 8.)).max(2.), 2., color)
                    .radius(1.)
                    .absolute(4., 26.)
                    .inert(),
            );
    }
    let text = txt(value, 12.5, 640., if choice { color } else { main() }).max_w(width - 10.);
    row()
        .w(w)
        .center_y()
        .gap(4.)
        .child(txt(&c.label, 12.5, 580., sub()).w(label_w))
        .child(
            action(
                format!("ext-down-{i}"),
                &format!("Less {}", c.label),
                28.,
                30.,
            )
            .fill(raised())
            .child(glyph(if choice { &BACK } else { &MINUS }, 14., sub()))
            .on_press(move |s: &mut Studio| {
                adjust(s, i, |c, v| {
                    if choice && v <= c.min {
                        c.max
                    } else {
                        v - c.step
                    }
                })
            }),
        )
        .child(slider.child(text))
        .child(
            action(
                format!("ext-up-{i}"),
                &format!("More {}", c.label),
                28.,
                30.,
            )
            .fill(raised())
            .child(glyph(if choice { &NEXT } else { &PLUS }, 14., sub()))
            .on_press(move |s: &mut Studio| {
                adjust(s, i, |c, v| {
                    if choice && v >= c.max {
                        c.min
                    } else {
                        v + c.step
                    }
                })
            }),
        )
}

fn badge(target: Target) -> (&'static Icon, Color, &'static str) {
    match target {
        Target::Notes => (&NOTES, lilac(), "Notes"),
        Target::Midi => (&ARP, accent(), "MIDI"),
        Target::Clip => (&MOTION, mint(), "Any clip"),
    }
}

fn entries(s: &Studio) -> impl Iterator<Item = &Entry> {
    let items = &s.extensions.catalog.entries;
    let local = items.iter().filter(|e| e.file.is_some());
    let stock = items.iter().filter(|e| e.file.is_none());
    local.chain(stock)
}

fn matches(entry: &Entry, query: &str) -> bool {
    let m = &entry.script.manifest;
    query.is_empty()
        || [
            m.name.as_str(),
            m.id.as_str(),
            m.about.as_str(),
            badge(m.target).2,
            entry.file.as_deref().unwrap_or("built-in"),
            if entry.file.is_some() {
                "local"
            } else {
                "built-in"
            },
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(query))
}

pub(super) fn header(s: &Studio, w: f32) -> El {
    if s.extensions.draft.is_some() {
        return workshop::header(s, w);
    }
    text_input(&s.ui.dialog.input, TextStyle::new(13., 520.))
        .key("ext-search")
        .label("Find an extension by name, description or publisher")
        .placeholder("Find a tool", sub())
        .single_line()
        .autofocus()
        .color(main())
        .fill(base())
        .border(1., line())
        .radius(7.)
        .focus_ring(1.5, 0., lilac())
        .padding(8.)
        .size((w - 206.).clamp(100., 218.), 31.)
        .on_edit(|s: &mut Studio| &mut s.ui.dialog.input)
        .on_key_preview(|s: &mut Studio, k, tx| {
            if k.key == Key::Enter && (k.mods.ctrl || k.mods.cmd) {
                if !tx.key_repeat() {
                    run(s);
                }
                return true;
            }
            false
        })
        .on_submit(|s: &mut Studio, _| {
            let query = s.ui.dialog.input.text.trim().to_lowercase();
            if s.extensions.busy || query.is_empty() {
                return;
            }
            let id = entries(s)
                .find(|e| matches(e, &query))
                .map(|e| e.script.manifest.id.clone());
            if let Some(id) = id
                && s.extensions.selected != id
            {
                s.extensions.choose(id);
                s.notice = None;
            }
        })
}

fn browser(s: &Studio, w: f32, height: f32) -> El {
    let state = &s.extensions;
    let query = s.ui.dialog.input.text.trim().to_lowercase();
    let mut found = false;
    let mut rows = col()
        .key("extension-list")
        .w(w)
        .gap(4.)
        .max_h(height)
        .scroll(ScrollSpec::default());
    for e in entries(s) {
        if !matches(e, &query) {
            continue;
        }
        found = true;
        let m = &e.script.manifest;
        let (icon, color, category) = badge(m.target);
        let id = m.id.clone();
        let active = id == state.selected;
        let width = w - 10.;
        let origin = if e.file.is_some() {
            "Local"
        } else {
            "Built-in"
        };
        rows = rows.child(
            action(format!("ext-{id}"), &m.name, width, 44.)
                .fill(if active { color.alpha(0.14) } else { base() })
                .border(1., if active { color.alpha(0.55) } else { clear() })
                .gap(9.)
                .child(glyph(icon, 17., color))
                .child(
                    col()
                        .w(width - 46.)
                        .gap(2.)
                        .child(
                            txt(&m.name, 13., 650., if active { color } else { main() })
                                .w(width - 46.),
                        )
                        .child(
                            txt(format!("{category} · {origin}"), 10.8, 540., sub()).w(width - 46.),
                        ),
                )
                .on_press(move |s: &mut Studio| {
                    if !s.extensions.busy && s.extensions.selected != id {
                        s.extensions.choose(id.clone());
                        s.notice = None;
                    }
                }),
        );
    }
    if found {
        rows
    } else {
        rows.child(info("No matching tools.", w - 10.))
    }
}

fn inspector(s: &Studio, e: &Entry, w: f32, short: bool) -> El {
    let m = &e.script.manifest;
    let (_, color, _) = badge(m.target);
    let mut head = line_of(w)
        .child(
            txt(&m.name, 16., 670., main())
                .max_w(w - 138.)
                .help(&m.about),
        )
        .child(label(format!("v{}", m.version), 11., dim()).max_w(58.))
        .child(el().grow(1.));
    if e.script.uses_seed {
        let n = s.extensions.seed;
        head = head.child(
            chip(
                "ext-seed",
                &format!("Seed {n}"),
                68.,
                raised(),
                color,
                |s| {
                    if !s.extensions.busy {
                        s.extensions.seed = (s.extensions.seed + 1) % 1000;
                    }
                },
            )
            .help("Next seed · try a fresh variation"),
        );
    }
    let mut panel = col().w(w).gap(if short { 4. } else { 7. }).child(head);
    if !short || m.controls.len() < 5 {
        panel = panel.child(
            rune::text(&m.about)
                .font(TextStyle::new(12.5, 490.))
                .color(sub())
                .w(w)
                .wrap_anywhere(),
        );
    }
    for (i, c) in m.controls.iter().enumerate() {
        panel = panel.child(control(s, i, c, w, color));
    }
    panel
}

fn problem(s: &Studio, e: &Entry) -> Option<&'static str> {
    if !matches(e, &s.ui.dialog.input.text.trim().to_lowercase()) {
        return Some("Select a matching tool or clear the search.");
    }
    if s.session.variation().is_some() {
        return Some("Keep or discard the current take first.");
    }
    if s.recording.is_some() {
        return Some("Stop recording before trying an extension.");
    }
    let Some(clip) = s.clip() else {
        return Some("Draw or select a clip first.");
    };
    let target = e.script.manifest.target;
    if clip.audio.is_some() && target != Target::Clip {
        return Some("Choose a MIDI clip for this tool.");
    }
    if clip.notes.is_empty() && target == Target::Notes {
        return Some("Choose a clip with notes.");
    }
    None
}

fn write_scope(script: &Script) -> String {
    use cadence_extensions::Write::*;
    [
        (TrackMix, "Track mix"),
        (ClipAutomation, "Clip automation"),
        (RemoveNotes, "Remove notes"),
        (ChangeNotes, "Edit notes"),
        (AddNotes, "Add notes"),
    ]
    .into_iter()
    .filter_map(|(op, label)| script.writes.contains(&op).then_some(label))
    .collect::<Vec<_>>()
    .join("  ·  ")
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let content = match &s.extensions.draft {
        Some(draft) => workshop::view(s, draft, w, h),
        None => shelf(s, w, h),
    };
    content
        .accepts_extensions(&["cadenza"])
        .on_drop_files(|s: &mut Studio, paths, _| {
            if let Some(path) = paths.first() {
                s.drop_file(path.clone());
            }
        })
}

fn shelf(s: &Studio, w: f32, h: f32) -> El {
    let state = &s.extensions;
    let current = state.catalog.get(&state.selected);
    let issues = state.catalog.issues.len();
    let compact = w < 570.;
    let count = state.catalog.entries.len();
    let refresh = |s: &mut Studio| {
        if !s.extensions.busy {
            s.notice = None;
            s.act(Command::Extensions { refresh: true });
        }
    };
    let mut top = line_of(w)
        .child(
            titled(
                "ext-install",
                "Add tools",
                &PLUS,
                105.,
                lilac(),
                Studio::add_extension,
            )
            .fill(lilac().alpha(0.13)),
        )
        .child(if compact {
            tool(
                "ext-refresh",
                "Refresh local tools",
                &REPEAT,
                sub(),
                refresh,
            )
        } else {
            titled("ext-refresh", "Refresh", &REPEAT, 93., sub(), refresh).fill(raised())
        })
        .child(chip(
            "ext-source",
            "Source",
            68.,
            raised(),
            main(),
            workshop::open_source,
        ))
        .child(el().grow(1.));
    if w >= 421. {
        top = top.child(chip("ext-reset", "Reset", 61., raised(), sub(), |s| {
            if !s.extensions.busy {
                s.extensions.choose(s.extensions.selected.clone());
                s.notice = None;
            }
        }));
    }
    if let Ok(e) = current.as_ref()
        && !state.busy
        && problem(s, e).is_none()
    {
        top = top.child(
            primary("ext-run", "Try as B", 94., run).help("Try as B · Ctrl Enter from search"),
        );
    } else {
        top = top.child(
            el().size(94., 34.)
                .center()
                .radius(6.)
                .fill(raised())
                .child(label(
                    if state.busy { "Working…" } else { "Try as B" },
                    12.5,
                    dim(),
                )),
        );
    }
    let mut content = col().w(w).gap(10.).child(top);
    if issues > 0 {
        content = content.child(
            txt(
                format!("{issues} local file errors   ·   See Add tools"),
                12.,
                570.,
                red(),
            )
            .w(w),
        );
    }
    let Ok(e) = current else {
        return content
            .child(info(
                "That tool is unavailable. Choose another or check your local files.",
                w,
            ))
            .child(browser(s, w, 225.));
    };
    let target = if let Some(reason) = problem(s, e) {
        txt(reason, 12., 570., accent()).w(w)
    } else if let Some(clip) = s.clip() {
        let scope = if clip.audio.is_some() {
            "Audio".into()
        } else if s.selection.notes.is_empty() {
            format!("All {}", note_count(clip.notes.len()))
        } else {
            format!("{} selected", note_count(s.selection.notes.len()))
        };
        let writes = write_scope(&e.script);
        let write_w = (writes.chars().count() as f32 * 7.2).min(w * 0.58);
        line_of(w)
            .child(
                txt(
                    format!(
                        "{}   /   {}   ·   {scope}",
                        s.track().map(|t| t.name.as_str()).unwrap_or(""),
                        clip.name
                    ),
                    12.,
                    580.,
                    mint(),
                )
                .max_w(w - write_w - 10.),
            )
            .child(el().grow(1.))
            .child(txt(&writes, 12., 610., lilac()).max_w(write_w).help(writes))
    } else {
        heading("Select a clip")
    };
    let left = if compact { 151. } else { 208. };
    let list_height = if h < 500. {
        (h - 188.).max(188.)
    } else {
        (h - 240.)
            .clamp(238., 480.)
            .min((count as f32 * 48.).max(238.))
    };
    let columns = row()
        .w(w)
        .gap(12.)
        .child(browser(s, left, list_height))
        .child(inspector(s, e, w - left - 12., h < 524.));
    content = content.child(target).child(columns);
    if h > 530. {
        content = content.child(divider(w)).child(
            line_of(w)
                .child(
                    txt(
                        "A stays untouched. Keep B for one undo step.",
                        12.,
                        500.,
                        sub(),
                    )
                    .max_w(w * 0.63),
                )
                .child(el().grow(1.))
                .child(txt(&e.script.manifest.id, 11.5, 580., dim()).max_w(w * 0.32)),
        );
    }
    content
}
