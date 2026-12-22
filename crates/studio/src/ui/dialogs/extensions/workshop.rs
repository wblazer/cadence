use super::*;
use crate::actions::extensions::maker::{Draft, Source, fork};
use cadence_extensions::{MAX_BYTES, TEMPLATE};
use rune::Span;

impl Studio {
    pub(crate) fn add_extension(&mut self) {
        if self.ui.modal != Some(Modal::Extensions) {
            self.open_extensions();
        }
        if self.ui.modal == Some(Modal::Extensions) {
            self.extensions.serial += 1;
            self.notice = None;
            self.extensions.draft = Some(Box::new(Draft::new("New source".into(), String::new())));
        }
    }

    pub(in crate::ui) fn review_extension(&mut self, path: PathBuf) {
        if self.extensions.busy || self.hand_editing() || self.recording.is_some() {
            self.error("Finish the current edit or recording before reviewing a tool");
            return;
        }
        if self.ui.modal.is_none() {
            self.open(Modal::Extensions);
            self.extensions.draft = None;
        } else if self.ui.modal != Some(Modal::Extensions)
            || self
                .extensions
                .draft
                .as_ref()
                .is_some_and(|d| !d.input.text.is_empty())
        {
            self.error("Close the current dialog before dropping a tool");
            return;
        }
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let origin = format!("Dropped file   /   {file}");
        self.begin_review(origin, Source::Drop(path));
    }

    pub(crate) fn use_extension(&mut self, id: String) {
        self.ui.dialog.input = TextEdit::new("");
        self.extensions.draft = None;
        if self.extensions.selected != id {
            self.extensions.choose(id);
        }
        self.notice = None;
    }
}

pub(super) fn open_source(s: &mut Studio) {
    if let Ok(entry) = s.extensions.catalog.get(&s.extensions.selected) {
        let origin = entry
            .file
            .as_ref()
            .map(|f| format!("Local tool   /   {f}"))
            .unwrap_or_else(|| "Built-in   /   Make a copy to customize".into());
        s.begin_review(origin, Source::Text(entry.script.source.clone()));
    }
}

fn clone_source(s: &mut Studio) {
    let state = &s.extensions;
    let script = if let Some(Ok(script)) = state.draft.as_ref().and_then(|d| d.validation()) {
        script
    } else if let Ok(entry) = state.catalog.get(&state.selected) {
        &entry.script
    } else {
        return;
    };
    let mut params = Default::default();
    if state
        .catalog
        .get(&state.selected)
        .is_ok_and(|e| e.script.source == script.source)
    {
        params = state.params.clone();
    }
    let text = fork(script, &state.catalog, &params);
    s.begin_review(
        format!("Copy of {}", script.manifest.name),
        Source::Text(text),
    );
}

fn template(s: &mut Studio) {
    let script = Script::parse(TEMPLATE.into()).expect("Valid Afterglow template");
    let text = fork(&script, &s.extensions.catalog, &Default::default());
    s.begin_review(
        "Template   /   Change .5 to .75 for a later answer".into(),
        Source::Text(text),
    );
}

fn restore(s: &mut Studio) {
    if let Some(Ok(script)) = s.extensions.draft.as_ref().and_then(|d| d.validation())
        && let Ok(entry) = s.extensions.catalog.get(&script.manifest.id)
    {
        s.begin_review(
            format!("Previous version   /   {}", script.manifest.name),
            Source::Previous(entry.clone()),
        );
    }
}

fn back(s: &mut Studio) {
    if let Some(d) = s.extensions.draft.as_mut()
        && d.confirming
    {
        d.confirming = false;
        return;
    }
    s.extensions.serial += 1;
    s.extensions.draft = None;
    if s.extensions.selected.is_empty() {
        s.open_extensions();
    }
    s.notice = None;
}

pub(super) fn header(s: &Studio, w: f32) -> El {
    let text = if s.extensions.draft.as_ref().is_some_and(|d| d.confirming) {
        "Review"
    } else {
        "All tools"
    };
    if w < 324. {
        tool("workshop-back", text, &BACK, sub(), back)
    } else {
        titled("workshop-back", text, &BACK, 96., sub(), back).fill(raised())
    }
}

fn colors(source: &str) -> Vec<Span> {
    let mut spans = vec![];
    let mut start = 0;
    for line in source.split_inclusive('\n') {
        let text = line.trim();
        let offset = start + line.len() - line.trim_start().len();
        let word = text.split_whitespace().next().unwrap_or_default();
        if text.starts_with("//") {
            spans.push(Span::new(offset, offset + text.len()).color(dim()));
        } else if text.starts_with('@') {
            spans.push(Span::new(offset, offset + word.len()).color(lilac()));
        } else if matches!(word, "for" | "if" | "let") {
            spans.push(Span::new(offset, offset + word.len()).color(mint()));
        } else if let Some((op, _)) = text.split_once('(')
            && matches!(op, "add" | "set" | "drop" | "mix" | "point")
        {
            spans.push(Span::new(offset, offset + op.len()).color(accent()));
        }
        start += line.len();
    }
    spans
}

fn source_editor(s: &Studio, d: &Draft, w: f32, h: f32) -> El {
    let input = &d.input;
    let current = input.line_of_byte(input.focus) + 1;
    let origin: String = d
        .origin
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                '�'
            } else {
                c
            }
        })
        .collect();
    let head = line_of(w - 20.)
        .child(txt(&origin, 12., 560., sub()).max_w(w - 176.).help(origin))
        .child(el().grow(1.))
        .child(label(format!("Line {current}"), 11.5, dim()))
        .child(
            action("workshop-copy", "Copy full source", 69., 26.)
                .gap(6.)
                .child(glyph(&DUP, 14., sub()))
                .child(label("Copy", 12., sub()))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(d) = &s.extensions.draft {
                        tx.copy(d.input.text.clone());
                    }
                }),
        );
    let mut field = text_input(input, TextStyle::new(12.5, 460.).mono().lh(19.))
        .key("workshop-source")
        .label("Cadenza source")
        .color(main())
        .caret(lilac(), lilac().alpha(0.27))
        .spans(colors(&input.text))
        .placeholder("Paste your .cadenza source here", dim())
        .max_len(MAX_BYTES + 1)
        .w(w - 30.)
        .min_h(h - 20.)
        .wrap_anywhere()
        .autofocus()
        .reveal_caret_on_focus(true)
        .on_edit_opt(|s: &mut Studio| {
            s.extensions
                .draft
                .as_mut()
                .filter(|_| !s.extensions.busy)
                .map(|d| &mut d.input)
        })
        .on_key_preview(|s: &mut Studio, k, tx| {
            if k.key == Key::Enter && (k.mods.ctrl || k.mods.cmd) {
                if !tx.key_repeat() {
                    s.check_draft();
                }
                return true;
            }
            false
        })
        .on_submit(|s: &mut Studio, _| {
            if !s.extensions.busy
                && let Some(draft) = &mut s.extensions.draft
            {
                let input = &mut draft.input;
                let line = &input.text[input.line_range(input.line_of_byte(input.focus))];
                let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
                if input.text.len() + indent.len() <= MAX_BYTES {
                    input.insert(&format!("\n{indent}"));
                }
            }
        });
    if let Some(Err(message)) = d.validation()
        && let Some(n) = error_line(message)
    {
        let range = input.line_range(n.saturating_sub(1));
        field = field
            .text_highlight(rune::TextHighlight::new(range, red().alpha(0.18)).key("invalid-line"));
    }
    col()
        .key("workshop-document")
        .w(w)
        .radius(9.)
        .fill(base())
        .border(
            1.,
            if input.focused {
                lilac().alpha(0.45)
            } else {
                line()
            },
        )
        .child(row().w(w).h(34.).px(10.).center_y().child(head))
        .child(divider(w))
        .child(
            col()
                .key(format!("tool-code-{}", s.extensions.serial))
                .w(w)
                .h(h)
                .scroll(ScrollSpec::default())
                .child(col().w(w - 10.).padding(10.).child(field)),
        )
}

fn paragraph(message: impl Into<String>, w: f32, color: Color) -> El {
    rune::text(message.into())
        .font(TextStyle::new(12.5, 530.))
        .color(color)
        .w(w)
        .wrap_anywhere()
}

fn error_line(message: &str) -> Option<usize> {
    message
        .strip_prefix("Line ")
        .and_then(|s| s.split(':').next()?.parse::<usize>().ok())
}

fn issue(message: &str, w: f32) -> El {
    let line = error_line(message);
    let mut bar = line_of(w).child(paragraph(
        message,
        w - if line.is_some() { 100. } else { 0. },
        red(),
    ));
    if let Some(n) = line {
        bar = bar.child(
            action("workshop-jump", "Select the line with this error", 90., 30.)
                .fill(red().alpha(0.11))
                .child(txt(format!("Line {n}"), 12., 620., red()))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(d) = &mut s.extensions.draft {
                        let range = d.input.line_range(n.saturating_sub(1));
                        d.input.set_selection(range.start, range.end);
                        tx.focus("workshop-source", false);
                        tx.scroll_center_highlight_in_instant(
                            "workshop-document",
                            "workshop-source",
                            "invalid-line",
                        );
                    }
                }),
        );
    }
    bar
}

fn summary(script: &Script, w: f32) -> El {
    let m = &script.manifest;
    let (icon, color, target) = badge(m.target);
    let writes = write_scope(script);
    let writes = if writes.is_empty() {
        "No score writes".into()
    } else {
        writes
    };
    col()
        .w(w)
        .gap(6.)
        .child(
            line_of(w)
                .child(glyph(icon, 19., color))
                .child(
                    txt(&m.name, 17., 670., main())
                        .max_w(w - 192.)
                        .help(&m.name),
                )
                .child(label(format!("v{}", m.version), 11.5, sub()))
                .child(el().grow(1.))
                .child(glyph(&CHECK, 15., mint()))
                .child(txt("Checked", 12., 620., mint())),
        )
        .child(paragraph(
            format!("{}   /   {target}   /   {writes}", m.id),
            w,
            color,
        ))
}

fn confirmation(old: &Entry, script: &Script, w: f32) -> El {
    let mut panel = col()
        .w(w)
        .gap(12.)
        .child(txt("Update this local tool?", 18., 650., main()))
        .child(paragraph(old.file.as_deref().unwrap_or_default(), w, sub()));
    for (tag, script) in [("Installed", &*old.script), ("Replacement", script)] {
        panel = panel.child(heading(tag)).child(summary(script, w));
    }
    let line = old
        .script
        .source
        .lines()
        .zip(script.source.lines())
        .take_while(|(a, b)| a == b)
        .count();
    let before = old.script.source.lines().nth(line);
    let after = script.source.lines().nth(line);
    if before.is_some() || after.is_some() {
        let mut excerpt = col()
            .w(w)
            .padding(10.)
            .radius(7.)
            .fill(base())
            .gap(5.)
            .child(heading(format!("First change   /   Line {}", line + 1)));
        for (mark, text, color) in [("−", before, red()), ("+", after, mint())] {
            if let Some(text) = text {
                excerpt = excerpt.child(
                    rune::text(format!("{mark}  {}", text.trim()))
                        .font(TextStyle::new(12., 500.).mono())
                        .color(color)
                        .max_w(w - 22.)
                        .truncate(),
                );
            }
        }
        panel = panel.child(excerpt);
    }
    panel
        .child(paragraph("Same ID, different source. Restore the old file from Source → Previous. Kept notes and songs won’t change.",w,sub()))
        .child(line_of(w)
            .child(chip("workshop-cancel-update","Cancel",77.,raised(),sub(),back))
            .child(el().grow(1.))
            .child(primary("workshop-confirm","Back up & update",149.,Studio::save_draft)))
}

pub(super) fn view(s: &Studio, d: &Draft, w: f32, h: f32) -> El {
    let state = &s.extensions;
    let valid = d.validation();
    let empty = d.input.text.is_empty() && valid.is_none() && !state.busy;
    let mut panel = col().key("workshop").w(w).gap(10.);
    let mut actions = line_of(w).key("workshop-actions");
    if let Some(Ok(script)) = valid {
        let id = &script.manifest.id;
        let current = state.catalog.get(id).ok();
        if d.confirming
            && let Some(old) = current
        {
            return confirmation(old, script, w);
        }
        panel = panel.child(summary(script, w).key("workshop-summary"));
        if h >= 610. {
            panel = panel.child(paragraph(&script.manifest.about, w, sub()));
        }
        actions = actions.child(
            titled(
                "workshop-clone",
                "Make a copy",
                &DUP,
                126.,
                lilac(),
                clone_source,
            )
            .fill(lilac().alpha(0.12))
            .help("New local ID · keeps the original and copies dial settings"),
        );
        let same = current.is_some_and(|old| old.script.source == script.source);
        if same && current.is_some_and(|old| old.has_previous) {
            actions = actions.child(chip(
                "workshop-previous",
                "Previous",
                86.,
                raised(),
                main(),
                restore,
            ));
        }
        actions = actions.child(el().grow(1.));
        if id.starts_with("cadence.") || state.catalog.duplicates.contains(id) {
            let why = if id.starts_with("cadence.") {
                "Built-in ID · copy to customize"
            } else {
                "Duplicate ID · copy to rename"
            };
            actions = actions.child(txt(why, 12., 590., accent()).max_w(w - 148.));
        } else if !state.busy {
            let label = if same {
                "Use installed"
            } else if current.is_some() {
                "Update…"
            } else {
                "Add & reload"
            };
            actions = actions.child(primary("workshop-save", label, 126., Studio::save_draft));
        }
    } else {
        let title = if empty {
            "Drop a .cadenza file or paste its source"
        } else {
            "Review source"
        };
        panel = panel.child(txt(title, 16., 640., main()).w(w));
        if empty {
            let mut row = line_of(w).child(
                titled(
                    "workshop-template",
                    "Start with a template",
                    &PLUS,
                    175.,
                    lilac(),
                    template,
                )
                .fill(lilac().alpha(0.13)),
            );
            if let Ok(entry) = state.catalog.get(&state.selected) {
                row = row.child(
                    action(
                        "workshop-clone",
                        "Clone this tool with your settings",
                        (w - 182.).min(250.),
                        32.,
                    )
                    .fill(raised())
                    .gap(7.)
                    .child(glyph(&DUP, 15., sub()))
                    .child(
                        txt(
                            format!("Clone {}", entry.script.manifest.name),
                            12.5,
                            600.,
                            main(),
                        )
                        .max_w(w - 220.),
                    )
                    .on_press(clone_source),
                );
            }
            panel = panel.child(row);
        } else if let Some(Err(message)) = valid {
            panel = panel.child(issue(message, w));
        } else if d.input.text.len() > MAX_BYTES {
            panel = panel.child(issue("Source exceeds 64 KiB. Use a smaller script.", w));
        } else {
            panel = panel.child(info(
                if state.busy {
                    "Checking source…"
                } else {
                    "Check your edits before adding this tool."
                },
                w,
            ));
        }
        actions = actions
            .child(chip(
                "workshop-cancel",
                "Cancel",
                78.,
                raised(),
                main(),
                back,
            ))
            .child(el().grow(1.));
        if !state.busy && d.input.text.len() <= MAX_BYTES {
            actions = actions
                .child(label("Ctrl Enter", 12., dim()))
                .child(primary(
                    "workshop-check",
                    "Check source",
                    125.,
                    Studio::check_draft,
                ));
        }
    }
    let height = (h - if h >= 610. { 356. } else { 299. }).clamp(82., 385.);
    panel = panel
        .child(source_editor(s, d, w, height))
        .child(actions)
        .child(info(
            "Adding never runs code. Connected agents can read installed source.",
            w,
        ));
    if empty {
        for issue in &state.catalog.issues {
            panel = panel.child(paragraph(
                format!("{} · {}", issue.file, issue.error),
                w,
                red(),
            ));
        }
        panel = panel.child(copy_path("ext-directory", root(s).join("extensions"), w));
    }
    panel
}
