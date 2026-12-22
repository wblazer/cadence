use super::*;
use rune::Phase;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Family {
    All,
    Grid,
    Voice(Instrument),
}

fn type_label(patch: &Patch) -> String {
    let name = patch.instrument.name();
    if patch.graph.is_some() && patch.fx_graph.is_some() {
        format!("{name} · Grid + FX")
    } else if patch.graph.is_some() {
        format!("{name} · Grid")
    } else if patch.fx_graph.is_some() {
        format!("{name} · FX Grid")
    } else {
        name.into()
    }
}

fn contains_words(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query.split_whitespace().all(|word| name.contains(word))
}

fn matching(state: &State) -> Vec<usize> {
    let query = state.input.text.trim().to_lowercase();
    presets()
        .iter()
        .enumerate()
        .filter(|(_, (_, p))| match state.family {
            Family::All => true,
            Family::Grid => p.graph.is_some() || p.fx_graph.is_some(),
            Family::Voice(kind) => p.instrument == kind,
        })
        .filter(|(_, (name, p))| {
            query.is_empty()
                || contains_words(
                    &format!(
                        "{name} {} {}",
                        type_label(p),
                        p.fx_graph.as_ref().map_or("", |fx| &fx.name)
                    ),
                    &query,
                )
        })
        .map(|(i, _)| i)
        .collect()
}

fn filter(s: &Studio, family: Family) -> El {
    let (name, width, color) = match family {
        Family::All => ("All", 42., main()),
        Family::Grid => ("Grid", 48., lilac()),
        Family::Voice(kind) => (
            kind.name(),
            21. + kind.name().len() as f32 * 7.,
            accent_for(s),
        ),
    };
    let selected = s.ui.dialog.family == family;
    action(format!("family-{name}"), name, width, 28.)
        .fill(if selected {
            color.alpha(0.17)
        } else {
            raised()
        })
        .child(txt(name, 12., 600., if selected { color } else { main() }))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.ui.dialog.family = family;
            tx.focus("sound-search", false);
        })
}

pub(super) fn search(s: &Studio, m: Modal, w: f32) -> El {
    text_input(&s.ui.dialog.input, TextStyle::new(13., 520.))
        .key("sound-search")
        .label("Find a sound by name or family")
        .placeholder("Find a sound", sub())
        .single_line()
        .autofocus()
        .color(main())
        .fill(base())
        .border(1., line())
        .radius(7.)
        .focus_ring(1.5, 0., accent_for(s))
        .padding(8.)
        .size(w, 31.)
        .on_edit(|s: &mut Studio| &mut s.ui.dialog.input)
        .on_submit(move |s: &mut Studio, _| {
            if !s.ui.dialog.personal
                && let [i] = matching(&s.ui.dialog)[..]
            {
                s.choose_preset(i, m == Modal::AddTrack || s.track().is_none());
            }
        })
}

fn preset_edits(s: &Studio, index: usize, add: bool) -> (u64, Vec<Edit>) {
    let (name, patch) = &presets()[index];
    let mut edits = vec![];
    let track = if !add && let Some(t) = s.track() {
        t.id
    } else {
        let id = s.session.next_id().max(s.session.project().next_id());
        edits.push(Edit::AddTrack {
            id: Some(id),
            name: Some(name.clone()),
            instrument: Some(patch.instrument),
            color: None,
        });
        let bar = s.timeline().measure(s.status.beat);
        let start = bar.start;
        edits.push(Edit::AddClip {
            track: id,
            id: None,
            name: Some(name.clone()),
            start,
            length: s.timeline().bar_start(bar.index + 4) - start,
            notes: vec![],
        });
        id
    };
    edits.push(Edit::Preset {
        track,
        name: name.clone(),
    });
    (track, edits)
}

fn preview_pitch(i: Instrument) -> u8 {
    match i {
        Instrument::Kit | Instrument::Sub | Instrument::Bass => 36,
        Instrument::Bell | Instrument::Lead => 67,
        _ => 60,
    }
}

fn quiet_reason(s: &Studio, add: bool) -> Option<&'static str> {
    let song = s.session.project();
    let track = s.track().filter(|_| !add);
    if s.missing_output() {
        Some("No output device. Close this panel and click the status bar to retry.")
    } else if song.master == 0. {
        Some("Master volume is at zero. Raise it in the mixer to hear sounds.")
    } else if track.is_some_and(|t| t.muted) {
        Some("This track is muted. Switch off M to hear it.")
    } else if track.is_some_and(|t| !song.audible_parts().any(|part| part.id == t.id)) {
        Some("Check solo and mute on this track and its output bus.")
    } else if track.is_none() && song.tracks.iter().any(|t| t.solo) {
        Some("Other tracks are soloed. Switch off S to hear this track.")
    } else if track.is_some_and(|t| t.value_at(Param::Gain, s.song_beat()) <= 0.) {
        Some("Track volume is at zero here. Check the mixer or automation.")
    } else {
        None
    }
}

impl Studio {
    fn choose_preset(&mut self, index: usize, add: bool) {
        let (_, edits) = preset_edits(self, index, add);
        let (name, patch) = &presets()[index];
        let label = format!("{} {name}", if add { "Add" } else { "Load" });
        self.dismiss();
        let revision = self.session.revision();
        self.edit(label, edits);
        if self.session.revision() == revision {
            return;
        }
        if add {
            self.selection.panel = Panel::Notes;
            self.ui.clip_focus = false;
            self.ui.center_pitch = match patch.instrument {
                Instrument::Kit => 42,
                Instrument::Bass | Instrument::Sub => 40,
                _ => 64,
            };
            self.ui.octave = (self.ui.center_pitch / 12 - 1) as i8;
        }
        if let Some(reason) = quiet_reason(self, false) {
            self.message(reason);
        } else if !self.status.playing {
            self.audition(preview_pitch(patch.instrument));
        }
    }
}

fn preset(s: &Studio, i: usize, w: f32, add: bool) -> El {
    let (name, p) = &presets()[i];
    let instrument = p.instrument;
    let color = lane(match instrument {
        Instrument::Keys => 4,
        Instrument::Kit => 2,
        Instrument::Lead => 0,
        Instrument::Sampler => 1,
        Instrument::Bass | Instrument::Sub => 3,
        Instrument::Pad => 6,
        Instrument::Bell => 5,
        Instrument::Synth => 9,
        Instrument::Pluck => 8,
    });
    let active = !add && s.track().is_some_and(|t| t.patch == *p);
    let listen = action(format!("listen-{i}"), "Hold to audition", 34., 34.)
        .radius(6.)
        .fill(color.alpha(0.125))
        .child(glyph(super::instrument(instrument), 18., color))
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            let pitch = preview_pitch(instrument);
            if d.phase == Phase::Down {
                let (track, edits) = preset_edits(s, i, add);
                s.trial(&edits);
                if s.preview.is_some() {
                    s.act(Command::NoteOn {
                        track,
                        pitch,
                        velocity: Some(0.78),
                    });
                }
            } else if d.phase == Phase::Up {
                s.key_up(pitch);
                s.cancel_preview();
                if !d.cancelled() {
                    tx.focus("sound-search", false);
                }
            }
        });
    let choose = action(format!("preset-{i}"), name, w - 42., 42.)
        .gap(5.)
        .px(4.)
        .child(
            col()
                .w(w - 73.)
                .gap(2.)
                .child(txt(name, 13., 620., if active { color } else { main() }).max_w(w - 73.))
                .child(label(type_label(p), 11., sub())),
        )
        .child(glyph(
            if active {
                &CHECK
            } else if add {
                &PLUS
            } else {
                &NEXT
            },
            13.,
            if active { color } else { dim() },
        ))
        .on_press(move |s: &mut Studio| s.choose_preset(i, add));
    row()
        .size(w, 45.)
        .gap(4.)
        .center_y()
        .child(listen)
        .child(choose)
}

pub(super) fn browser(s: &Studio, m: Modal, w: f32) -> El {
    let add = m == Modal::AddTrack || s.track().is_none();
    let state = &s.ui.dialog;
    let mut controls = line_of(w).child(option(
        "factory",
        "Studio",
        78.,
        !state.personal,
        accent(),
        |s| s.ui.dialog.personal = false,
    ));
    if add {
        controls = controls
            .child(
                titled("import-track", "Import", &OPEN, 100., main(), |s| {
                    s.open(Modal::Import)
                })
                .fill(raised()),
            )
            .child(el().grow(1.))
            .child(titled("idea-track", "Ideas", &MAGIC, 83., lilac(), |s| {
                s.open(Modal::Ideas)
            }));
    } else {
        controls = controls
            .child(option(
                "personal",
                "My sounds",
                102.,
                state.personal,
                accent(),
                |s| s.ui.dialog.personal = true,
            ))
            .child(el().grow(1.))
            .child(
                titled("store-current", "Save current", &SAVE, 128., main(), |s| {
                    s.open(Modal::SavePatch)
                })
                .fill(raised()),
            );
    }
    let mut content = body(w).child(controls);
    if state.personal && !add {
        let Some(track) = s.selection.track else {
            return content;
        };
        if s.catalog.patches.is_empty() {
            content = content.child(info(
                "Save a sound to bring it into another song, including its effects and samples.",
                w,
            ));
        }
        let query = state.input.text.trim().to_lowercase();
        let mut found = false;
        for (i, file) in s.catalog.patches.iter().enumerate() {
            let name = file.trim_end_matches(".cadence-patch").to_owned();
            if !contains_words(&name, &query) {
                continue;
            }
            found = true;
            let recall = name.clone();
            let compare = name.clone();
            content = content.child(
                line_of(w)
                    .child(command_row(
                        format!("my-sound-{i}"),
                        &name,
                        &SOUND,
                        main(),
                        w - 104.,
                        move |s| {
                            s.dismiss();
                            s.act(Command::RecallPatch {
                                track,
                                name: recall.clone(),
                                propose: false,
                            });
                        },
                    ))
                    .child(chip(
                        format!("compare-{i}"),
                        "Try A/B",
                        88.,
                        lilac().alpha(0.13),
                        lilac(),
                        move |s| {
                            s.dismiss();
                            s.act(Command::RecallPatch {
                                track,
                                name: compare.clone(),
                                propose: true,
                            });
                        },
                    )),
            );
        }
        if !found && !s.catalog.patches.is_empty() {
            content = content.child(info("No saved sounds match. Try a shorter name.", w));
        }
        return content.child(copy_path("sound-path", root(s).join("patches"), w));
    }
    let mut filters = row()
        .w(w)
        .gap(5.)
        .flex_wrap()
        .child(filter(s, Family::All))
        .child(filter(s, Family::Grid));
    for &kind in Instrument::ALL {
        if !presets().iter().any(|(_, p)| p.instrument == kind) {
            continue;
        }
        filters = filters.child(filter(s, Family::Voice(kind)));
    }
    let filtered = matching(state);
    if filtered.is_empty() {
        return content
            .child(filters)
            .child(info("No matching sounds. Try All or a shorter name.", w));
    }
    let hint = if let Some(reason) = quiet_reason(s, add) {
        txt(reason, 12.5, 550., accent()).w(w).wrap()
    } else {
        info(
            if filtered.len() == 1 && add {
                "Hold the icon to listen. Press Enter to add this track."
            } else if filtered.len() == 1 {
                "Hold the icon to listen. Press Enter to use this sound."
            } else if add {
                "Hold an icon to listen. Pick a sound to add a track with an empty four-bar clip."
            } else {
                "Hold an icon to listen. Pick a sound to use it on this track."
            },
            w,
        )
    };
    content = content.child(filters).child(hint);
    let mut list = col().gap(3.);
    let columns = if w < 520. { 2 } else { 3 };
    let width = (w - 10. * (columns - 1) as f32) / columns as f32;
    for chunk in filtered.chunks(columns) {
        let mut line = row().gap(10.).h(45.);
        for &i in chunk {
            line = line.child(preset(s, i, width, add));
        }
        list = list.child(line);
    }
    content.child(list)
}
