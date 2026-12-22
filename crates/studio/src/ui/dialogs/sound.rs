use super::*;
use rune::Phase;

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
        let start = (s.status.beat / 4.).floor() * 4.;
        edits.push(Edit::AddClip {
            track: id,
            id: None,
            name: Some(name.clone()),
            start,
            length: 16.,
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
        if !self.status.playing {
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
            }
        });
    let choose = action(format!("preset-{i}"), name, w - 42., 42.)
        .gap(5.)
        .px(4.)
        .child(
            col()
                .w(w - 73.)
                .gap(2.)
                .child(txt(name, 13., 620., if active { color } else { main() }))
                .child(label(instrument.name(), 11., sub())),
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
        for (i, file) in s.catalog.patches.iter().enumerate() {
            let name = file.trim_end_matches(".cadence-patch").to_owned();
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
        return content.child(copy_path("sound-path", root(s).join("patches"), w));
    }
    let mut filters = row().w(w).gap(5.).flex_wrap().child(option(
        "family-all",
        "All",
        42.,
        state.family.is_none(),
        main(),
        |s| s.ui.dialog.family = None,
    ));
    for &kind in Instrument::ALL {
        if !presets().iter().any(|(_, p)| p.instrument == kind) {
            continue;
        }
        filters = filters.child(option(
            format!("family-{kind:?}"),
            kind.name(),
            21. + kind.name().len() as f32 * 7.,
            state.family == Some(kind),
            accent_for(s),
            move |s| s.ui.dialog.family = Some(kind),
        ));
    }
    content = content.child(filters).child(info(
        if add {
            "Hold an icon to listen. Pick a sound to add a track with an empty four-bar clip."
        } else {
            "Hold an icon to listen. Pick a sound to use it on this track."
        },
        w,
    ));
    let mut list = col().gap(3.);
    let columns = if w < 520. { 2 } else { 3 };
    let width = (w - 10. * (columns - 1) as f32) / columns as f32;
    let filtered: Vec<_> = presets()
        .iter()
        .enumerate()
        .filter(|(_, (_, p))| state.family.is_none_or(|kind| kind == p.instrument))
        .map(|(i, _)| i)
        .collect();
    for chunk in filtered.chunks(columns) {
        let mut line = row().gap(10.).h(45.);
        for &i in chunk {
            line = line.child(preset(s, i, width, add));
        }
        list = list.child(line);
    }
    content.child(list)
}
