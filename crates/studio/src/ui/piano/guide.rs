use super::*;
use rune::{col, row};

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Off,
    Highlight,
    Fold,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Guide {
    pub reference: Option<u64>,
    mode: Mode,
    root: u8,
    minor: bool,
    page: usize,
}

impl Guide {
    pub fn active(self) -> bool {
        self.mode != Mode::Off
    }
    pub fn name(self) -> Option<String> {
        (self.mode != Mode::Off).then(|| harmony::key_name(self.root, self.minor))
    }
    pub fn folded(self) -> bool {
        self.mode == Mode::Fold
    }
    pub fn degree(self, pitch: u8) -> Option<usize> {
        let intervals = if self.minor {
            [0, 2, 3, 5, 7, 8, 10]
        } else {
            [0, 2, 4, 5, 7, 9, 11]
        };
        (self.mode != Mode::Off)
            .then(|| {
                intervals
                    .iter()
                    .position(|p| *p == (pitch + 12 - self.root) % 12)
            })
            .flatten()
    }
    pub fn pitches(self, c: &Clip, kit: bool) -> Arc<[u8]> {
        let mut include = [false; 128];
        if kit {
            for p in [36, 37, 38, 39, 41, 42, 46, 49, 51, 70, 75] {
                include[p] = true;
            }
        } else {
            for p in 0..=127 {
                include[p as usize] = !self.folded() || self.degree(p).is_some();
            }
        }
        if kit || self.folded() {
            for n in &c.notes {
                include[n.pitch as usize] = true;
            }
        }
        (0..=127).rev().filter(|&p| include[p as usize]).collect()
    }
    pub fn ghosts<'a>(self, s: &'a Studio, clip: &'a Clip) -> impl Iterator<Item = Note> + 'a {
        self.reference
            .filter(|id| Some(*id) != s.selection.track)
            .and_then(|id| s.project().track(id))
            .into_iter()
            .flat_map(|t| &t.clips)
            .filter(move |c| overlaps(c, clip))
            .flat_map(move |c| {
                c.notes.iter().filter_map(move |n| {
                    let start = c.start - clip.start + n.start;
                    let end = (start + n.length).min(clip.length);
                    let start = start.max(0.);
                    (start < end).then_some(Note {
                        start,
                        length: end - start,
                        ..*n
                    })
                })
            })
    }
}

fn overlaps(a: &Clip, b: &Clip) -> bool {
    a.start < b.start + b.length && b.start < a.start + a.length && !a.notes.is_empty()
}

impl Studio {
    pub(crate) fn roll_guides(&mut self) {
        if self.clip().is_none() || self.audio_clip() || self.using_steps() {
            return;
        }
        if self.ui.roll.guide.mode == Mode::Off
            && let Ok(key) = harmony::palette(self.project(), self.selection.clip, None)
        {
            self.ui.roll.guide.root = key.root;
            self.ui.roll.guide.minor = key.minor;
        }
        self.open(Modal::Roll);
    }

    fn scale(&mut self, mode: Mode, root: u8, minor: bool) {
        let g = &mut self.ui.roll.guide;
        if mode == Mode::Fold || g.folded() {
            self.ui.roll.rows = None;
            self.ui.roll.restore = None;
        }
        g.mode = mode;
        g.root = root;
        g.minor = minor;
    }
}

pub(in crate::ui) fn guide_button(s: &Studio, width: f32) -> El {
    let guide = s.ui.roll.guide;
    let key = guide.name();
    let track = guide.reference.and_then(|id| s.project().track(id));
    let active = key.is_some() || track.is_some();
    let fg = if active { mint() } else { sub() };
    let help = track.map_or_else(
        || "Piano roll · Reference notes, scales & gestures".to_string(),
        |t| format!("Reference · {}  ·  Change guides", t.name),
    );
    let mut b = action("roll-guides", &help, width, 28.)
        .gap(6.)
        .fill(if active { mint().alpha(0.11) } else { raised() });
    if let Some(t) = track {
        b = b.child(panel(7., 7., lane(t.color)).radius(3.5));
    } else if width >= 80. {
        b = b.child(glyph(&KEYS, 15., fg));
    }
    let title = key.map_or_else(
        || "Guides".to_owned(),
        |key| {
            if width >= 88. {
                format!("Key  {key}")
            } else {
                key
            }
        },
    );
    b.child(txt(title, 12., 600., fg))
        .on_press(Studio::roll_guides)
}

fn switch(key: &str, name: &str, width: f32, on: bool, f: impl Fn(&mut Studio) + 'static) -> El {
    chip(
        key,
        name,
        width,
        if on { mint().alpha(0.15) } else { raised() },
        if on { mint() } else { main() },
        f,
    )
}

fn reference(s: &Studio, clip: &Clip, w: f32) -> El {
    let guide = s.ui.roll.guide;
    let mut list = col().gap(6.).w(w);
    let tracks: Vec<_> = s
        .project()
        .tracks
        .iter()
        .filter(|t| Some(t.id) != s.selection.track && t.clips.iter().any(|c| overlaps(c, clip)))
        .collect();
    if tracks.is_empty() && guide.reference.is_none() {
        return list.child(txt(
            "Reference · No other MIDI parts here yet",
            12.,
            520.,
            dim(),
        ));
    }
    let last = tracks.len().saturating_sub(1) / 6;
    let page = guide.page.min(last);
    let mut head = row()
        .w(w)
        .center_y()
        .gap(6.)
        .child(txt("Reference part", 13., 650., main()))
        .child(switch(
            "reference-off",
            "Off",
            49.,
            guide.reference.is_none(),
            |s| s.ui.roll.guide.reference = None,
        ))
        .child(el().grow(1.));
    if last > 0 {
        head = head
            .child(tool(
                "ref-prev",
                "Previous tracks",
                &BACK,
                sub(),
                move |s| s.ui.roll.guide.page = page.saturating_sub(1),
            ))
            .child(label(format!("{} / {}", page + 1, last + 1), 12., sub()))
            .child(tool("ref-next", "Next tracks", &NEXT, sub(), move |s| {
                s.ui.roll.guide.page = (page + 1).min(last)
            }));
    }
    list = list.child(head);
    let tw = (w - 12.) / 3.;
    for tracks in tracks[page * 6..].chunks(3).take(2) {
        let mut line = row().gap(6.);
        for t in tracks {
            let id = t.id;
            let selected = guide.reference == Some(id);
            let color = lane(t.color);
            line = line.child(
                action(format!("reference-{id}"), &t.name, tw, 29.)
                    .fill(if selected {
                        color.alpha(0.16)
                    } else {
                        raised()
                    })
                    .gap(7.)
                    .child(panel(7., 7., color).radius(4.))
                    .child(
                        txt(&t.name, 12., 560., if selected { color } else { main() })
                            .max_w(tw - 33.),
                    )
                    .on_press(move |s: &mut Studio| {
                        s.ui.roll.guide.reference = (!selected).then_some(id)
                    }),
            );
        }
        list = list.child(line);
    }
    list.child(
        label(
            "Ghost notes share song time. They never sound or take clicks.",
            12.,
            sub(),
        )
        .w(w)
        .wrap(),
    )
}

fn palette(s: &Studio, w: f32) -> El {
    let g = s.ui.roll.guide;
    let name = harmony::key_name(g.root, g.minor);
    let mut key = col().gap(7.).w(w);
    let mut line = row()
        .w(w)
        .center_y()
        .gap(5.)
        .child(txt(format!("Scale   {name}"), 13., 660., main()))
        .child(el().grow(1.));
    for (m, title, width) in [
        (Mode::Off, "Off", 49.),
        (Mode::Highlight, "Highlight", 82.),
        (Mode::Fold, "Fold", 54.),
    ] {
        line = line.child(switch(
            &format!("scale-{title}"),
            title,
            width,
            g.mode == m,
            move |s| s.scale(m, g.root, g.minor),
        ));
    }
    key = key.child(line);
    let mut roots = row().w(w).gap(3.);
    let active = if g.mode == Mode::Off {
        Mode::Highlight
    } else {
        g.mode
    };
    for i in 0..12 {
        roots = roots.child(switch(
            &format!("tonic-{i}"),
            &harmony::key_name(i, false),
            (w - 33.) / 12.,
            i == g.root,
            move |s| s.scale(active, i, g.minor),
        ));
    }
    key = key.child(roots);
    let mut triads = row().w(w).gap(4.);
    for (minor, title) in [(false, "Major"), (true, "Minor")] {
        triads = triads.child(switch(
            &format!("quality-{title}"),
            title,
            57.,
            minor == g.minor,
            move |s| s.scale(active, g.root, minor),
        ));
    }
    if let Ok(p) = harmony::palette(s.project(), s.selection.clip, Some(&name)) {
        for chord in p.chords {
            let pitches = chord.pitches;
            triads = triads.child(
                action(
                    format!("audition-{}", chord.degree),
                    &format!("Play {}", chord.name),
                    (w - 146.) / 7.,
                    28.,
                )
                .fill(lilac().alpha(0.09))
                .child(txt(chord.name, 11., 580., lilac()))
                .on_press(move |s: &mut Studio| {
                    for pitch in pitches {
                        s.audition(pitch)
                    }
                }),
            );
        }
    }
    key.child(triads).child(
        label(
            "Play a chord in violet. Fold keeps the scale plus pitches already used.",
            12.,
            sub(),
        )
        .w(w)
        .wrap(),
    )
}

pub(in crate::ui) fn guides(s: &Studio, w: f32) -> El {
    let Some(clip) = s.clip() else { return el() };
    let fit = if s.ui.roll.restore.is_some() {
        "Restore"
    } else {
        "Fit clip"
    };
    let follow = s.ui.roll.follow;
    let mut nav =
        row()
            .w(w)
            .center_y()
            .gap(6.)
            .child(chip("roll-fit", fit, 76., raised(), main(), |s| {
                s.fit_roll();
                s.dismiss()
            }));
    if !s.selection.notes.is_empty() {
        nav = nav.child(chip(
            "frame-notes",
            "Fit selection",
            102.,
            raised(),
            main(),
            |s| {
                s.focus_notes();
                s.dismiss()
            },
        ));
    }
    nav = nav
        .child(switch("roll-follow", "Follow", 68., follow, move |s| {
            s.ui.roll.follow = !follow
        }))
        .child(chip(
            "roll-snap",
            &format!("Snap  {}", grid_name(s.ui.grid)),
            96.,
            raised(),
            main(),
            |s| s.open(Modal::Snap),
        ))
        .child(el().grow(1.))
        .child(chip(
            "guides-done",
            "Done",
            65.,
            accent(),
            ink(),
            Studio::dismiss,
        ));
    let mut body = col()
        .w(w)
        .gap(13.)
        .child(nav)
        .child(panel(w, 1., line()))
        .child(reference(s, clip, w));
    if s.track()
        .is_some_and(|t| t.patch.instrument != Instrument::Kit || t.patch.graph.is_some())
    {
        body = body.child(panel(w, 1., line())).child(palette(s, w));
    }
    let mut tips = col().gap(5.).w(w);
    for (label, tip) in [
        (
            "Navigate",
            "Middle-drag to pan. Wheel over notes moves time if zoomed in; over keys, pitch. Ctrl + wheel or pinch zooms each.",
        ),
        (
            "Draw",
            "Drag to set length. Ctrl bypasses snap. Right-click erases.",
        ),
        (
            "Select",
            "Shift-click or Shift-drag a box. Add Alt to extend the box. Shift-click a key to select its row.",
        ),
        (
            "Edit",
            "Drag the right edge to resize. Alt-drag copies. Arrows move; Shift resizes or jumps octaves, Alt nudges finely.",
        ),
        (
            "Repeat",
            "Ctrl D duplicates. Click the ruler to cue, then Ctrl V to paste.",
        ),
        (
            "Velocity",
            "Drag a stem to adjust the group. Ctrl for fine, Alt to level. Shift-drag a ramp across selected notes or all. Click Vel for space.",
        ),
    ] {
        tips = tips.child(
            row()
                .gap(8.)
                .child(txt(label, 12., 640., main()).w(69.))
                .child(txt(tip, 12., 490., sub()).w(w - 77.).wrap()),
        );
    }
    body.child(panel(w, 1., line())).child(tips)
}
