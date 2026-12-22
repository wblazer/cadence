use super::{Studio, controls::clip_move, style::note_count};
use anyhow::{Context, Result, ensure};
use cadence_core::*;
use rune::{Key, KeyEvent};
use std::{collections::HashSet, sync::Arc};

pub(crate) enum Copied {
    Notes(Vec<NoteInput>),
    Phrase(super::phrases::Clipboard),
    Clip {
        clip: Clip,
        sample: Option<Arc<Sample>>,
        seconds: f64,
    },
}

pub fn key(s: &mut Studio, k: &KeyEvent) -> bool {
    if s.selection.panel != Panel::Notes
        || s.ui.modal.is_some()
        || s.recording.is_some()
        || s.input.take.is_some()
        || s.preview.is_some()
        || s.ui.piano_drag.is_some()
        || s.ui.arrange_drag.is_some()
    {
        return false;
    }
    if k.key == Key::Command('a') && !k.mods.shift {
        let Some(clip) = s.clip() else { return false };
        if clip.audio.is_some() {
            s.ui.clip_focus = true;
        } else {
            s.selection.notes = clip.notes.iter().map(|n| n.id).collect();
            s.ui.clip_focus = false;
            s.message(format!("{} selected", note_count(s.selection.notes.len())));
        }
        return true;
    }
    let editing = !s.using_steps() || s.ui.clip_focus;
    let result = match k.key {
        Key::Escape if !s.selection.notes.is_empty() || s.ui.clip_focus => {
            s.selection.notes.clear();
            s.ui.clip_focus = false;
            Ok(())
        }
        Key::Command('c') => copy(s, false),
        Key::Command('x') => copy(s, true),
        Key::Command('v') => paste(s),
        Key::Command('l') => {
            s.loop_clip();
            Ok(())
        }
        Key::Command('b') => {
            s.split_clip();
            Ok(())
        }
        Key::Backspace | Key::Delete if editing => remove(s, false),
        Key::Left | Key::Right | Key::Up | Key::Down if editing && !k.mods.ctrl && !k.mods.cmd => {
            let direction = if matches!(k.key, Key::Left | Key::Down) {
                -1
            } else {
                1
            };
            if matches!(k.key, Key::Left | Key::Right) {
                let amount = if k.mods.alt {
                    s.ui.grid / 8.
                } else {
                    s.ui.grid
                };
                horizontal(s, amount * f64::from(direction), k.mods.shift)
            } else {
                vertical(s, direction, k.mods.shift)
            }
        }
        _ => return false,
    };
    if let Err(e) = result {
        s.error(format!("{e:#}"));
    }
    true
}

fn copy(s: &mut Studio, cut: bool) -> Result<()> {
    let clip = s.clip().context("Choose a clip first")?;
    let (copied, what) = if s.ui.clip_focus || s.selection.notes.is_empty() {
        ensure!(
            !cut || s.ui.clip_focus,
            "Select a clip or some notes to cut"
        );
        let sample = clip
            .audio
            .and_then(|a| s.project().sample(a.source))
            .cloned();
        (
            Copied::Clip {
                clip: clip.clone(),
                sample,
                seconds: s.project().duration(clip.start, clip.length),
            },
            "clip".to_string(),
        )
    } else {
        let selected: HashSet<_> = s.selection.notes.iter().copied().collect();
        let mut notes: Vec<NoteInput> = clip
            .notes
            .iter()
            .filter(|n| selected.contains(&n.id))
            .copied()
            .map(Into::into)
            .collect();
        let start = notes
            .iter()
            .map(|n| n.start)
            .reduce(f64::min)
            .context("Select some notes first")?;
        for note in &mut notes {
            note.id = 0;
            note.start -= start;
        }
        let label = note_count(notes.len());
        (Copied::Notes(notes), label)
    };
    if cut {
        remove(s, true)?;
    }
    s.clipboard = Some(copied);
    let verb = if cut { "Cut" } else { "Copied" };
    s.message(format!("{verb} {what} · Ctrl V pastes at the playhead"));
    Ok(())
}

fn remove(s: &mut Studio, cut: bool) -> Result<()> {
    let clip = s.selection.clip.context("Choose a clip first")?;
    let (target, edit) = if s.ui.clip_focus {
        ("clip", Edit::RemoveClip { clip })
    } else {
        ensure!(
            !s.selection.notes.is_empty(),
            "Select notes or click a clip first"
        );
        (
            "notes",
            Edit::RemoveNotes {
                clip,
                notes: s.selection.notes.clone(),
            },
        )
    };
    let verb = if cut { "Cut" } else { "Delete" };
    let change = s.session.stage(&[edit], &[])?;
    s.session
        .commit(&format!("{verb} {target}"), Author::You, change.project)?;
    s.ui.clip_focus = false;
    s.changed();
    Ok(())
}

fn paste(s: &mut Studio) -> Result<()> {
    let at = s.status.beat;
    match s
        .clipboard
        .as_ref()
        .context("Copy notes or a clip in Cadence first")?
    {
        Copied::Notes(copy) => {
            let clip = s.clip().context("Choose a MIDI clip to paste into")?;
            ensure!(clip.audio.is_none(), "Choose a MIDI clip to paste notes");
            let start = (at - clip.start).max(0.);
            let mut notes = copy.clone();
            let mut end = 0f64;
            for n in &mut notes {
                n.start += start;
                end = end.max(n.start + n.length);
            }
            let mut edits = Vec::new();
            if end > clip.length {
                edits.push(clip_move(clip.id, None, None, Some((end / 4.).ceil() * 4.)));
            }
            edits.push(Edit::AddNotes {
                clip: clip.id,
                notes,
            });
            s.edit("Paste notes", edits);
            s.ui.clip_focus = false;
            reveal_notes(s);
        }
        Copied::Phrase(_) => s.paste_phrase()?,
        Copied::Clip {
            clip,
            sample,
            seconds,
        } => {
            let track = s.selection.track.context("Select a destination track")?;
            let mut project = (**s.session.project()).clone();
            let mut next = s.session.next_id().max(project.next_id());
            let mut clip = clip.clone();
            clip.id = next;
            clip.start = at;
            for note in &mut clip.notes {
                next += 1;
                note.id = next;
            }
            if let Some(a) = &mut clip.audio {
                let sample = sample.as_ref().context("The source audio is unavailable")?;
                clip.length = project.beat_span(at, *seconds);
                a.source = if let Some(media) = project
                    .media
                    .iter()
                    .find(|m| Arc::ptr_eq(&m.sample, sample))
                {
                    media.id
                } else {
                    let id = next + 1;
                    project.media.push(Media {
                        id,
                        sample: sample.clone(),
                    });
                    id
                };
            }
            let id = clip.id;
            project.extend_to(clip.start + clip.length);
            let target = project.track_mut(track)?;
            target.clips.push(clip);
            target
                .clips
                .sort_by(|a, b| a.start.total_cmp(&b.start).then(a.id.cmp(&b.id)));
            project.reconcile_sources(s.session.project());
            s.session
                .commit("Paste clip", Author::You, Arc::new(project))?;
            s.select(Some(track), Some(id), Some(vec![]), None)?;
            s.ui.clip_focus = true;
            s.changed();
        }
    }
    Ok(())
}

fn horizontal(s: &mut Studio, delta: f64, resize: bool) -> Result<()> {
    if !s.ui.clip_focus && s.selection.notes.is_empty() {
        let beat = if resize {
            let p = s.timeline();
            let bar = p.measure(s.status.beat);
            if bar.index == 0 && delta < 0. {
                0.
            } else {
                let index = bar.index.saturating_add_signed(delta.signum() as isize);
                (p.bar_start(index) + s.status.beat - bar.start).min(p.bar_start(index + 1))
            }
        } else {
            s.status.beat + delta
        };
        s.act(Command::Seek {
            beat: beat.clamp(0., s.timeline().length),
        });
        return Ok(());
    }
    let clip = s.clip().context("Choose a clip first")?;
    if s.ui.clip_focus {
        let id = clip.id;
        let edit = if resize {
            clip_move(id, None, None, Some((clip.length + delta).max(MIN_BEAT)))
        } else {
            clip_move(id, None, Some((clip.start + delta).max(0.)), None)
        };
        s.edit(
            if resize { "Resize clip" } else { "Nudge clip" },
            vec![edit],
        );
        if let Some(c) = s.clip()
            && (c.start >= s.ui.start + s.ui.beats || c.start + c.length <= s.ui.start)
        {
            s.ui.focus_clip(s.session.project(), &s.selection);
        }
        return Ok(());
    }
    let ids: HashSet<_> = s.selection.notes.iter().copied().collect();
    let (edit, _, _) = super::piano::shifted(clip, &ids, delta, 0, resize, false);
    let label = if resize {
        "Resize notes"
    } else {
        "Nudge notes"
    };
    let change = s.session.stage(&[edit], &[])?;
    if s.session.commit(label, Author::You, change.project)? {
        s.changed();
        reveal_notes(s);
    }
    Ok(())
}

fn vertical(s: &mut Studio, direction: i16, octave: bool) -> Result<()> {
    if s.ui.clip_focus {
        let clip = s
            .selection
            .clip
            .context("Click a clip in the arrangement first")?;
        let tracks = &s.project().tracks;
        let index = tracks
            .iter()
            .position(|t| Some(t.id) == s.selection.track)
            .context("Choose a track first")?;
        let Some(track) = index
            .checked_add_signed(-(direction as isize))
            .and_then(|i| tracks.get(i))
        else {
            return Ok(());
        };
        let dest = track.id;
        s.edit(
            "Move clip to track",
            vec![clip_move(clip, Some(dest), None, None)],
        );
        if s.project().clip(clip).is_some_and(|(t, _)| t.id == dest) {
            s.select(Some(dest), Some(clip), Some(vec![]), None)?;
            s.ui.focus_clip(s.session.project(), &s.selection);
            s.ui.clip_focus = true;
        }
    } else if !s.selection.notes.is_empty() {
        let revision = s.session.revision();
        s.transpose(direction * if octave { 12 } else { 1 });
        if revision != s.session.revision() {
            reveal_notes(s);
            if !s.status.playing
                && let Some(n) = selected_note(s)
            {
                s.audition(n.pitch);
            }
        }
    }
    Ok(())
}

fn selected_note(s: &Studio) -> Option<Note> {
    let id = *s.selection.notes.first()?;
    s.clip()?.notes.iter().find(|n| n.id == id).copied()
}

fn reveal_notes(s: &mut Studio) {
    if let Some(n) = selected_note(s) {
        let pitch = i32::from(n.pitch);
        if (s.ui.center_pitch - pitch).abs() > 5 {
            s.ui.center_pitch = pitch;
        }
        if n.start < s.ui.note_start || n.start >= s.ui.note_start + s.ui.note_beats {
            let last = s
                .clip()
                .map_or(0., |c| (c.length - s.ui.note_beats).max(0.));
            s.ui.note_start = ((n.start / 4.).floor() * 4.).clamp(0., last);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_more_notes_than_the_batch_limit_preserves_selection_and_ids() {
        let mut s = Studio::startup(true);
        let count = MAX_EDITS + 1;
        let notes = (0..=count)
            .map(|i| NoteInput {
                id: 0,
                start: i as f64 / 128.,
                length: 1. / 128.,
                pitch: 60,
                velocity: 0.8,
            })
            .collect();
        s.edit("Dense line", vec![Edit::AddNotes { clip: 2, notes }]);
        let first = s.clip().unwrap().notes[0];
        let last = *s.clip().unwrap().notes.last().unwrap();
        let mut selected = s.selection.notes.clone();
        assert_eq!(selected.pop(), Some(last.id));
        s.selection.notes = selected.clone();
        horizontal(&mut s, 0.25, false).unwrap();
        assert_eq!(s.selection.notes, selected);
        let current = s.clip().unwrap();
        assert_eq!(current.notes.len(), count + 1);
        assert_eq!(
            current.notes[0],
            Note {
                start: 0.25,
                ..first
            }
        );
        assert!(current.notes.contains(&last));
        s.act(Command::Undo);
        assert_eq!(s.clip().unwrap().notes[0], first);
    }
}
