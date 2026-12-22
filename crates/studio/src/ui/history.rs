use super::{Modal, controls::Control, icons::*, style::*};
use crate::Studio;
use cadence_core::*;
use rune::{El, ScrollSpec, col, el, row};
use std::collections::HashMap;

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let pending = s.session.variation().map(|v| &v.entry);
    let rows: Vec<_> = pending.into_iter().chain(s.session.history()).collect();
    let Some(current) = rows
        .iter()
        .find(|v| Some(v.revision) == s.ui.history_pick)
        .copied()
        .or_else(|| rows.first().copied())
    else {
        let name = if let Some(undo) = s.session.redoable() {
            format!("Redo · {}", undo.label)
        } else {
            "Your edits will appear here".into()
        };
        let mut empty = col()
            .size(w, h)
            .center()
            .gap(10.)
            .child(glyph(&HISTORY, 25., sub()))
            .child(txt(name, 16., 640., main()))
            .child(label(
                "Hand edits and agent changes share this timeline.",
                12.5,
                sub(),
            ));
        if s.session.redoable().is_some() {
            empty = empty.child(
                titled("restore-undone", "Redo", &REDO, 96., main(), |s| {
                    s.act(Command::Redo)
                })
                .fill(raised()),
            );
        } else {
            empty = empty.child(titled(
                "history-connect",
                "Connect an agent",
                &AGENT,
                170.,
                lilac(),
                |s| s.open(Modal::Agent),
            ));
        }
        return empty;
    };
    let rail = (w * 0.31).clamp(207., 404.);
    let mut list = col()
        .key("history-list")
        .size(rail, h)
        .padding(7.)
        .gap(3.)
        .scroll(ScrollSpec::default())
        .fill(surface());
    let pending_rev = pending.map(|e| e.revision);
    for (i, entry) in rows.iter().enumerate() {
        let preview = Some(entry.revision) == pending_rev;
        let agent = entry.author == Author::Agent;
        let color = if agent || preview { lilac() } else { accent() };
        let selected = entry.revision == current.revision;
        let rev = entry.revision;
        let mut by = if agent {
            "Agent".to_owned()
        } else {
            "You".to_owned()
        };
        if preview {
            by.push_str("  ·  A/B preview");
        } else if i == 0 {
            by.push_str("  ·  Latest");
        }
        let item = action(format!("change-{rev}"), &entry.label, rail - 20., 48.)
            .gap(10.)
            .px(8.)
            .fill(if selected {
                color.alpha(0.115)
            } else {
                clear()
            })
            .child(glyph(
                if agent {
                    &AGENT
                } else if preview {
                    &MAGIC
                } else {
                    &PENCIL
                },
                16.,
                color,
            ))
            .child(
                col()
                    .w(rail - 78.)
                    .gap(3.)
                    .child(txt(&entry.label, 13., 620., main()))
                    .child(label(by, 11., if selected { color } else { sub() })),
            )
            .child(glyph(&NEXT, 14., if selected { color } else { dim() }))
            .on_press(move |s: &mut Studio| s.ui.history_pick = Some(rev));
        list = list.child(item);
    }
    let main_width = w - rail - 32.;
    let mut details = col()
        .key(format!("history-detail-{}", current.revision))
        .size(w - rail, h)
        .scroll(ScrollSpec::default())
        .padding(14.)
        .gap(8.)
        .fill(base());
    let preview = Some(current.revision) == pending_rev;
    let mut head = row().w(main_width).center_y().gap(14.);
    if w >= 790. {
        head = head
            .child(txt(&current.label, 16., 670., main()).max_w(main_width - 222.))
            .child(el().grow(1.));
    }
    for (value, title) in [
        (current.clips_delta, "clips"),
        (current.notes_delta, "notes"),
    ] {
        if value != 0 {
            head = head.child(txt(
                format!("{value:+} {title}"),
                12.,
                610.,
                if value < 0 { red() } else { mint() },
            ));
        }
    }
    if preview {
        head = head.child(txt("Preview", 12., 640., lilac()));
    }
    details = details.child(head);
    if let Some((a, b)) = s.session.comparison(current.revision) {
        for line in project_diff(a, b) {
            details = details.child(summary(line, main_width));
        }
        for &id in &current.tracks {
            let (old, new) = (a.track(id), b.track(id));
            let Some(t) = new.or(old) else {
                continue;
            };
            let name = match (old, new) {
                (None, Some(_)) => format!("Added · {}", t.name),
                (Some(_), None) => format!("Removed · {}", t.name),
                _ => t.name.clone(),
            };
            let color = lane(t.color);
            let mut title = row()
                .w(main_width)
                .center_y()
                .gap(8.)
                .child(panel(7., 7., color).radius(4.))
                .child(txt(name, 13., 640., color).max_w(main_width - 100.))
                .child(el().grow(1.));
            if s.project().track(id).is_some() {
                title = title.child(
                    chip(
                        format!("history-open-{id}"),
                        "Show",
                        64.,
                        raised(),
                        sub(),
                        move |s| {
                            let _ = s.select(Some(id), None, None, Some(Panel::Notes));
                            s.ui.focus_clip(s.session.project(), &s.selection);
                        },
                    )
                    .h(23.),
                );
            }
            details = details.child(panel(main_width, 1., line())).child(title);
            for line in track_diff(a, b, old, new) {
                details = details.child(summary(line, main_width));
            }
        }
    }
    row().key("history").size(w, h).child(list).child(details)
}

fn summary(value: String, w: f32) -> El {
    txt(value, 12.5, 500., sub()).w(w - 6.).wrap()
}

fn inserts(list: &[Effect]) -> String {
    if list.is_empty() {
        return "Dry".into();
    }
    list.iter()
        .map(|e| {
            format!(
                "{} {}",
                e.kind.name(),
                if e.bypass {
                    "off".to_string()
                } else {
                    format!("{:.0}%", e.mix * 100.)
                }
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn project_diff(a: &Project, b: &Project) -> Vec<String> {
    let mut changes = vec![];
    if a.name != b.name {
        changes.push(format!("Song   {} → {}", a.name, b.name));
    }
    if a.length != b.length {
        changes.push(format!("Length   {:.2} → {:.2} beats", a.length, b.length));
    }
    if a.bpm != b.bpm {
        changes.push(format!("Tempo   {} → {} BPM", a.bpm, b.bpm));
    }
    if a.conductor.tempos() != b.conductor.tempos() {
        changes.push(format!(
            "Tempo map   {} changes",
            b.conductor.tempos().len()
        ));
    }
    if a.conductor.meters() != b.conductor.meters() {
        changes.push(format!(
            "Meter map   {} changes",
            b.conductor.meters().len()
        ));
    }
    if a.swing != b.swing {
        changes.push(format!(
            "Swing   {:.0}% → {:.0}%",
            a.swing * 100.,
            b.swing * 100.
        ));
    }
    if a.metronome != b.metronome {
        changes.push(format!(
            "Metronome   {}",
            if b.metronome { "on" } else { "off" }
        ));
    }
    if a.master != b.master {
        changes.push(format!(
            "Master   {} → {}",
            Control::Master.format(a.master),
            Control::Master.format(b.master)
        ));
    }
    if a.inserts != b.inserts {
        changes.push(format!(
            "Master inserts   {} → {}",
            inserts(&a.inserts),
            inserts(&b.inserts)
        ));
    }
    if a.looping != b.looping || a.loop_start != b.loop_start || a.loop_end != b.loop_end {
        changes.push(if b.looping {
            format!("Loop   {} – {}", b.stamp(b.loop_start), b.stamp(b.loop_end))
        } else {
            "Loop off".into()
        });
    }
    if a.tracks.len() == b.tracks.len() && a.tracks.iter().zip(&b.tracks).any(|(x, y)| x.id != y.id)
    {
        changes.push("Changed track order".into());
    }
    changes
}

fn track_diff(
    old_project: &Project,
    new_project: &Project,
    a: Option<&Track>,
    b: Option<&Track>,
) -> Vec<String> {
    let mut changes = vec![];
    let (Some(a), Some(b)) = (a, b) else {
        if let Some(t) = a.or(b) {
            let sources = t.clips.iter().filter(|c| c.audio.is_some()).count();
            let notes = t.clips.iter().map(|c| c.notes.len()).sum::<usize>();
            if sources > 0 {
                changes.push(format!(
                    "{}  ·  {sources} audio  ·  {notes} notes",
                    voice_name(t)
                ));
            } else {
                changes.push(format!(
                    "{}  ·  {} clips  ·  {notes} notes",
                    voice_name(t),
                    t.clips.len()
                ));
            }
        }
        return changes;
    };
    if a.name != b.name {
        changes.push(format!("Name   {} → {}", a.name, b.name));
    }
    if a.color != b.color {
        changes.push("Changed track color".into());
    }
    if a.muted != b.muted {
        changes.push(if b.muted { "Muted" } else { "Unmuted" }.into());
    }
    if a.solo != b.solo {
        changes.push(if b.solo { "Solo on" } else { "Solo off" }.into());
    }
    if a.routing.output != b.routing.output {
        let target = b
            .routing
            .output
            .map_or_else(|| "Master".into(), |id| format!("track ID {id}"));
        changes.push(format!("Output → {target}"));
    }
    if a.routing.sends != b.routing.sends {
        changes.push(format!(
            "Changed sends   ·   {} active",
            b.routing.sends.len()
        ));
    }
    if a.routing.duck != b.routing.duck {
        changes.push(b.routing.duck.map_or_else(
            || "Removed sidechain".into(),
            |d| {
                format!(
                    "Sidechain from ID {}   ·   {:.1} dB depth",
                    d.source, d.depth_db
                )
            },
        ));
    }
    if b.plays_samples() && a.key_source() != b.key_source() {
        changes.push("Changed keyboard sample".into());
    }
    if a.patch != b.patch {
        let prev = voice_name(a);
        let next = voice_name(b);
        if prev != next {
            changes.push(format!("Sound   {prev} → {next}"));
        }
        if a.patch.graph != b.patch.graph {
            changes.push("Changed instrument Grid".into());
        }
        if a.patch.fx_graph != b.patch.fx_graph || a.patch.fx_wet != b.patch.fx_wet {
            changes.push(b.patch.fx_graph.as_ref().map_or_else(
                || "Removed Grid effect".into(),
                |g| {
                    format!(
                        "Grid effect   {}  ·  {:.0}% wet",
                        g.name,
                        b.patch.fx_wet * 100.
                    )
                },
            ));
        }
        if a.patch.mods != b.patch.mods {
            changes.push(format!("Modulation   {} routes", b.patch.mods.len()));
        }
        if a.patch.layer != b.patch.layer {
            changes.push(format!(
                "Layer   {}",
                b.patch.layer.map_or("Off", Instrument::name)
            ));
        }
        if prev == next && changes.is_empty() {
            changes.push("Changed instrument settings".into());
        }
    }
    for &param in Param::ALL {
        let ctrl = Control::Track(a.id, param);
        if a.base(param) != b.base(param) {
            changes.push(format!(
                "{}   {} → {}",
                ctrl.name(),
                ctrl.format(a.base(param)),
                ctrl.format(b.base(param))
            ));
        }
        let line_a = a.automation.iter().find(|v| v.param == param);
        let line_b = b.automation.iter().find(|v| v.param == param);
        if line_a != line_b {
            changes.push(format!(
                "{} automation   {} points",
                ctrl.name(),
                line_b.map_or(0, |v| v.points.len())
            ));
        }
    }
    if a.inserts != b.inserts {
        let from = inserts(&a.inserts);
        let to = inserts(&b.inserts);
        if from == to {
            changes.push(format!("Adjusted effects  ·  {to}"));
        } else {
            changes.push(format!("Inserts   {from} → {to}"));
        }
    }
    let old: HashMap<_, _> = a.clips.iter().map(|c| (c.id, c)).collect();
    let new: HashMap<_, _> = b.clips.iter().map(|c| (c.id, c)).collect();
    let mut clips = vec![];
    for c in &b.clips {
        let Some(&before) = old.get(&c.id) else {
            let detail = if c.audio.is_some() {
                "Audio".into()
            } else {
                note_count(c.notes.len())
            };
            clips.push(format!(
                "Added “{}” at {}  ·  {detail}",
                c.name,
                new_project.stamp(c.start)
            ));
            continue;
        };
        if c == before {
            continue;
        }
        let explanation = if c.name != before.name {
            format!("Renamed from “{}”", before.name)
        } else if c.audio != before.audio
            && let Some(a) = c.audio
        {
            let old = before.audio.unwrap_or_default();
            let mut changes = vec![];
            if old.source != a.source {
                changes.push(format!("Source {}", a.source));
            }
            if old.offset != a.offset {
                changes.push(format!("In {:.3} s", a.offset));
            }
            if old.speed != a.speed {
                changes.push(format!("Speed {:.2}×", a.speed));
            }
            if old.reverse != a.reverse {
                changes.push(if a.reverse { "Reversed" } else { "Forward" }.into());
            }
            if old.gain != a.gain {
                changes.push(format!("Gain {:.0}%", a.gain * 100.));
            }
            if old.fade_in != a.fade_in || old.fade_in_range != a.fade_in_range {
                changes.push(format!("Fade in {:.3} s", a.fade_in));
            }
            if old.fade_out != a.fade_out || old.fade_out_range != a.fade_out_range {
                changes.push(format!("Fade out {:.3} s", a.fade_out));
            }
            changes.join("  ·  ")
        } else if c.start != before.start {
            format!(
                "{} → {}",
                old_project.stamp(before.start),
                new_project.stamp(c.start)
            )
        } else if c.length != before.length {
            format!("{:.2} → {:.2} beats", before.length, c.length)
        } else if c.muted != before.muted {
            if c.muted { "Muted" } else { "Unmuted" }.into()
        } else if c.notes.len() != before.notes.len() {
            format!("{} → {} notes", before.notes.len(), c.notes.len())
        } else {
            let delta = c
                .notes
                .iter()
                .zip(&before.notes)
                .filter(|(a, b)| a != b)
                .count();
            let transpose = c
                .notes
                .iter()
                .zip(&before.notes)
                .map(|(a, b)| i16::from(a.pitch) - i16::from(b.pitch));
            if let Some(st) = transpose.clone().next()
                && st != 0
                && transpose.clone().all(|p| p == st)
            {
                format!("Transposed {st:+} semitones")
            } else {
                format!("Edited {delta} notes")
            }
        };
        clips.push(format!("{}   ·   {explanation}", c.name));
    }
    for c in &a.clips {
        if !new.contains_key(&c.id) {
            clips.push(format!("Removed “{}”", c.name));
        }
    }
    let remaining = clips.len().saturating_sub(24);
    changes.extend(clips.into_iter().take(24));
    if remaining > 0 {
        changes.push(format!("And {remaining} more clips"));
    }
    changes
}
