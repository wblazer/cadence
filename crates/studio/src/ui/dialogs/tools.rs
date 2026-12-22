use super::*;
use crate::ui::controls::{Control, knob};

fn rename(s: &Studio, w: f32) -> El {
    line_of(w).child(entry(s, w - 94., "Name")).child(primary(
        "rename",
        "Rename",
        87.,
        Studio::submit_dialog,
    ))
}

pub(super) fn settings(s: &Studio, w: f32) -> El {
    let p = s.project();
    let mut strip = line_of(w);
    for choice in [Control::Bpm, Control::Swing, Control::Master] {
        strip = strip.child(knob(
            s,
            &format!("settings-{choice:?}"),
            choice,
            accent(),
            54.,
            (w - 16.) / 3.,
            true,
        ));
    }
    let click = p.metronome;
    let bars = p.bars_until(p.length);
    let options = line_of(w)
        .child(option(
            "click-track",
            "Metronome",
            117.,
            click,
            accent(),
            move |s| s.edit("Metronome", vec![Edit::Metronome { enabled: !click }]),
        ))
        .child(el().grow(1.))
        .child(
            tool(
                "fewer-bars",
                "Shorten by four bars",
                &MINUS,
                main(),
                move |s| {
                    s.edit(
                        "Shorten song",
                        vec![Edit::Length {
                            beats: s.project().bar_start(bars.saturating_sub(4).max(1)),
                        }],
                    );
                },
            )
            .fill(raised()),
        )
        .child(txt(format!("{bars} bars"), 13., 620., main()))
        .child(
            tool("more-bars", "Add four bars", &PLUS, main(), move |s| {
                s.edit(
                    "Extend song",
                    vec![Edit::Length {
                        beats: s.project().bar_start(bars + 4),
                    }],
                );
            })
            .fill(raised()),
        );
    body(w)
        .child(rename(s, w))
        .child(divider(w))
        .child(strip)
        .child(options)
        .child(
            command_row(
                "settings-conductor",
                "Tempo & meter changes",
                &CLOCK,
                mint(),
                w,
                Studio::open_conductor,
            )
            .fill(raised()),
        )
        .child(info(
            "The tempo knob sets the opening BPM. Add changes to shape the rest of the song.",
            w,
        ))
        .child(divider(w))
        .child(
            line_of(w)
                .child(titled("agent-help", "Agent", &AGENT, 90., lilac(), |s| {
                    s.open(Modal::Agent)
                }))
                .child(titled(
                    "settings-help",
                    "Shortcuts",
                    &HELP,
                    111.,
                    sub(),
                    |s| s.open(Modal::Help),
                ))
                .child(el().grow(1.))
                .child(primary("done", "Done", 80., Studio::dismiss)),
        )
}

pub(super) fn track(s: &Studio, w: f32) -> El {
    let Some(t) = s.track() else {
        return info("Select a track first.", w);
    };
    let track = t.id;
    let index = s
        .project()
        .tracks
        .iter()
        .position(|x| x.id == track)
        .unwrap_or(0);
    let mut colors = row().w(w).justify_between();
    for i in 0..COLOR_COUNT {
        let mut swatch = action(format!("color-{i}"), "Change track color", 30., 30.)
            .radius(15.)
            .fill(lane(i))
            .on_press(move |s: &mut Studio| {
                s.edit(
                    "Track color",
                    vec![
                        Channel {
                            color: Some(i),
                            ..Default::default()
                        }
                        .edit(track),
                    ],
                );
            });
        if t.color == i {
            swatch = swatch.child(glyph(&CHECK, 17., ink()));
        }
        colors = colors.child(swatch);
    }
    let half = (w - 7.) * 0.5;
    let mut pos = line_of(w)
        .child(heading(format!(
            "Track {} of {}",
            index + 1,
            s.project().tracks.len()
        )))
        .child(el().grow(1.));
    if index > 0 {
        pos = pos.child(
            tool("move-up", "Move up", &UP, main(), move |s| {
                s.edit(
                    "Move track up",
                    vec![Edit::MoveTrack {
                        track,
                        index: index - 1,
                    }],
                )
            })
            .fill(raised()),
        );
    }
    if index + 1 < s.project().tracks.len() {
        pos = pos.child(
            tool("move-down", "Move down", &CHEVRON, main(), move |s| {
                s.edit(
                    "Move track down",
                    vec![Edit::MoveTrack {
                        track,
                        index: index + 1,
                    }],
                )
            })
            .fill(raised()),
        );
    }
    body(w)
        .child(rename(s, w))
        .child(colors)
        .child(divider(w))
        .child(pos)
        .child(
            command_row(
                "track-print",
                print::title(s),
                &SOUND,
                mint(),
                w,
                Studio::open_print,
            )
            .fill(mint().alpha(0.09)),
        )
        .child(
            command_row(
                "track-routing",
                "Routing · Bus, send & sidechain",
                &MOTION,
                main(),
                w,
                Studio::open_routing,
            )
            .fill(raised()),
        )
        .child(
            line_of(w)
                .child(
                    command_row("sound-library", "Choose sound", &SOUND, main(), half, |s| {
                        s.open(Modal::Presets)
                    })
                    .fill(raised()),
                )
                .child(
                    command_row("track-save", "Save sound", &SAVE, main(), half, |s| {
                        s.open(Modal::SavePatch)
                    })
                    .fill(raised()),
                ),
        )
        .child(
            line_of(w)
                .child(command_row(
                    "track-duplicate",
                    "Duplicate track",
                    &DUP,
                    main(),
                    half,
                    move |s| {
                        s.dismiss();
                        s.edit(
                            "Duplicate track",
                            vec![Edit::DuplicateTrack { track, id: None }],
                        );
                    },
                ))
                .child(command_row(
                    "track-delete",
                    "Remove track",
                    &TRASH,
                    red(),
                    half,
                    move |s| {
                        s.dismiss();
                        s.edit("Remove track", vec![Edit::RemoveTrack { track }]);
                    },
                )),
        )
}

impl Studio {
    pub(crate) fn transpose(&mut self, semitones: i16) {
        if let Some(clip) = self.selection.clip {
            self.edit(
                format!("Transpose {semitones:+} st"),
                vec![Edit::Transpose {
                    clip,
                    notes: self.target_notes(),
                    semitones,
                }],
            );
        }
    }

    pub(crate) fn split_clip(&mut self) {
        if self.multiple_clips() {
            self.split_phrase();
            return;
        }
        if let Some(clip) = self.selection.clip {
            let beat = if self.audio_clip() {
                self.status.beat
            } else {
                (self.status.beat / self.ui.grid).round() * self.ui.grid
            };
            self.edit(
                "Split clip",
                vec![Edit::Split {
                    clip,
                    beat,
                    id: None,
                }],
            );
            self.ui.clip_focus = self.selection.clip != Some(clip);
        }
    }
}

pub(super) fn clip(s: &Studio, w: f32) -> El {
    if s.multiple_clips() {
        return super::super::phrases::menu(s, w);
    }
    let Some(c) = s.clip() else {
        return info("Draw or select a clip to edit notes.", w);
    };
    let clip = c.id;
    let muted = c.muted;
    let half = (w - 7.) * 0.5;
    let mut content = body(w).child(rename(s, w)).child(
        command_row(
            "arrange-clips",
            "Arrange across tracks   ·   Ctrl-drag to select",
            &FORM,
            accent(),
            w,
            Studio::clip_actions,
        )
        .fill(raised()),
    );
    if c.audio.is_some() {
        content = content.child(
            command_row(
                "tools-takes",
                "Punch & comp takes",
                &MIC,
                mint(),
                w,
                Studio::open_takes,
            )
            .fill(raised()),
        );
    }
    if let Some(t) = s.track() {
        let layers: Vec<_> = t
            .clips
            .iter()
            .filter(|other| {
                c.start < other.start + other.length && other.start < c.start + c.length
            })
            .collect();
        if layers.len() > 1 {
            content = content.child(heading("Overlapping clips · choose a layer"));
            for (i, layer) in layers.into_iter().enumerate() {
                let id = layer.id;
                let kind = if layer.audio.is_some() {
                    format!("{:.2} s", s.project().duration(layer.start, layer.length))
                } else {
                    note_count(layer.notes.len())
                };
                let title = format!(
                    "{}   {}  ·  {}  ·  Bar {}",
                    i + 1,
                    layer.name,
                    kind,
                    s.project().measure(layer.start).index + 1
                );
                let on = id == clip;
                let color = lane(t.color);
                content = content.child(
                    action(format!("choose-layer-{id}"), &title, w, 30.)
                        .fill(if on { color.alpha(0.13) } else { raised() })
                        .child(txt(title, 12.5, 620., if on { color } else { main() }).w(w - 22.))
                        .on_press(move |s: &mut Studio| {
                            if !on && s.select(None, Some(id), None, Some(Panel::Notes)).is_ok() {
                                s.open(Modal::Clip);
                                s.ui.clip_focus = true;
                            }
                        }),
                );
            }
        }
    }
    content = content
        .child(
            line_of(w)
                .child(
                    command_row("tools-loop", "Loop this clip", &REPEAT, main(), half, |s| {
                        s.dismiss();
                        s.loop_clip();
                    })
                    .fill(raised()),
                )
                .child(
                    command_row(
                        "tools-duplicate",
                        "Duplicate clip",
                        &DUP,
                        main(),
                        half,
                        |s| {
                            s.dismiss();
                            s.duplicate_clip();
                        },
                    )
                    .fill(raised()),
                ),
        )
        .child(
            line_of(w)
                .child(command_row(
                    "tools-split",
                    "Split at cursor",
                    &CUT,
                    main(),
                    half,
                    |s| {
                        s.dismiss();
                        s.split_clip();
                    },
                ))
                .child(command_row(
                    "tools-mute",
                    if muted { "Unmute clip" } else { "Mute clip" },
                    if muted { &VOLUME } else { &MUTE },
                    main(),
                    half,
                    move |s| {
                        s.dismiss();
                        s.edit(
                            "Clip mute",
                            vec![Edit::Clip {
                                clip,
                                track: None,
                                name: None,
                                start: None,
                                length: None,
                                muted: Some(!muted),
                                audio: None,
                            }],
                        );
                    },
                )),
        )
        .child(divider(w));
    if let Some(a) = c.audio
        && let Some(sample) = s.project().sample(a.source)
    {
        content = content.child(
            command_row("tools-stretch", "Stretch & pitch", &FIT, mint(), w, |s| {
                s.open(Modal::Stretch)
            })
            .help("Fit to bars, pin attacks to the grid or change key without changing speed"),
        );
        content = content.child(
            line_of(w)
                .child(command_row(
                    "tools-melody",
                    "Melody to notes",
                    &NOTES,
                    lilac(),
                    half,
                    |s| s.open(Modal::Melody),
                ))
                .child(command_row(
                    "tools-blank-phrase",
                    "Add blank notes",
                    &KEYS,
                    main(),
                    half,
                    |s| {
                        s.dismiss();
                        super::super::audio::add_notes(s);
                    },
                )),
        );
        if let Some(t) = s.track().filter(|t| t.plays_samples()) {
            let track = t.id;
            let source = a.source;
            let name = s
                .project()
                .sampler(t)
                .map_or("No sample", |sample| &sample.name);
            let mut keys = line_of(w)
                .child(heading(format!("On keys · {name}")).max_w(half))
                .child(el().grow(1.));
            if t.key_source() != Some(source) {
                keys = keys.child(command_row("use-on-keys", "Use this on keys", &KEYS, accent_for(s), half, move |s| {
                    s.dismiss();
                    s.edit("Change keyboard sample", vec![Edit::Patch {
                        track,
                        patch: PatchUpdate {
                            sample_source: Some(source),
                            sample_start: Some(0.),
                            sample_end: Some(1.),
                            ..Default::default()
                        }
                    }]);
                }).help("Use the full recording for all sampler notes on this track · Trim it in Sound"));
            }
            content = content.child(keys);
        }
        content = content.child(info(
            format!(
                "{}  ·  {} Hz  ·  {:.2} s   /   Source {:.3} – {:.3} s",
                sample.name,
                sample.sample_rate,
                s.project().duration(c.start, c.length),
                a.offset,
                a.offset + s.project().duration(c.start, c.length) * a.speed
            ),
            w,
        ));
    } else {
        let note_info = if s.selection.notes.is_empty() {
            note_count(c.notes.len())
        } else {
            format!("{} selected", note_count(s.selection.notes.len()))
        };
        let mut shift = line_of(w).child(heading(note_info)).child(el().grow(1.));
        for st in [-12, -1, 1, 12] {
            shift = shift.child(chip(
                format!("shift-{st}"),
                &format!("{st:+}"),
                46.,
                raised(),
                main(),
                move |s| s.transpose(st),
            ));
        }
        content = content
            .child(shift)
            .child(
                line_of(w)
                    .child(command_row(
                        "tools-quantize",
                        "Quantize · Q",
                        &SCAN,
                        main(),
                        half,
                        |s| {
                            s.dismiss();
                            s.quantize();
                        },
                    ))
                    .child(command_row(
                        "tools-humanize",
                        "Humanize",
                        &MAGIC,
                        main(),
                        half,
                        move |s| {
                            let seed = s.session.revision();
                            s.dismiss();
                            s.edit(
                                "Humanize notes",
                                vec![Edit::Humanize {
                                    clip,
                                    notes: s.target_notes(),
                                    timing: 0.035,
                                    velocity: 0.065,
                                    seed: Some(seed),
                                }],
                            );
                        },
                    )),
            )
            .child(
                line_of(w)
                    .child(command_row(
                        "tools-reverse",
                        "Reverse notes",
                        &BACK,
                        main(),
                        half,
                        move |s| {
                            s.dismiss();
                            s.edit(
                                "Reverse notes",
                                vec![Edit::Reverse {
                                    clip,
                                    notes: s.target_notes(),
                                }],
                            );
                        },
                    ))
                    .child(command_row(
                        "tools-grid",
                        &format!("Snap · {}", grid_name(s.ui.grid)),
                        &ROLL,
                        main(),
                        half,
                        |s| s.open(Modal::Snap),
                    )),
            )
            .child(divider(w));
    }
    content = content.child(
        line_of(w)
            .child(command_row(
                "tools-delete",
                "Remove clip",
                &TRASH,
                red(),
                half,
                move |s| {
                    s.dismiss();
                    s.edit("Remove clip", vec![Edit::RemoveClip { clip }]);
                },
            ))
            .child(el().grow(1.))
            .child(titled(
                "tools-extensions",
                "Extensions",
                &GRID,
                119.,
                lilac(),
                Studio::open_extensions,
            ))
            .child(primary("tools-done", "Done", 87., Studio::dismiss)),
    );
    content
}

pub(super) fn snap(s: &Studio, w: f32) -> El {
    let mut content = body(w).child(info(
        "Applies to the piano roll, keyboard recording and quantizing.",
        w,
    ));
    for (division, title) in [(1., "Straight"), (2. / 3., "Triplet")] {
        let mut line = row().w(w).gap(6.).flex_wrap();
        let steps: &[u32] = if division == 1. {
            &[1, 2, 4, 8, 16, 32, 64]
        } else {
            &[2, 4, 8, 16, 32]
        };
        for &n in steps {
            let grid = 4. / f64::from(n) * division;
            line = line.child(option(
                format!("snap-{title}-{n}"),
                &grid_name(grid),
                if division == 1. { 53. } else { 70. },
                (s.ui.grid - grid).abs() < 1e-6,
                accent(),
                move |s| {
                    s.ui.grid = grid;
                    s.dismiss();
                },
            ));
        }
        content = content.child(heading(title)).child(line);
    }
    content
}
