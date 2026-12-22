use super::*;
use crate::ui::icons::*;
use rune::{El, Icon, col, el, row};

impl Studio {
    pub(crate) fn clip_actions(&mut self) {
        self.open(Modal::Phrases);
    }

    pub(in crate::ui) fn lane_menu(&mut self, hit: Option<u64>, row: usize) {
        if self.hand_editing() {
            return;
        }
        if let Some(id) = hit {
            if self.multiple_clips() && self.selection.clips.contains(&id) {
                self.clip_actions();
            } else {
                self.select_here(&[id], None);
                self.open(Modal::Clip);
            }
        } else {
            if let Some(t) = self.project().tracks.get(row) {
                self.select_lane(t.id, None);
            }
            self.clip_actions();
        }
    }
}

pub(in crate::ui) fn toolbar(s: &Studio, mut bar: El, x: f32, mut end: f32, y: f32) -> El {
    let preview = s.ui.arrange_drag.as_ref().and_then(Gesture::preview_ids);
    let selected = preview.unwrap_or(&s.selection.clips);
    let count = selected.len();
    let label = format!("{count} clip{}", if count == 1 { "" } else { "s" });
    let width = if count > 99 { 118. } else { 100. };
    let color = accent();
    end -= width;
    bar = bar.child(
        action(
            "phrase-actions",
            "Selection tools · Right-click selected clips",
            width,
            32.,
        )
        .gap(6.)
        .fill(color.alpha(0.14))
        .child(glyph(&FORM, 15., color))
        .child(txt(label, 12., 650., color))
        .child(glyph(&DOWN, 12., color))
        .on_press(Studio::clip_actions)
        .absolute(end, y),
    );
    let mute = s.will_mute();
    for (name, tip, icon, f) in [
        (
            "duplicate",
            "Duplicate · Ctrl D",
            &DUP,
            Studio::duplicate_phrase as fn(&mut Studio),
        ),
        (
            "split",
            "Split at playhead · Ctrl B",
            &CUT,
            Studio::split_phrase,
        ),
        (
            "mute",
            if mute { "Mute · M" } else { "Unmute · M" },
            if mute { &MUTE } else { &VOLUME },
            Studio::mute_phrase,
        ),
        (
            "loop",
            "Loop selection · Ctrl L",
            &REPEAT,
            Studio::loop_phrase,
        ),
    ] {
        if end - x < 38. {
            break;
        }
        end -= 36.;
        bar = bar.child(tool(format!("phrase-{name}"), tip, icon, main(), f).absolute(end, y));
    }
    if end - x > 91. {
        let name = if s.ui.phrases.free {
            "Free · N"
        } else {
            "Snap · N"
        };
        bar = bar.child(
            chip(
                "clip-snap",
                name,
                75.,
                raised(),
                color,
                Studio::toggle_clip_snap,
            )
            .help("Toggle clip snap · Hold Ctrl after starting a drag to bypass")
            .absolute(end - 83., y + 2.),
        );
        end -= 88.;
    }
    if end - x > 166.
        && let Ok(b) = Bounds::new(s.project(), &selected.iter().copied().collect::<Vec<_>>())
    {
        let text = format!(
            "{}  →  {}",
            s.project().stamp(b.start),
            s.project().stamp(b.end)
        );
        bar = bar.child(
            txt(text, 12., 560., sub())
                .max_w(end - x - 10.)
                .absolute(x + 6., y + 8.),
        );
    }
    bar
}

fn button(
    w: f32,
    key: &str,
    name: &str,
    hint: &str,
    icon: &'static Icon,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    let fg = if key == "delete" { red() } else { main() };
    action(
        format!("arrange-{key}"),
        &format!("{name}   {hint}"),
        w,
        34.,
    )
    .px(11.)
    .gap(8.)
    .fill(raised())
    .child(glyph(icon, 15., fg))
    .child(txt(name, 12.5, 600., fg))
    .child(el().grow(1.))
    .child(txt(hint, 11., 520., dim()))
    .on_press(move |s: &mut Studio| {
        s.dismiss();
        f(s);
    })
}

pub(in crate::ui) fn menu(s: &Studio, w: f32) -> El {
    let p = s.project();
    let ids = s.clip_ids();
    let half = (w - 8.) * 0.5;
    let pair = |a: El, b: El| row().w(w).gap(8.).child(a).child(b);
    let mut body = col().w(w).gap(8.);
    let hint = |text: &str| txt(text, 12., 470., sub()).w(w).wrap_anywhere();
    if let Ok(b) = Bounds::new(p, &ids) {
        let label = format!(
            "{} selected   ·   {}  →  {}",
            ids.len(),
            p.stamp(b.start),
            p.stamp(b.end)
        );
        let mute = s.will_mute();
        body = body
            .child(txt(label, 13., 650., accent()))
            .child(pair(
                button(
                    half,
                    "duplicate",
                    "Duplicate",
                    "Ctrl D",
                    &DUP,
                    Studio::duplicate_clip,
                ),
                button(
                    half,
                    "split",
                    "Split at playhead",
                    "Ctrl B",
                    &CUT,
                    Studio::split_clip,
                ),
            ))
            .child(pair(
                button(half, "copy", "Copy", "Ctrl C", &DUP, |s| {
                    if let Err(e) = s.copy_phrase(false) {
                        s.error(format!("{e:#}"))
                    }
                }),
                button(half, "cut", "Cut", "Ctrl X", &CUT, |s| {
                    if let Err(e) = s.copy_phrase(true) {
                        s.error(format!("{e:#}"))
                    }
                }),
            ))
            .child(pair(
                button(
                    half,
                    "mute",
                    if mute { "Mute" } else { "Unmute" },
                    "M",
                    if mute { &MUTE } else { &VOLUME },
                    Studio::mute_phrase,
                ),
                button(
                    half,
                    "loop",
                    "Loop selection",
                    "Ctrl L",
                    &REPEAT,
                    Studio::loop_clip,
                ),
            ))
            .child(pair(
                button(half, "anchor", "Edit anchor clip", "", &PENCIL, |s| {
                    s.selection.clips.clear();
                    s.open(Modal::Clip)
                }),
                button(half, "delete", "Delete", "Del", &TRASH, |s| {
                    s.run_phrase("Delete clips", ClipAction::Delete)
                }),
            ))
            .child(panel(w, 1., line()));
    }
    if matches!(s.clipboard, Some(Copied::Phrase(_))) {
        body = body.child(button(
            w,
            "paste",
            "Paste at playhead",
            "Ctrl V",
            &DUP,
            |s| {
                if let Err(e) = s.paste_phrase() {
                    s.error(format!("{e:#}"))
                }
            },
        ));
    }
    body = body
        .child(pair(
            button(half,"all","Select all clips","Ctrl A",&FORM,Studio::select_all_clips),
            button(half,"snap",if s.ui.phrases.free {"Enable snap"} else {"Use free timing"},"N",&ROLL,Studio::toggle_clip_snap)))
        .child(hint("Ctrl-click to toggle · Ctrl-drag a box · Shift-click for a range. Alt-drag to copy. Hold Ctrl after you start dragging to bypass snap."))
        .child(panel(w,1.,line()))
        .child(txt(format!("Loop   ·   {}  →  {}   ·   All tracks",p.stamp(p.loop_start),p.stamp(p.loop_end)),13.,630.,main()))
        .child(pair(
            button(half,"range","Select touching","",&FORM,Studio::select_loop_clips),
            button(half,"isolate","Isolate loop","",&CUT,Studio::isolate_loop)))
        .child(hint("Drag the ruler to set the range. Isolate cuts both edges and selects what’s inside. Clips move independently of track automation."));
    if p.conductor.is_empty() {
        body = body
            .child(pair(
                button(half,"repeat","Repeat time","B",&REPEAT,|s|s.ripple_loop(true)),
                button(half,"ripple","Remove time","B",&CUT,|s|s.ripple_loop(false))))
            .child(hint("Try a ripple edit in B, including automation. Keep to commit the new arrangement with a whole-song loop."));
    }
    body
}
