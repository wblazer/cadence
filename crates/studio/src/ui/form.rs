use super::{Modal, icons::*, style::*};
use crate::studio::{Studio, presets};
use anyhow::{Result, ensure};
use cadence_core::{
    Command, Project,
    form::{self as score, Block, Chart, MAX_BLOCKS},
};
use rune::{Drag, El, Key, KeyEvent, Live, Phase, col, row};
use std::{
    cell::Cell,
    collections::VecDeque,
    sync::{Arc, Weak},
};

mod panel;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct State {
    draft: Option<Draft>,
    problem: Option<String>,
    playing: Option<Playback>,
    drag: Option<(usize, usize)>,
    space: bool,
}

struct Playback {
    beat: f64,
    follow: bool,
    was_playing: bool,
    cursor: Live<[f32; 2]>,
    strip: Cell<(usize, usize, f32)>,
    overview: Live<[f32; 2]>,
    width: Cell<f32>,
}

struct Draft {
    source: Weak<Project>,
    revision: u64,
    order: Order,
    undo: VecDeque<Order>,
    row: usize,
    left: Cell<usize>,
}

#[derive(Clone)]
struct Order {
    chart: Arc<Chart>,
    slots: Vec<Slot>,
    selected: usize,
}

#[derive(Clone, PartialEq)]
struct Slot {
    source: usize,
    name: String,
    mute: Vec<u64>,
}

impl Order {
    fn new(chart: Chart) -> Self {
        let arc = chart.start_with_suggestion;
        let mut order = Self {
            chart: Arc::new(chart),
            slots: vec![],
            selected: 0,
        };
        order.load(arc);
        order
    }

    fn load(&mut self, suggested: bool) {
        let chart = &self.chart;
        self.slots = if suggested {
            chart
                .suggested
                .iter()
                .zip(&chart.roles)
                .map(|(block, name)| Slot {
                    source: chart
                        .original
                        .iter()
                        .position(|b| b.start == block.start)
                        .unwrap(),
                    name: name.clone(),
                    mute: block.mute.clone(),
                })
                .collect()
        } else {
            (0..chart.original.len())
                .map(|source| self.source(source))
                .collect()
        };
        self.selected = if suggested && !chart.start_with_suggestion {
            chart
                .suggested
                .iter()
                .enumerate()
                .position(|(i, b)| chart.original.get(i) != Some(b))
                .unwrap_or(0)
        } else {
            0
        };
    }

    fn source(&self, source: usize) -> Slot {
        Slot {
            source,
            name: self.chart.sections[source].name.clone(),
            mute: vec![],
        }
    }

    fn blocks(&self) -> Vec<Block> {
        self.slots
            .iter()
            .map(|s| Block {
                mute: s.mute.clone(),
                ..self.chart.original[s.source]
            })
            .collect()
    }

    fn at(&self, i: usize) -> f64 {
        self.slots[..i]
            .iter()
            .map(|s| self.chart.original[s.source].beats)
            .sum()
    }

    fn position(&self, beat: f64) -> f32 {
        let mut start = 0.;
        for (i, s) in self.slots.iter().enumerate() {
            let length = self.chart.original[s.source].beats;
            if beat < start + length {
                return i as f32 + ((beat - start) / length) as f32;
            }
            start += length;
        }
        self.slots.len() as f32
    }
}

fn current(s: &Studio) -> Result<&Draft, &str> {
    if s.session.variation().is_some() {
        return Err("Keep or discard the current take before changing the form.");
    }
    if s.recording.is_some() || s.input.take.is_some() {
        return Err("Finish recording before changing the form.");
    }
    let state = &s.ui.form;
    if s.preview.is_some() && state.playing.is_none() {
        return Err("Finish the current edit first.");
    }
    let d = state.draft.as_ref().ok_or_else(|| {
        state
            .problem
            .as_deref()
            .unwrap_or("Add a phrase to the song first.")
    })?;
    if s.ui.modal != Some(Modal::Form) || d.revision != s.session.revision() {
        return Err("The song changed. Refresh to use the new score.");
    }
    Ok(d)
}

pub(super) fn init(s: &mut Studio) {
    stop(s);
    if s.session.variation().is_some() || s.recording.is_some() || s.preview.is_some() {
        return;
    }
    if let Some(d) = &mut s.ui.form.draft
        && d.source.ptr_eq(&Arc::downgrade(s.session.project()))
    {
        d.revision = s.session.revision();
        return;
    }
    reset(s);
}

fn reset(s: &mut Studio) {
    stop(s);
    s.ui.form = State::default();
    let project = s.session.project();
    match score::chart(project, None) {
        Ok(chart) => {
            let mut order = Order::new(chart);
            if !order.chart.start_with_suggestion {
                let at = if s.status.playing || s.status.beat > 0. {
                    s.status.beat
                } else {
                    s.clip().map_or(0., |c| c.start)
                };
                order.selected = (order.position(at) as usize).min(order.slots.len() - 1);
            }
            s.ui.form.draft = Some(Draft {
                source: Arc::downgrade(project),
                revision: s.session.revision(),
                order,
                undo: VecDeque::new(),
                row: 0,
                left: Cell::new(0),
            });
        }
        Err(e) => s.ui.form.problem = Some(e.to_string()),
    }
}

pub(super) fn poll(s: &mut Studio) -> bool {
    let Some(play) = &s.ui.form.playing else {
        return false;
    };
    if let Ok(d) = current(s)
        && s.preview.is_some()
        && s.status.playing
    {
        let pos = d.order.position(s.status.beat);
        let (first, count, width) = play.strip.get();
        let x = if (first as f32..(first + count) as f32).contains(&pos) {
            ((pos - first as f32) * width).round()
        } else {
            -20.
        };
        play.cursor.set([x, 0.]);
        play.overview.set([
            (pos / d.order.slots.len() as f32 * play.width.get()).round(),
            0.,
        ]);
        return false;
    }
    stop(s);
    true
}

fn end(s: &mut Studio) {
    let Some(play) = s.ui.form.playing.take() else {
        return;
    };
    s.ui.follow = play.follow;
    let restore = s.status.playing && s.preview.is_some();
    if restore && !play.was_playing {
        s.stop(false);
    }
    s.cancel_preview();
    if restore {
        s.seek(play.beat);
    }
}

pub(super) fn stop(s: &mut Studio) {
    end(s);
    s.ui.form.space = false;
    s.ui.form.drag = None;
}

fn install(s: &mut Studio) -> Result<()> {
    let d = current(s).map_err(|e| anyhow::anyhow!("{e}"))?;
    let blocks = d.order.blocks();
    let mut project = if blocks == d.order.chart.original {
        s.session.project().clone()
    } else {
        let idea = score::plan(s.session.project(), s.session.next_id(), &blocks)?;
        s.session.stage(&idea.edits, presets())?.project
    };
    let p = Arc::make_mut(&mut project);
    p.looping = true;
    p.loop_start = 0.;
    p.loop_end = p.length;
    s.install_preview(project);
    Ok(())
}

fn toggle(s: &mut Studio) {
    if s.ui.form.playing.is_some() {
        end(s);
        return;
    }
    let Ok(d) = current(s) else { return };
    let start = d.order.at(d.order.selected);
    if let Err(e) = install(s) {
        s.error(format!("{e:#}"));
        return;
    }
    s.ui.form.playing = Some(Playback {
        beat: s.status.beat,
        follow: s.ui.follow,
        was_playing: s.status.playing,
        cursor: Live::new([0.; 2]),
        strip: Cell::new((0, 0, 0.)),
        overview: Live::new([0.; 2]),
        width: Cell::new(0.),
    });
    s.ui.follow = false;
    s.seek(start);
    s.play();
}

fn propose(s: &mut Studio) {
    let Ok(d) = current(s) else { return };
    let order = d.order.blocks();
    if order == d.order.chart.original {
        s.error("Change a section first, or choose the suggested order.");
        return;
    }
    let listen = s.ui.form.playing.is_some().then_some(s.status.beat);
    stop(s);
    let resume = s.status.beat;
    s.act(Command::Form { order });
    if s.session.variation().is_some() {
        s.dismiss();
        if let Some(beat) = listen {
            let length = s.session.project().length;
            if let Some(cue) = &mut s.cue
                && !(cue.start..cue.end).contains(&beat)
            {
                let p = s.session.project();
                let bar = p.measure(beat).index.saturating_sub(1);
                cue.start = p.bar_start(bar);
                cue.end = p.bar_start(bar + 8).min(length);
                cue.bars = (bar + 1, p.bars_until(cue.end));
            }
            s.focus_form_at(beat);
            s.seek(resume);
            s.act(Command::Cue { enabled: true });
            s.seek(beat);
        }
    }
}

fn focus(s: &mut Studio, index: usize) {
    let Ok(d) = current(s) else { return };
    let selected = index.min(d.order.slots.len() - 1);
    let start = d.order.at(selected);
    s.ui.form.draft.as_mut().unwrap().order.selected = selected;
    if s.ui.form.playing.is_some() {
        s.seek(start);
    }
}

fn replay(s: &mut Studio, jump: bool) {
    if s.ui.form.playing.is_some() {
        if let Err(e) = install(s) {
            end(s);
            s.error(format!("{e:#}"));
        } else if jump && let Ok(d) = current(s) {
            s.seek(d.order.at(d.order.selected));
        }
    }
}

fn change(s: &mut Studio, edit: impl FnOnce(&mut Order) -> Result<()>) {
    let Ok(d) = current(s) else { return };
    let mut next = d.order.clone();
    if let Err(e) = edit(&mut next) {
        s.error(e.to_string());
        return;
    }
    if Arc::ptr_eq(&next.chart, &d.order.chart) && d.order.slots == next.slots {
        focus(s, next.selected);
        return;
    }
    let jump = d.order.selected != next.selected
        || d.order.slots.len() != next.slots.len()
        || next.position(s.status.beat).floor() as usize != next.selected;
    let d = s.ui.form.draft.as_mut().unwrap();
    if d.undo.len() == 64 {
        d.undo.pop_front();
    }
    d.undo.push_back(std::mem::replace(&mut d.order, next));
    s.notice = None;
    replay(s, jump);
}

fn undo(s: &mut Studio) {
    if current(s).is_ok()
        && let Some(d) = &mut s.ui.form.draft
        && let Some(order) = d.undo.pop_back()
    {
        d.order = order;
        s.notice = None;
        replay(s, true);
    }
}

fn layout(s: &mut Studio, bars: u16) {
    let Ok(d) = current(s) else { return };
    if d.order.chart.bars == bars
        || (d.order.chart.original.len() == 1 && d.order.chart.bars < bars)
    {
        return;
    }
    match score::chart(s.session.project(), Some(bars)) {
        Ok(chart) => change(s, |o| {
            *o = Order::new(chart);
            o.load(false);
            Ok(())
        }),
        Err(e) => s.error(e.to_string()),
    }
}

fn repeat(s: &mut Studio) {
    change(s, |o| {
        ensure!(
            o.slots.len() < MAX_BLOCKS,
            "Up to {MAX_BLOCKS} sections. Remove one first."
        );
        o.slots.insert(o.selected + 1, o.slots[o.selected].clone());
        o.selected += 1;
        Ok(())
    });
}

fn remove(s: &mut Studio) {
    change(s, |o| {
        ensure!(o.slots.len() > 1, "Leave at least one section.");
        o.slots.remove(o.selected);
        o.selected = o.selected.min(o.slots.len() - 1);
        Ok(())
    });
}

fn replace(s: &mut Studio, delta: isize) {
    change(s, |o| {
        let n = o.chart.original.len() as isize;
        if n == 1 {
            return Ok(());
        }
        let new = (o.slots[o.selected].source as isize + delta).rem_euclid(n);
        let mut slot = o.source(new as usize);
        let layers = &o.chart.sections[slot.source].layers;
        let mutes = &o.slots[o.selected].mute;
        slot.mute = layers
            .iter()
            .copied()
            .filter(|id| mutes.contains(id))
            .collect();
        if slot.mute.len() == layers.len() {
            slot.mute.clear();
        }
        o.slots[o.selected] = slot;
        Ok(())
    });
}

fn mute(s: &mut Studio, i: usize, track: u64) {
    change(s, |o| {
        let Some(slot) = o.slots.get_mut(i) else {
            return Ok(());
        };
        let layers = &o.chart.sections[slot.source].layers;
        if let Some(j) = slot.mute.iter().position(|id| *id == track) {
            slot.mute.remove(j);
        } else if layers.contains(&track) {
            ensure!(
                slot.mute.len() + 1 < layers.len(),
                "Bring another layer in before dropping this one."
            );
            slot.mute.push(track);
        }
        o.selected = i;
        Ok(())
    });
}

fn shift(s: &mut Studio, delta: isize, reorder: bool) {
    let Ok(d) = current(s) else { return };
    let to = d
        .order
        .selected
        .saturating_add_signed(delta)
        .min(d.order.slots.len() - 1);
    if reorder {
        change(s, |o| {
            let item = o.slots.remove(o.selected);
            o.slots.insert(to, item);
            o.selected = to;
            Ok(())
        });
    } else {
        focus(s, to);
    }
}

fn drag(s: &mut Studio, i: usize, dx: f32, event: &Drag) {
    if event.cancelled() || current(s).is_err() {
        s.ui.form.drag = None;
        return;
    }
    match event.phase {
        Phase::Down => {
            focus(s, i);
            s.ui.form.drag = Some((i, i));
        }
        Phase::Move => {
            if let Some((from, to)) = &mut s.ui.form.drag {
                let count = s.ui.form.draft.as_ref().unwrap().order.slots.len();
                *to = from
                    .saturating_add_signed((event.dx / dx).round() as isize)
                    .min(count - 1);
            }
        }
        Phase::Up => {
            if let Some((from, to)) = s.ui.form.drag.take()
                && from != to
            {
                shift(s, to as isize - from as isize, true);
            }
        }
    }
}

pub(super) fn key(s: &mut Studio, k: &KeyEvent, down: bool) -> bool {
    if matches!(&k.key, Key::Text(t) if t == " ")
        && (!down || (!k.mods.ctrl && !k.mods.alt && !k.mods.cmd))
    {
        if down && !s.ui.form.space {
            toggle(s);
        }
        s.ui.form.space = down;
        return true;
    }
    if !down {
        return false;
    }
    match &k.key {
        Key::Escape => s.dismiss(),
        Key::Left => shift(s, -1, k.mods.shift),
        Key::Right => shift(s, 1, k.mods.shift),
        Key::Home => focus(s, 0),
        Key::End => focus(s, usize::MAX),
        Key::Up => replace(s, -1),
        Key::Down => replace(s, 1),
        Key::Command('d') => repeat(s),
        Key::Delete | Key::Backspace => remove(s),
        Key::Command('z') => undo(s),
        Key::Enter if k.mods.cmd || k.mods.ctrl => propose(s),
        _ => return false,
    }
    true
}

pub(super) fn view(s: &Studio, w: f32) -> El {
    let reason = match current(s) {
        Ok(d) => return panel::editor(s, d, w),
        Err(e) => e,
    };
    let mut actions = row().gap(8.);
    if s.session.variation().is_none()
        && s.recording.is_none()
        && s.preview.is_none()
        && s.project()
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .all(|c| c.audio.is_none() && c.notes.is_empty())
    {
        actions = actions.child(chip(
            "form-ideas",
            "Start in Ideas",
            110.,
            raised(),
            main(),
            |s| s.open(Modal::Ideas),
        ));
    } else if s.session.variation().is_none() && s.recording.is_none() && s.preview.is_none() {
        actions = actions.child(chip(
            "form-refresh",
            "Refresh",
            82.,
            raised(),
            main(),
            reset,
        ));
    }
    col()
        .w(w)
        .gap(14.)
        .child(txt(reason, 13., 540., sub()).w(w).wrap())
        .child(actions.child(chip(
            "form-back",
            "Back to song",
            115.,
            lilac(),
            ink(),
            Studio::dismiss,
        )))
}
