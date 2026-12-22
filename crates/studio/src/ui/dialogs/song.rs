use super::*;
use rune::{Pixels, SvgRasterOptions, svg_rgba_with_options};
use std::sync::OnceLock;

impl Studio {
    pub(in crate::ui) fn suggested_name(&self) -> &str {
        self.saved
            .as_ref()
            .map(|file| file.name.as_str())
            .or(self.ui.dropped_name.as_deref())
            .unwrap_or(&self.project().name)
    }

    pub(in crate::ui) fn new_blank(&mut self) {
        self.ask_before(Destination::New);
    }

    pub(in crate::ui) fn request_close(&mut self, tx: &mut Tx) {
        if self.recording.is_some() {
            self.act(Command::Pause);
        }
        if self.recording.is_some() {
            return;
        }
        if !self.session.dirty() && self.session.variation().is_none() && self.busy == 0 {
            tx.close_window();
        } else {
            self.ask_before(Destination::Close);
        }
    }

    pub(in crate::ui) fn drop_file(&mut self, path: PathBuf) {
        if self.input.editor.is_some() {
            self.error("Finish the take editor before importing a file");
            return;
        }
        if self.ui.dialog.waiting.is_some() || self.input.take.is_some() {
            return;
        }
        let extension = path.extension().unwrap_or_default();
        if extension.eq_ignore_ascii_case("cadenza") {
            self.review_extension(path);
        } else if self.ui.modal == Some(Modal::Extensions) && self.extensions.draft.is_some() {
            self.error("Close the tool workshop before dropping another file");
        } else if cadence_clap::is_plugin(&path) {
            self.review_plugin(path);
        } else if extension.eq_ignore_ascii_case("cadence") {
            self.ask_before(Destination::Drop(path));
        } else if self.recording.is_some() || self.session.variation().is_some() {
            self.error("Finish recording and keep or discard the current take before importing");
        } else {
            self.go(Destination::Drop(path), None);
        }
    }

    fn ask_before(&mut self, dest: Destination) {
        if self.ui.dialog.waiting.is_some() {
            return;
        }
        if self.recording.is_some() {
            self.error("Finish recording first");
            return;
        }
        if self.session.dirty()
            || self.session.variation().is_some()
            || matches!(dest, Destination::Close)
        {
            self.ui.dialog.next = Some(dest);
            self.open(Modal::Unsaved);
        } else {
            self.go(dest, None);
        }
    }

    fn go(&mut self, dest: Destination, tx: Option<&mut Tx>) {
        self.dismiss();
        match dest {
            Destination::New => self.act(Command::New { name: None }),
            Destination::Song(name) => self.act(Command::Song { name }),
            Destination::File(name) => self.act(Command::Open { name }),
            Destination::Recover(slot) => self.act(Command::Recover { slot }),
            Destination::Drop(path) => self.schedule(
                Job::Drop {
                    path,
                    beat: self.status.beat,
                    next_id: self.session.next_id(),
                },
                Author::You,
                None,
            ),
            Destination::Close => {
                if let Some(tx) = tx {
                    tx.close_window();
                }
            }
        }
    }

    pub(in crate::ui) fn continue_after_save(&mut self, tx: &mut Tx) {
        let Some(revision) = self.ui.dialog.waiting else {
            return;
        };
        if self.busy != 0 {
            return;
        }
        self.ui.dialog.waiting = None;
        if self.session.revision() != revision
            || self.session.dirty()
            || self.session.variation().is_some()
        {
            if self.notice.as_ref().is_none_or(|(_, _, err)| !*err) {
                self.error("Song changed while saving. Review your changes first.");
            }
        } else if let Some(next) = self.ui.dialog.next.take() {
            self.go(next, Some(tx));
        } else {
            self.dismiss();
        }
    }

    pub(in crate::ui) fn save(&mut self) {
        if self.recording.is_some() || self.session.variation().is_some() {
            self.error("Finish recording and keep or discard the current take first");
            return;
        }
        if self.saved.is_some() {
            self.act(Command::Save {
                name: None,
                overwrite: true,
            });
            if self.ui.dialog.next.is_some() && self.busy > 0 {
                self.ui.dialog.waiting = Some(self.session.revision());
            }
        } else {
            self.open(Modal::Save);
        }
    }

    pub(super) fn write_named(&mut self, m: Modal, name: &str, overwrite: bool) {
        if self.ui.dialog.waiting.is_some() {
            return;
        }
        let format = self.ui.dialog.format;
        let (ext, names) = match m {
            Modal::Save => ("cadence", &self.catalog.projects),
            Modal::SavePatch => ("cadence-patch", &self.catalog.patches),
            Modal::Export => (format.extension(), &self.catalog.exports),
            _ => return,
        };
        let ext = format!(".{ext}");
        let stem = name.strip_suffix(&ext).unwrap_or(name);
        if stem.is_empty()
            || stem.starts_with('.')
            || stem.ends_with('.')
            || stem.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        {
            self.error("Use a simple name without a path.");
            return;
        }
        let file = format!("{stem}{ext}");
        if !overwrite && names.contains(&file) {
            self.ui.dialog.replace = Some((m, file));
            self.ui.modal = Some(Modal::Replace);
            return;
        }
        if m != Modal::Export && (self.session.variation().is_some() || self.recording.is_some()) {
            self.error("Finish recording and keep or discard the current take first");
            return;
        }
        let name = stem.to_owned();
        let cmd = match m {
            Modal::Save => {
                if self.project().name != name && self.suggested_name() != name {
                    self.edit("Rename song", vec![Edit::Rename { name: name.clone() }]);
                    if self.project().name != name {
                        return;
                    }
                }
                Command::Save {
                    name: Some(name),
                    overwrite,
                }
            }
            Modal::SavePatch => {
                let Some(track) = self.selection.track else {
                    self.error("Choose a track first");
                    return;
                };
                Command::SavePatch {
                    track,
                    name,
                    overwrite,
                }
            }
            Modal::Export => Command::Export {
                name: Some(name),
                format,
                sample_rate: Some(self.ui.dialog.rate),
                overwrite,
            },
            _ => return,
        };
        let before = self.busy;
        self.act(cmd);
        if self.busy == before {
            return;
        }
        if m == Modal::Save && self.ui.dialog.next.is_some() {
            self.ui.modal = Some(Modal::Unsaved);
            self.ui.dialog.waiting = Some(self.session.revision());
        } else {
            self.dismiss();
        }
    }
}

fn album(i: usize, size: f32) -> El {
    static COVERS: OnceLock<[Pixels; 5]> = OnceLock::new();
    let covers = COVERS.get_or_init(|| {
        let svg: [&[u8]; 4] = [
            include_bytes!("../../../assets/covers/apricot-radio.svg"),
            include_bytes!("../../../assets/covers/porch-swing.svg"),
            include_bytes!("../../../assets/covers/switchyard.svg"),
            include_bytes!("../../../assets/covers/moth-atlas.svg"),
        ];
        let [a, b, c, d] = svg.map(|bytes| {
            let (w, h, pixels) = svg_rgba_with_options(bytes, &SvgRasterOptions::new(138))
                .expect("Embedded song cover");
            Pixels::from_rgba(w, h, pixels)
        });
        let (w, h, pixels) =
            rune::image::png_rgba_bytes(include_bytes!("../../../assets/covers/six-forty-six.png"))
                .expect("Embedded song cover");
        [a, b, c, d, Pixels::from_rgba(w, h, pixels)]
    });
    let Some(cover) = covers.get(i) else {
        return panel(size, size, lilac().alpha(0.2))
            .radius(6.)
            .center()
            .child(glyph(&BRAND, size * 0.55, lilac()));
    };
    el().size(size, size)
        .clip_rounded(6.)
        .radius(6.)
        .pixels(cover)
}

pub(super) fn songbook(s: &Studio, w: f32) -> El {
    let narrow = w < 520.;
    let save = |s: &mut Studio| s.open(Modal::Save);
    let toolbar = line_of(w)
        .child(
            titled(
                "new-song",
                if narrow { "New" } else { "New blank" },
                &PLUS,
                if narrow { 70. } else { 110. },
                ink(),
                Studio::new_blank,
            )
            .fill(accent())
            .help("Start a blank song · Ctrl N"),
        )
        .child(
            titled("choose-import", "Import", &OPEN, 81., main(), |s| {
                s.open(Modal::Import)
            })
            .fill(raised())
            .help("Browse samples or import audio and MIDI"),
        )
        .child(
            titled("song-launch", "Clip launcher", &GRID, 122., mint(), |s| {
                s.dismiss();
                s.open_launcher();
            })
            .fill(mint().alpha(0.12))
            .help("Perform clips and scenes, then try the arrangement as B"),
        )
        .child(el().grow(1.))
        .child(tool("song-input", "Play & record", &KEYS, main(), |s| {
            s.open(Modal::Input)
        }))
        .child(tool("song-options", "Song settings", &TUNE, main(), |s| {
            s.open(Modal::SongSettings)
        }))
        .child(if narrow {
            tool("save-as", "Save as", &SAVE, main(), save)
        } else {
            titled("save-as", "Save as", &SAVE, 98., main(), save).fill(raised())
        });
    let mut content = body(w)
        .child(toolbar)
        .child(divider(w))
        .child(heading("From the studio"));
    let compact = s.ui.live.layout.get().h < 620.;
    let width = if compact { (w - 4.) / 2. } else { w };
    let mut list = row().w(w).gap(4.).flex_wrap();
    for (i, p) in songs().iter().enumerate() {
        let name = p.name.clone();
        let bars = p.bars_until(p.length);
        let label = if compact {
            format!("{:.0} BPM  ·  {bars} bars", p.bpm)
        } else {
            format!(
                "{:.0} BPM   ·   {} tracks   ·   {bars} bars",
                p.bpm,
                p.tracks.len()
            )
        };
        let seconds = p.seconds_at(p.length).round() as usize;
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        let mut song = action(
            format!("song-{i}"),
            &name,
            width,
            if compact { 53. } else { 59. },
        )
        .px(if compact { 6. } else { 8. })
        .gap(if compact { 8. } else { 14. })
        .child(album(i, if compact { 39. } else { 46. }))
        .child(
            col()
                .gap(4.)
                .w(if compact { width - 95. } else { 215. })
                .child(txt(&name, if compact { 13.5 } else { 15. }, 660., main()))
                .child(txt(label, if compact { 11. } else { 12. }, 500., sub())),
        )
        .child(el().grow(1.));
        if !compact {
            if i == 4 {
                song = song.child(glyph(&AGENT, 15., lilac()));
                if width > 520. {
                    song = song.child(txt("Agent original", 11., 600., lilac()));
                }
            }
            song = song
                .child(txt(time, 12., 540., sub()))
                .child(glyph(&NEXT, 17., dim()));
        } else if i == 4 {
            song = song.child(glyph(&AGENT, 15., lilac()));
        }
        list = list.child(
            song.on_press(move |s: &mut Studio| s.ask_before(Destination::Song(name.clone()))),
        );
    }
    if s.ui.live.layout.get().h < 480. && s.catalog.projects.is_empty() && !s.catalog.recovery {
        return content.child(list).child(divider(w)).child(info(
            "Saved songs appear here. You can also drop a .cadence file.",
            w,
        ));
    }
    content = content
        .child(list)
        .child(divider(w))
        .child(heading("Your songs"));
    let mut files = col().gap(2.);
    for recovery in &s.catalog.recovery_slots {
        let slot = recovery.slot;
        let title = recovery
            .name
            .as_deref()
            .map(|name| format!(" · {name}"))
            .unwrap_or_default();
        let label = if s.catalog.recovery_slots.len() == 1 {
            format!("Recover last session{title}")
        } else {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            let mins = (now.as_millis() as u64).saturating_sub(recovery.modified) / 60_000;
            let ago = match mins {
                0 => "just now".to_owned(),
                1..60 => format!("{mins} min ago"),
                60..1440 => format!("{} h ago", mins / 60),
                _ => format!("{} d ago", mins / 1440),
            };
            format!("Recover {slot}{title} · {ago}")
        };
        files = files.child(command_row(
            format!("recover-{slot}"),
            &label,
            &HISTORY,
            accent(),
            w,
            move |s| s.ask_before(Destination::Recover(slot)),
        ));
    }
    for (i, name) in s.catalog.projects.iter().enumerate() {
        let target = name.clone();
        files = files.child(command_row(
            format!("open-{i}"),
            name.trim_end_matches(".cadence"),
            &OPEN,
            main(),
            w,
            move |s| s.ask_before(Destination::File(target.clone())),
        ));
    }
    if s.catalog.projects.is_empty() && !s.catalog.recovery {
        files = files.child(info(
            "Your saved songs will appear here. You can also drop a .cadence file on the window.",
            w,
        ));
    }
    content
        .child(files)
        .child(copy_path("project-path", root(s).join("projects"), w))
}

pub(super) fn imports(s: &Studio, w: f32) -> El {
    let mut content = body(w);
    let missing: Vec<_> = s.project().sources().filter(|s| s.missing()).collect();
    if !missing.is_empty() {
        let folder = s
            .saved
            .as_ref()
            .map_or("The song’s .media folder".to_owned(), |saved| {
                format!("{}.cadence.media", saved.name)
            });
        content=content.child(txt(format!("{} missing or damaged",missing.len()),14.,660.,red()))
            .child(info("Drop the original audio or choose it below. Only an exact audio match reconnects the clips. Save As to collect a fresh copy.",w))
            .child(heading(folder).max_w(w));
        for source in missing {
            let disk = source.disk.as_ref().unwrap();
            content = content.child(
                col()
                    .w(w)
                    .gap(3.)
                    .px(10.)
                    .py(8.)
                    .fill(raised())
                    .radius(7.)
                    .child(
                        txt(
                            format!(
                                "{}  ·  {}  ·  {} Hz",
                                source.name,
                                clock((source.seconds() * 10.) as u64),
                                source.sample_rate
                            ),
                            12.5,
                            630.,
                            main(),
                        )
                        .max_w(w - 20.),
                    )
                    .child(txt(disk.filename(), 11.5, 490., sub()).max_w(w - 20.)),
            );
        }
    }
    content = content
        .child(copy_path("import-path", root(s).join("imports"), w))
        .child(
            line_of(w)
                .child(heading("Choose matching audio"))
                .child(el().grow(1.))
                .child(chip("refresh", "Refresh", 78., raised(), main(), |s| {
                    s.act(Command::Files)
                })),
        );
    for (i, name) in s.catalog.imports.iter().enumerate() {
        if name.rsplit_once('.').is_some_and(|(_, ext)| {
            ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi")
        }) {
            continue;
        }
        let target = name.clone();
        content = content.child(
            command_row(format!("import-{i}"), name, &SOUND, main(), w, move |s| {
                s.dismiss();
                s.act(Command::Import {
                    name: target.clone(),
                    sampler: false,
                    alongside: vec![],
                    track: None,
                    beat: Some(s.status.beat),
                });
            })
            .fill(raised()),
        );
    }
    if s.catalog.imports.is_empty() {
        content = content.child(info("No files in the import folder yet.", w));
    }
    content.child(chip(
        "import-back",
        "Songbook",
        100.,
        raised(),
        main(),
        |s| s.open(Modal::Songbook),
    ))
}

pub(super) fn save_form(s: &Studio, m: Modal, w: f32, short: bool) -> El {
    let (title, folder) = match m {
        Modal::Export => ("Export", "exports"),
        Modal::SavePatch => ("Save sound", "patches"),
        _ => ("Save song", "projects"),
    };
    let mut form = body(w).child(entry(s, w, "Name"));
    if m == Modal::Export {
        if short {
            form = form.gap(5.);
        }
        let project = s.session.project();
        let format = s.ui.dialog.format;
        let mut formats = line_of(w);
        for (kind, title) in [
            (Format::Wav, "WAV"),
            (Format::Flac, "FLAC"),
            (Format::Stems, "Stems ZIP"),
            (Format::Midi, "MIDI"),
        ] {
            formats = formats.child(option(
                kind.extension(),
                title,
                (w - 21.) / 4.,
                kind == format,
                accent(),
                move |s| s.ui.dialog.format = kind,
            ));
        }
        form = form.child(formats);
        if format != Format::Midi {
            let rate = s.ui.dialog.rate;
            let frames = cadence_audio::export_frames(project, rate);
            let time = clock((frames * 10 + rate as u64 / 2) / rate as u64);
            let mut rates = line_of(w);
            for (rate, name) in [(44100, "44.1 kHz"), (48000, "48 kHz"), (96000, "96 kHz")] {
                rates = rates.child(option(
                    format!("rate-{rate}"),
                    name,
                    (w - 14.) / 3.,
                    s.ui.dialog.rate == rate,
                    accent(),
                    move |s| s.ui.dialog.rate = rate,
                ));
            }
            form = form.child(rates);
            if format == Format::Stems {
                let bytes = cadence_audio::stem_bytes_upper_bound(project, rate);
                let size = if bytes >= u32::MAX as u64 {
                    txt(
                        "Over the 4 GiB ZIP limit. Lower the rate or shorten the song.",
                        12.5,
                        620.,
                        red(),
                    )
                    .w(w)
                    .wrap()
                } else {
                    heading(format!(
                        "{time} with tails · Up to {} MiB · Separate 24-bit master",
                        bytes.div_ceil(1 << 20)
                    ))
                };
                let hint = if short {
                    "32-bit float tracks and FX · Import together at bar 1."
                } else {
                    "Stereo tracks and shared effects before mastering. Import all 32-bit float WAVs together at bar 1."
                };
                form = form.child(info(hint, w)).child(size);
            } else if format == Format::Flac {
                form = form.child(info(
                    format!("Full song · {time} with tails · Stereo 24-bit lossless"),
                    w,
                ));
            } else {
                form = form.child(info(
                    format!("Full song · {time} with tails · Stereo 24-bit PCM"),
                    w,
                ));
            }
        } else if !crate::midi::has_export_notes(project) {
            form = form.child(
                txt("This MIDI file will have no notes. Check mute and solo, or choose WAV for audio.", 12.5, 580., accent()).w(w).wrap(),
            );
        } else {
            form = form.child(info("MIDI notes follow mute and solo. Audio regions, sounds and effects stay in your Cadence song.", w));
        }
        if let Some(v) = s.session.variation() {
            let label = match v.side {
                Side::A => "Exporting A · Original song".into(),
                Side::B => format!("Exporting B · {}", v.entry.label),
            };
            form = form.child(heading(label).max_w(w));
        }
    } else if m == Modal::SavePatch {
        let disk = s
            .track()
            .and_then(|t| s.project().sampler(t))
            .is_some_and(|s| s.disk.is_some());
        form=form.child(info(if disk {"This sound streams audio. Keep the .cadence-patch file and its .media folder together."}else{"Saves the instrument, sample, modulation, inserts and sends. Notes, automation and channel balance stay in the song."},w));
    } else if s.project().sources().any(|sample| sample.missing()) {
        form = form.child(
            txt(
                "Some audio is offline. Open Import to relink the missing files before saving.",
                12.5,
                620.,
                red(),
            )
            .w(w)
            .wrap(),
        );
    } else if s.project().sources().any(|sample| sample.disk.is_some()) {
        let size: u64 = s
            .project()
            .sources()
            .filter_map(|s| s.disk.as_ref())
            .map(|d| d.bytes())
            .sum();
        form=form.child(heading(format!("Collected audio  ·  {} MiB",size.div_ceil(1<<20))))
            .child(info("Keep two items together when moving or sharing: the .cadence song and its matching .cadence.media folder. Save As collects a new copy.",w));
    } else {
        form = form.child(info(
            "A self-contained .cadence session, including samples and your sound settings.",
            w,
        ));
    }
    form.child(copy_path("save-dir", root(s).join(folder), w))
        .child(
            line_of(w)
                .child(el().grow(1.))
                .child(chip(
                    "cancel-save",
                    "Cancel",
                    84.,
                    clear(),
                    sub(),
                    Studio::dismiss,
                ))
                .child(primary("confirm-save", title, 120., Studio::submit_dialog)),
        )
}

pub(super) fn replace(s: &Studio, w: f32) -> El {
    let Some((m, name)) = s.ui.dialog.replace.clone() else {
        return el();
    };
    body(w)
        .child(info(
            format!("“{name}” already exists. Replacing it cannot be undone."),
            w,
        ))
        .child(
            line_of(w)
                .child(el().grow(1.))
                .child(chip(
                    "replace-back",
                    "Go back",
                    94.,
                    raised(),
                    main(),
                    move |s| s.ui.modal = Some(m),
                ))
                .child(primary("overwrite", "Replace", 108., move |s| {
                    s.write_named(m, &name, true)
                })),
        )
}

pub(super) fn unsaved(s: &Studio, w: f32) -> El {
    if s.ui.dialog.waiting.is_some() {
        return body(w).child(info("Saving your changes…", w));
    }
    let closing = matches!(s.ui.dialog.next, Some(Destination::Close));
    if let Some(v) = s.session.variation() {
        let action = if closing {
            "closing"
        } else {
            "switching songs"
        };
        return body(w)
            .child(info(
                format!(
                    "“{}” is take B. Keep it or discard it before {action}.",
                    v.entry.label
                ),
                w,
            ))
            .child(
                line_of(w)
                    .child(el().grow(1.))
                    .child(chip(
                        "cancel-unsaved",
                        "Cancel",
                        82.,
                        clear(),
                        sub(),
                        Studio::dismiss,
                    ))
                    .child(chip(
                        "discard-take",
                        "Discard B",
                        111.,
                        raised(),
                        main(),
                        |s| s.act(Command::Discard),
                    ))
                    .child(primary("keep-take", "Keep B", 109., |s| {
                        s.act(Command::Keep)
                    })),
            );
    }
    let dirty = s.session.dirty();
    let mut row = line_of(w).child(el().grow(1.)).child(chip(
        "cancel-unsaved",
        "Cancel",
        77.,
        clear(),
        sub(),
        Studio::dismiss,
    ));
    let saving = s.busy > 0 && closing;
    let prompt = if saving {
        "Please wait for file operations to finish.".into()
    } else if dirty {
        format!("Save your changes to “{}”?", s.project().name)
    } else if closing {
        "Close this Cadence window?".into()
    } else {
        "Ready to continue.".into()
    };
    if !saving {
        let label = if dirty {
            "Don’t save"
        } else if closing {
            "Close"
        } else {
            "Continue"
        };
        row = row.child(
            action("skip-save", label, 113., 33.)
                .fill(raised())
                .child(txt(label, 12.5, 600., main()))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(dest) = s.ui.dialog.next.take() {
                        s.go(dest, Some(tx));
                    }
                }),
        );
        if dirty {
            row = row.child(primary("save-before", "Save", 85., Studio::save));
        }
    }
    body(w).child(info(prompt, w)).child(row)
}
