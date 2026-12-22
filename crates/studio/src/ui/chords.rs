use super::{Modal, icons::*, style::*};
use crate::studio::{Studio, presets};
use anyhow::{Result, ensure};
use cadence_core::{
    Command, Edit, Project,
    harmony::{self, Basis, Chord, Feel, Palette},
};
use rune::{Color, El, Key, KeyEvent, Live, Phase, Shape, canvas, col, el, row};
use std::{
    cell::Cell,
    collections::VecDeque,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

mod panel;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct State {
    draft: Option<Draft>,
    problem: Option<String>,
    sound: Option<Sound>,
    down: [bool; 8],
}

struct Draft {
    original: Weak<Project>,
    revision: u64,
    palette: Palette,
    degrees: Vec<u8>,
    cursor: usize,
    undo: VecDeque<(usize, u8)>,
    feel: Feel,
}

impl Draft {
    fn select(&mut self, degree: u8) -> usize {
        let i = self.cursor;
        if self.undo.len() == 64 {
            self.undo.pop_front();
        }
        self.undo.push_back((i, self.degrees[i]));
        self.degrees[i] = degree;
        self.cursor = (i + 1) % self.degrees.len();
        i
    }

    fn step(&self) -> f64 {
        self.palette.beats / self.degrees.len() as f64
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Press {
    Number(u8),
    Pointer,
    Tap,
}

enum Sound {
    Chord {
        track: u64,
        pitches: [u8; 3],
        degree: u8,
        press: Press,
    },
    Loop {
        beat: f64,
        playing: bool,
        follow: bool,
        needle: Live<[f32; 2]>,
        width: Cell<f32>,
    },
}

fn current(s: &Studio) -> Result<&Draft, &str> {
    if s.session.variation().is_some() {
        return Err("Keep or discard the current take before trying chords.");
    }
    if s.recording.is_some() || s.input.take.is_some() {
        return Err("Finish recording before trying chords.");
    }
    if s.preview.is_some() && s.ui.chords.sound.is_none() {
        return Err("Finish the current edit before trying chords.");
    }
    let state = &s.ui.chords;
    let d = state
        .draft
        .as_ref()
        .ok_or_else(|| state.problem.as_deref().unwrap_or("Choose a phrase first."))?;
    if s.ui.modal != Some(Modal::Chords)
        || d.revision != s.session.revision()
        || d.palette.clip != s.selection.clip
    {
        return Err("The song or selection changed. Refresh to use the new phrase.");
    }
    Ok(d)
}

pub(super) fn init(s: &mut Studio) {
    stop(s);
    if let Some(d) = &mut s.ui.chords.draft
        && d.original.ptr_eq(&Arc::downgrade(s.session.project()))
        && d.palette.clip == s.selection.clip
    {
        d.revision = s.session.revision();
        return;
    }
    reset(s);
}

fn reset(s: &mut Studio) {
    stop(s);
    s.ui.chords = State::default();
    let project = s.session.project();
    match harmony::palette(project, s.selection.clip, None) {
        Ok(palette) => {
            s.ui.chords.draft = Some(Draft {
                revision: s.session.revision(),
                original: Arc::downgrade(project),
                degrees: palette.suggested.clone(),
                palette,
                cursor: 0,
                undo: VecDeque::new(),
                feel: Feel::Hold,
            });
        }
        Err(e) => s.ui.chords.problem = Some(e.to_string()),
    }
}

fn end_sound(s: &mut Studio) {
    match s.ui.chords.sound.take() {
        Some(Sound::Chord { track, pitches, .. }) => {
            for pitch in pitches {
                s.release(track, pitch);
            }
            s.cancel_preview();
        }
        Some(Sound::Loop {
            beat,
            playing,
            follow,
            ..
        }) => {
            s.ui.follow = follow;
            let restore = s.status.playing && s.preview.is_some();
            if restore && !playing {
                s.stop(false);
            }
            s.cancel_preview();
            if restore {
                s.seek(beat);
            }
        }
        None => (),
    }
}

pub(super) fn stop(s: &mut Studio) {
    end_sound(s);
    s.ui.chords.down.fill(false);
}

pub(super) fn poll(s: &mut Studio) -> bool {
    let Some(sound) = &s.ui.chords.sound else {
        return false;
    };
    if let Ok(d) = current(s)
        && s.preview.is_some()
    {
        match sound {
            Sound::Chord { track, pitches, .. }
                if pitches.iter().any(|&p| s.held.contains_key(&(*track, p))) =>
            {
                return false;
            }
            Sound::Loop { needle, width, .. } if s.status.playing => {
                let t = (s.status.beat - d.palette.start) / d.palette.beats;
                needle.set([(t.clamp(0., 1.) as f32 * width.get()).round(), 0.]);
                return false;
            }
            _ => (),
        }
    }
    end_sound(s);
    true
}

fn looping(s: &Studio) -> bool {
    matches!(s.ui.chords.sound, Some(Sound::Loop { .. }))
}

fn install_loop(s: &mut Studio) -> Result<()> {
    let d = current(s).map_err(|msg| anyhow::anyhow!("{msg}"))?;
    let project = s.session.project();
    let take = harmony::plan(
        project,
        s.session.next_id(),
        d.palette.clip,
        Some(&d.palette.key),
        &d.degrees,
        d.feel,
    )?;
    let mut edits = take.edits;
    edits.push(Edit::Loop {
        start: Some(take.start),
        end: Some((take.start + take.beats).min(project.length)),
        enabled: Some(true),
    });
    let change = s.session.stage(&edits, presets())?;
    s.install_preview(change.project);
    Ok(())
}

fn toggle(s: &mut Studio) {
    let playing = looping(s);
    end_sound(s);
    if playing {
        return;
    }
    let Ok(d) = current(s) else { return };
    let start = d.palette.start;
    if let Err(e) = install_loop(s) {
        s.error(e.to_string());
        return;
    }
    s.ui.chords.sound = Some(Sound::Loop {
        beat: s.status.beat,
        playing: s.status.playing,
        follow: s.ui.follow,
        needle: Live::new([0.; 2]),
        width: Cell::new(0.),
    });
    s.ui.follow = false;
    s.seek(start);
    s.play();
}

fn replay(s: &mut Studio, slot: Option<usize>) {
    if !looping(s) {
        end_sound(s);
    } else if let Err(e) = install_loop(s) {
        end_sound(s);
        s.error(e.to_string());
    } else if let Some(i) = slot
        && let Ok(d) = current(s)
    {
        s.seek(d.palette.start + i as f64 * d.step());
    }
}

fn audition(s: &mut Studio, i: usize, press: Press) -> Result<()> {
    if looping(s) {
        replay(s, Some(i));
        return Ok(());
    }
    let d = current(s).map_err(|msg| anyhow::anyhow!("{msg}"))?;
    let degree = d.degrees[i];
    let pitches = d.palette.voicings(&d.degrees)?[i];
    let track = if let Some(Sound::Chord { track, pitches, .. }) = s.ui.chords.sound {
        for pitch in pitches {
            s.release(track, pitch);
        }
        track
    } else {
        let (track, edits) = harmony::instrument(s.session.project(), s.session.next_id())?;
        let change = s.session.stage(&edits, presets())?;
        s.install_preview(change.project);
        track
    };
    s.ui.chords.sound = Some(Sound::Chord {
        track,
        pitches,
        degree,
        press,
    });
    ensure!(
        s.held.len() <= 125,
        "Release a few keys before trying another chord"
    );
    for (pitch, velocity) in pitches.into_iter().zip([0.65, 0.52, 0.71]) {
        s.act(Command::Preview {
            track,
            pitch,
            velocity: Some(velocity),
            seconds: Some(if press == Press::Tap { 0.55 } else { 8. }),
        });
    }
    Ok(())
}

fn release(s: &mut Studio, press: Press, cancelled: bool) {
    let Some(Sound::Chord {
        track,
        pitches,
        press: active,
        ..
    }) = s.ui.chords.sound
    else {
        return;
    };
    if active != press {
        return;
    }
    if press == Press::Pointer && !cancelled {
        let now = Instant::now();
        let mut short = false;
        for pitch in pitches {
            if let Some(key) = s.held.get_mut(&(track, pitch)) {
                let end = key.down + Duration::from_millis(320);
                key.release = Some(end);
                short |= end > now;
            }
        }
        if short {
            return;
        }
    }
    end_sound(s);
}

fn play_slot(s: &mut Studio, i: usize, press: Press) {
    if let Err(e) = audition(s, i, press) {
        end_sound(s);
        s.error(e.to_string());
    }
}

fn pick(s: &mut Studio, degree: u8, press: Press) {
    if current(s).is_ok() {
        let i = s.ui.chords.draft.as_mut().unwrap().select(degree);
        play_slot(s, i, press);
    }
}

fn focus(s: &mut Studio, i: usize) {
    if current(s).is_ok_and(|d| i < d.degrees.len()) {
        s.ui.chords.draft.as_mut().unwrap().cursor = i;
        play_slot(s, i, Press::Tap);
    }
}

fn undo(s: &mut Studio) {
    if current(s).is_ok()
        && let Some(d) = &mut s.ui.chords.draft
        && let Some((i, degree)) = d.undo.pop_back()
    {
        d.degrees[i] = degree;
        focus(s, i);
    }
}

fn transpose(s: &mut Studio, delta: u8, minor: bool) {
    let Ok(d) = current(s) else { return };
    let name = harmony::key_name(d.palette.root + delta, minor);
    match harmony::palette(s.session.project(), d.palette.clip, Some(&name)) {
        Ok(palette) => {
            let d = s.ui.chords.draft.as_mut().unwrap();
            if d.undo.is_empty() && d.degrees == d.palette.suggested {
                d.degrees.clone_from(&palette.suggested);
            }
            d.palette = palette;
            replay(s, None);
        }
        Err(e) => s.error(e.to_string()),
    }
}

fn feel(s: &mut Studio, feel: Feel) {
    if current(s).is_ok() {
        s.ui.chords.draft.as_mut().unwrap().feel = feel;
        replay(s, None);
    }
}

fn propose(s: &mut Studio) {
    let Ok(d) = current(s) else { return };
    let command = Command::Chords {
        clip: d.palette.clip,
        key: Some(d.palette.key.clone()),
        degrees: d.degrees.clone(),
        feel: d.feel,
    };
    let listen = s.status.playing;
    stop(s);
    let return_to = s.status.beat;
    s.act(command);
    if s.session.variation().is_some() {
        s.dismiss();
        if listen {
            s.seek(return_to);
            s.act(Command::Cue { enabled: true });
        }
    }
}

pub(super) fn key(s: &mut Studio, event: &KeyEvent, down: bool) -> bool {
    if !down {
        let digit = match &event.key {
            Key::Command(c) => " 1234567".find(*c).or_else(|| " !@#$%^&".find(*c)),
            Key::Text(t) if t.len() == 1 => " 1234567".find(t).or_else(|| " !@#$%^&".find(t)),
            _ => None,
        };
        if let Some(i) = digit {
            s.ui.chords.down[i] = false;
            release(s, Press::Number(i as u8), false);
            return true;
        }
        return false;
    }
    match &event.key {
        Key::Escape => s.dismiss(),
        Key::Left | Key::Right => {
            if let Ok(d) = current(s) {
                let n = d.degrees.len();
                let delta = if event.key == Key::Left { n - 1 } else { 1 };
                focus(s, (d.cursor + delta) % n);
            }
        }
        Key::Backspace | Key::Command('z') => undo(s),
        Key::Text(t) if t.len() == 1 && !event.mods.cmd && !event.mods.ctrl && !event.mods.alt => {
            let Some(index) = " 1234567".find(t) else {
                return false;
            };
            if !s.ui.chords.down[index] {
                s.ui.chords.down[index] = true;
                if index == 0 {
                    toggle(s);
                } else {
                    pick(s, index as u8, Press::Number(index as u8));
                }
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn view(s: &Studio, w: f32) -> El {
    let problem = match current(s) {
        Ok(d) => return panel::palette(s, w, d),
        Err(problem) => problem,
    };
    let mut actions = row().gap(8.);
    if s.session.variation().is_none()
        && s.ui.chords.draft.as_ref().is_some_and(|d| {
            d.revision != s.session.revision() || d.palette.clip != s.selection.clip
        })
    {
        actions = actions.child(chip(
            "chords-refresh",
            "Refresh",
            86.,
            raised(),
            main(),
            reset,
        ));
    }
    col()
        .w(w)
        .gap(12.)
        .child(txt(problem, 13., 540., sub()).w(w).wrap())
        .child(actions.child(chip(
            "chords-close",
            "Back to song",
            110.,
            lilac(),
            ink(),
            Studio::dismiss,
        )))
}
