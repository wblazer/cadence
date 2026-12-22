use super::{Modal, controls::clip_move, icons::*, layout::Layout, live, style::*};
use crate::Studio;
use cadence_core::*;
use rune::{Color, Cursor, Drag, El, Phase, Shape, canvas, el, row};

fn clip_at(track: &Track, beat: f64, selected: Option<u64>) -> Option<&Clip> {
    track
        .clips
        .iter()
        .rev()
        .filter(|c| c.start <= beat && beat < c.start + c.length)
        .min_by_key(|c| Some(c.id) != selected)
}

fn stacks(track: &Track, start: f64, end: f64) -> Vec<(f64, f64, usize)> {
    let mut events = Vec::new();
    for clip in &track.clips {
        let a = clip.start.max(start);
        let b = (clip.start + clip.length).min(end);
        if a < b {
            events.push((a, true));
            events.push((b, false));
        }
    }
    events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut active = 0;
    let mut from = start;
    let mut ranges = Vec::new();
    for (beat, enters) in events {
        if from < beat && active > 1 {
            ranges.push((from, beat, active));
        }
        if enters {
            active += 1;
        } else {
            active -= 1;
        }
        from = beat;
    }
    ranges
}

fn next_layer(t: &Track, beat: f64, selected: Option<u64>) -> Option<u64> {
    let layers: Vec<_> = t
        .clips
        .iter()
        .rev()
        .filter(|c| c.start <= beat && beat < c.start + c.length)
        .map(|c| c.id)
        .collect();
    let current = layers
        .iter()
        .position(|id| Some(*id) == selected)
        .unwrap_or(0);
    (layers.len() > 1).then(|| layers[(current + 1) % layers.len()])
}

#[derive(Clone, Copy)]
pub enum Gesture {
    Move {
        clip: u64,
        row: usize,
        start: f64,
        length: f64,
        copy: bool,
        trim: bool,
    },
    Draw {
        track: u64,
        at: f64,
    },
}

#[derive(Clone, Copy)]
pub enum Overview {
    Move(f32),
    Start(f64),
    End(f64),
    Seek,
}

impl Studio {
    pub fn zoom(&mut self, factor: f64, anchor: f64) {
        self.ui.follow = false;
        let length = self.timeline().length;
        let beats = (self.ui.beats * factor).clamp(4f64.min(length), length);
        self.ui.start =
            (self.ui.start + (self.ui.beats - beats) * anchor).clamp(0., length - beats);
        self.ui.beats = beats;
    }

    pub fn fit(&mut self) {
        self.ui.start = 0.;
        self.ui.beats = self.timeline().length;
        self.ui.follow = true;
    }

    pub fn follow_playhead(&mut self) -> bool {
        let beat = self.status.beat;
        let span = self.ui.beats;
        if beat >= self.ui.start && beat < self.ui.start + span {
            return false;
        }
        let page = (beat / span).floor() * span;
        let start = page.min((self.timeline().length - span).max(0.));
        let changed = self.ui.start != start;
        self.ui.start = start;
        changed
    }

    fn toggle_fit(&mut self) {
        if self.ui.beats >= self.timeline().length - 1e-6 {
            self.ui.beats = self.timeline().length.min(64.);
            self.ui.start = 0.;
            self.follow_playhead();
        } else {
            self.fit();
        }
    }

    fn overview(&mut self, d: &Drag) {
        let length = self.timeline().length;
        let x = d.w * (self.ui.start / length) as f32;
        let width = d.w * (self.ui.beats / length) as f32;
        if d.phase == Phase::Up || d.cancelled() {
            self.ui.overview_drag = None;
            self.ui.value_tip = None;
            return;
        }
        if d.phase == Phase::Down {
            if d.clicks > 1 {
                self.toggle_fit();
                return;
            }
            self.ui.follow = false;
            self.ui.overview_drag = Some(if d.press_mods.shift {
                Overview::Seek
            } else if width > 19. && (d.x - x).abs() <= 5. {
                Overview::Start(self.ui.start + self.ui.beats)
            } else if width > 19. && (d.x - x - width).abs() <= 5. {
                Overview::End(self.ui.start)
            } else {
                Overview::Move(if d.x >= x && d.x <= x + width {
                    d.x - x
                } else {
                    0.5 * width
                })
            });
        }
        let beat = (((d.x / d.w).clamp(0., 1.) as f64 * length) * 4.).round() * 0.25;
        match self.ui.overview_drag {
            Some(Overview::Move(delta)) => {
                self.ui.start = (((d.x - delta) / d.w) as f64 * length)
                    .clamp(0., (length - self.ui.beats).max(0.));
            }
            Some(Overview::Start(end)) => {
                self.ui.start = beat.clamp(0., (end - 1.).max(0.));
                self.ui.beats = end - self.ui.start;
            }
            Some(Overview::End(start)) => {
                self.ui.beats = (beat - start).clamp((length - start).min(1.), length - start);
            }
            Some(Overview::Seek) => self.act(Command::Seek {
                beat: beat.min(length),
            }),
            None => (),
        }
        self.ui.value_tip = Some(format!(
            "View   {} – {}   ·   Double-click to fit the whole song",
            stamp(self.ui.start),
            stamp(self.ui.start + self.ui.beats)
        ));
    }

    pub fn duplicate_clip(&mut self) {
        let Some(c) = self.clip() else { return };
        let mut start = c.start + c.length;
        if let Some(t) = self.track() {
            for candidate in &t.clips {
                if candidate.start < start + c.length - 1e-8
                    && candidate.start + candidate.length > start + 1e-8
                {
                    start = candidate.start + candidate.length;
                }
            }
        }
        let previous = c.id;
        self.edit(
            "Duplicate clip",
            vec![Edit::DuplicateClip {
                clip: c.id,
                id: None,
                start: Some(start),
                track: None,
            }],
        );
        if self.selection.clip != Some(previous) {
            self.ui.clip_focus = true;
        }
    }

    pub fn loop_clip(&mut self) {
        if let Some(c) = self.clip() {
            let (start, end) = (c.start, c.start + c.length);
            self.edit(
                "Loop selected clip",
                vec![Edit::Loop {
                    start: Some(start),
                    end: Some(end),
                    enabled: Some(true),
                }],
            );
            if self.session.project().loop_start == start && self.session.project().loop_end == end
            {
                self.seek(start);
            }
        }
    }

    pub fn scroll_rows(&mut self, amount: f32, l: Layout) {
        self.ui.row_scroll += amount;
        if self.ui.row_scroll.abs() >= 16. {
            let n = (self.ui.row_scroll / 32.).round() as isize;
            self.ui.track_offset = l
                .offset(self)
                .saturating_add_signed(n)
                .min(self.project().tracks.len().saturating_sub(l.visible));
            self.ui.row_scroll = 0.;
        }
    }

    fn arrange_drag(&mut self, d: &Drag, l: Layout) {
        let scale = self.ui.beats / l.timeline() as f64;
        let quantum = if d.press_mods.shift {
            self.ui.grid
        } else if scale > 0.25 {
            4.
        } else {
            1.
        };
        let snap = |beat: f64| (beat / quantum).round() * quantum;
        let beat = self.ui.start + d.x as f64 * scale;
        let row = l.offset(self) + ((d.y / l.track_h).floor().max(0.) as usize);
        match d.phase {
            Phase::Down => {
                let Some(t) = self.project().tracks.get(row) else {
                    return;
                };
                let track = t.id;
                if let Some(c) = clip_at(t, beat, self.selection.clip) {
                    let (clip, start, length) = (c.id, c.start, c.length);
                    let trim = (start + length - beat) < scale * 8. && length > scale * 12.;
                    self.ui.arrange_drag = Some(Gesture::Move {
                        clip,
                        row,
                        start,
                        length,
                        copy: d.press_mods.alt,
                        trim,
                    });
                    let _ = self.select(Some(track), Some(clip), Some(vec![]), Some(Panel::Notes));
                    self.ui.clip_focus = true;
                    if d.clicks >= 2 {
                        self.act(Command::Seek { beat: start });
                        self.ui.split = 0.43;
                    }
                } else {
                    let at = (beat / quantum).floor() * quantum;
                    self.ui.arrange_drag = Some(Gesture::Draw { track, at });
                    let _ = self.select(Some(track), None, None, None);
                    self.selection.notes.clear();
                    self.ui.clip_focus = false;
                }
            }
            Phase::Move => {
                if d.dx.abs().max(d.dy.abs()) < 3. {
                    return;
                }
                let Some(g) = self.ui.arrange_drag else {
                    return;
                };
                let edit = match g {
                    Gesture::Draw { track, at } => {
                        let start = at.min(snap(beat)).max(0.);
                        let length = (at - snap(beat)).abs().max(quantum);
                        Edit::AddClip {
                            track,
                            id: None,
                            name: None,
                            start,
                            length,
                            notes: vec![],
                        }
                    }
                    Gesture::Move {
                        clip,
                        row: from,
                        start,
                        length,
                        copy,
                        trim,
                    } => {
                        let offset = (d.dy / l.track_h).round() as isize;
                        let to = from
                            .saturating_add_signed(offset)
                            .min(self.session.project().tracks.len() - 1);
                        let target = Some(self.session.project().tracks[to].id);
                        let pos = (start + snap(d.dx as f64 * scale)).max(0.);
                        if trim {
                            let p = self.session.project();
                            let distance = d.dx as f64 * scale;
                            let target = if let Some(a) = p.clip(clip).and_then(|(_, c)| c.audio)
                                && let Some(sample) = p.sample(a.source)
                            {
                                let max = if a.reverse {
                                    a.end(length, p.bpm)
                                } else {
                                    sample.seconds()
                                };
                                let max = (max - if a.reverse { 0. } else { a.offset }) * p.bpm
                                    / (60. * a.speed);
                                let min = MIN_BEAT
                                    .max(p.bpm / (60. * a.speed * sample.sample_rate as f64));
                                let to = if d.press_mods.shift {
                                    snap(length + distance)
                                } else {
                                    length + distance
                                };
                                to.clamp(min.min(max), max)
                            } else {
                                (length + snap(distance)).max(quantum)
                            };
                            clip_move(clip, None, None, Some(target))
                        } else if copy {
                            Edit::DuplicateClip {
                                clip,
                                id: None,
                                start: Some(pos),
                                track: target,
                            }
                        } else {
                            clip_move(clip, target, Some(pos), None)
                        }
                    }
                };
                self.trial(&[edit]);
            }
            Phase::Up => {
                let Some(g) = self.ui.arrange_drag.take() else {
                    return;
                };
                if d.cancelled() {
                    self.cancel_preview();
                    return;
                }
                let label = match g {
                    Gesture::Move { trim: true, .. } => "Resize clip",
                    Gesture::Move { copy: true, .. } => "Duplicate clip",
                    Gesture::Move { .. } => "Move clip",
                    Gesture::Draw { .. } => "Draw clip",
                };
                if self.preview.is_some() {
                    let id = match g {
                        Gesture::Move {
                            clip, copy: false, ..
                        } => clip,
                        _ => self.session.next_id(),
                    };
                    self.end_trial(label, d);
                    self.ui.clip_focus = self
                        .select(None, Some(id), None, Some(Panel::Notes))
                        .is_ok();
                } else if let Gesture::Draw { track, at } = g {
                    if d.clicks >= 2 {
                        let revision = self.session.revision();
                        self.edit(
                            "New clip",
                            vec![Edit::AddClip {
                                track,
                                id: None,
                                name: None,
                                start: at.max(0.),
                                length: 4.,
                                notes: vec![],
                            }],
                        );
                        self.ui.clip_focus = revision != self.session.revision();
                    } else {
                        self.act(Command::Seek { beat: at.max(0.) });
                    }
                }
            }
        }
    }

    fn ruler_drag(&mut self, d: &Drag) {
        let to_beat = |x: f32| self.ui.start + (x / d.w).clamp(0., 1.) as f64 * self.ui.beats;
        let quantum = if d.press_mods.shift { self.ui.grid } else { 1. };
        let snap = |b: f64| ((b / quantum).round() * quantum).clamp(0., self.timeline().length);
        let (a, b) = (snap(to_beat(d.start_x)), snap(to_beat(d.x)));
        match d.phase {
            Phase::Down => {
                self.ui.value_tip = Some("Drag the ruler to set a loop · Click to seek".into())
            }
            Phase::Move if (a - b).abs() >= 1. / 16. && d.dx.abs() > 4. => {
                self.trial(&[Edit::Loop {
                    start: Some(a.min(b)),
                    end: Some(a.max(b)),
                    enabled: Some(true),
                }]);
                self.ui.value_tip =
                    Some(format!("Loop   {} → {}", stamp(a.min(b)), stamp(a.max(b))));
            }
            Phase::Up => {
                let moved = self.preview.is_some();
                self.end_trial("Set loop", d);
                if !d.cancelled() {
                    let beat = if moved { a.min(b) } else { b };
                    self.act(Command::Seek { beat });
                }
            }
            _ => (),
        }
    }
}

fn tint(color: Color, amt: f32) -> Color {
    base().mix(color, amt)
}

pub fn view(s: &Studio, l: Layout) -> El {
    let p = s.timeline();
    let h = l.dock_y - l.top();
    let timeline = l.timeline();
    let mut arrange = panel(l.w, h, base())
        .key("arrangement")
        .clip_rounded(0.)
        .on_wheel(move |s: &mut Studio, e, tx| {
            tx.instant();
            if e.mods.cmd || e.mods.ctrl {
                s.zoom(
                    if e.dy > 0. { 0.8 } else { 1.25 },
                    ((e.x - l.rail) / timeline).clamp(0., 1.) as f64,
                );
            } else if e.mods.shift || e.dx.abs() > e.dy.abs() {
                s.ui.follow = false;
                let delta = if e.mods.shift { e.dy } else { e.dx };
                s.ui.start = (s.ui.start - delta as f64 * s.ui.beats / timeline as f64)
                    .clamp(0., (s.timeline().length - s.ui.beats).max(0.));
            } else {
                s.scroll_rows(-e.dy, l);
            }
            true
        });
    arrange = arrange
        .child(rail_header(s, l).absolute(0., 0.))
        .child(ruler(s, l).absolute(l.rail, 0.));
    let offset = l.offset(s);
    let solo = p.tracks.iter().any(|t| t.solo);
    let mut area = panel(timeline, l.tracks_h, c(0x16161a))
        .key("clips")
        .role("group")
        .label("Arrangement · Drag empty space to draw a clip")
        .clip_rounded(0.)
        .cursor(Cursor::Crosshair)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            s.arrange_drag(d, l);
        })
        .on_secondary_press_local(move |s: &mut Studio, e, _| {
            let row = l.offset(s) + (e.y / l.track_h).floor() as usize;
            let beat = s.ui.start + e.x as f64 * s.ui.beats / timeline as f64;
            let id = s
                .project()
                .tracks
                .get(row)
                .and_then(|t| clip_at(t, beat, s.selection.clip))
                .map(|c| c.id);
            if let Some(id) = id {
                let _ = s.select(None, Some(id), None, None);
                s.open(Modal::Clip);
            }
        });
    let span = s.ui.beats;
    let start = s.ui.start;
    let ppb = timeline / span as f32;
    let mut grid = Shape::new();
    let first = start.floor() as usize;
    let stride = if ppb >= 12. {
        1
    } else {
        4 * (9. / ppb / 4.).ceil().max(1.) as usize
    };
    for i in (first / stride * stride..=(start + span).ceil() as usize).step_by(stride) {
        let x = ((i as f64 - start) as f32 * ppb).round();
        let color = if i % 16 == 0 {
            c(0x424148)
        } else if i % 4 == 0 {
            c(0x323138)
        } else {
            c(0x222227)
        };
        grid = grid.rect([x, 0., 1., l.tracks_h], color);
    }
    if p.looping {
        grid = grid.rect(
            [
                ((p.loop_start - start) as f32 * ppb).max(0.),
                0.,
                (((p.loop_end - start) as f32 * ppb).min(timeline)
                    - ((p.loop_start - start) as f32 * ppb).max(0.))
                .max(0.),
                l.tracks_h,
            ],
            accent().alpha(0.03),
        );
    }
    area = area.child(
        canvas(grid)
            .size(timeline, l.tracks_h)
            .absolute(0., 0.)
            .inert(),
    );
    let mut badges = Vec::new();
    for (index, t) in p.tracks.iter().enumerate().skip(offset).take(l.visible) {
        let y = (index - offset) as f32 * l.track_h;
        let muted = t.muted || (solo && !t.solo);
        let active = s.selection.track == Some(t.id);
        let color = lane(t.color);
        arrange = arrange.child(track(s, t, index, l, active, muted).absolute(0., l.ruler + y));
        if active {
            area = area.child(
                panel(timeline, l.track_h, color.alpha(0.035))
                    .absolute(0., y)
                    .inert(),
            );
        }
        area = area.child(
            panel(timeline, 1., c(0x2d2c32))
                .absolute(0., y + l.track_h - 1.)
                .inert(),
        );
        let chosen = t.clips.iter().find(|c| Some(c.id) == s.selection.clip);
        for clip in t
            .clips
            .iter()
            .filter(|c| Some(c.id) != s.selection.clip)
            .chain(chosen)
        {
            if clip.start + clip.length <= start || clip.start >= start + span {
                continue;
            }
            let x = ((clip.start - start) as f32 * ppb).round();
            let full = (clip.length as f32 * ppb).round();
            let w = (full - 3.).max(2.);
            let chosen = s.selection.clip == Some(clip.id);
            let proposed = s
                .session
                .variation()
                .is_some_and(|v| v.side == Side::B && v.entry.tracks.contains(&t.id));
            let card = clip_card(s, t, clip, (w, l.track_h - 5.), chosen, muted, proposed);
            area = area.child(card.absolute(x + 2., y + 2.));
        }
        for (from, to, count) in stacks(t, start, start + span) {
            let width = ((to - from) as f32 * ppb).round();
            let bw = if count < 10 { 31. } else { 42. };
            if width < bw + 9. {
                continue;
            }
            let x = ((to - start) as f32 * ppb).round() - bw - 7.;
            let track = t.id;
            let help = format!("{count} overlapping clips · Select the next layer");
            badges.push(
                action(format!("layers-{track}-{from}"), &help, bw, 18.)
                    .fill(base())
                    .border(1., color.alpha(0.8))
                    .radius(4.)
                    .gap(2.)
                    .child(glyph(&DUP, 11., color))
                    .child(txt(count.to_string(), 11., 650., color))
                    .on_press(move |s: &mut Studio| {
                        if let Some(id) = s
                            .project()
                            .track(track)
                            .and_then(|t| next_layer(t, from, s.selection.clip))
                        {
                            let _ = s.select(None, Some(id), None, Some(Panel::Notes));
                            s.ui.clip_focus = true;
                        }
                    })
                    .absolute(l.rail + x, l.ruler + y + 4.),
            );
        }
    }
    if p.tracks.is_empty() {
        area = area.child(
            titled(
                "empty-track",
                "Add your first instrument",
                &PLUS,
                210.,
                ink(),
                |s| s.open(Modal::AddTrack),
            )
            .fill(accent())
            .absolute((timeline - 210.) / 2., (l.tracks_h - 32.) / 2.),
        );
    }
    let total = p.tracks.len();
    if total > l.visible {
        let thumb = (l.tracks_h * l.visible as f32 / total as f32).max(20.);
        let slide = l.tracks_h - thumb;
        let y = slide * offset as f32 / (total - l.visible) as f32;
        let scroll = el()
            .key("lane-scroll")
            .size(10., l.tracks_h)
            .cursor(Cursor::Grab)
            .child(panel(5., thumb, c(0x54545b)).radius(3.).absolute(2., y))
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                if d.phase == Phase::Down {
                    d.data = if d.y >= y && d.y <= y + thumb {
                        d.y - y
                    } else {
                        thumb / 2.
                    };
                }
                s.ui.track_offset = (((d.y - d.data) / slide).clamp(0., 1.)
                    * (total - l.visible) as f32)
                    .round() as usize;
            });
        arrange = arrange.child(scroll.absolute(l.w - 10., l.ruler));
    }
    arrange = arrange.child(area.absolute(l.rail, l.ruler));
    if p.tracks.len() == 1
        && p.tracks[0].clips.len() == 1
        && p.tracks[0].patch.instrument != Instrument::Kit
        && s.selection.panel == Panel::Notes
        && s.clip().is_some_and(|clip| {
            clip.audio.is_none() && (clip.notes.is_empty() || s.recording.is_some())
        })
        && s.session.variation().is_none()
        && l.tracks_h - l.track_h >= 35.
    {
        arrange = arrange.child(first_keys(s, l));
    }
    for badge in badges {
        arrange = arrange.child(badge);
    }
    arrange
        .child(rule(l.rail - 1., 0., 1., h))
        .child(navigator(s, l).absolute(0., h - l.navigator))
        .child(
            el().key("playhead")
                .size(timeline, l.ruler + l.tracks_h)
                .clip_rounded(0.)
                .inert()
                .child(live::cursor(
                    l.ruler + l.tracks_h,
                    &s.ui.live.timeline,
                    true,
                ))
                .absolute(l.rail, 0.),
        )
}

fn first_keys(s: &Studio, l: Layout) -> El {
    let free = l.tracks_h - l.track_h;
    let w = (l.timeline() - 32.).min(412.);
    if free < 72. {
        return titled(
            "first-play",
            "A–K to play · R to record",
            &KEYS,
            210.,
            sub(),
            |s| s.open(Modal::Input),
        )
        .absolute(
            l.rail + (l.timeline() - 210.) * 0.5,
            l.ruler + l.track_h + (free - 32.) * 0.5,
        );
    }
    let header = if free >= 105. { 35. } else { 0. };
    let import = free >= 153. && s.recording.is_none();
    let h = header + 65. + if free >= 153. { 38. } else { 0. };
    let x = l.rail + (l.timeline() - w) * 0.5;
    let y = l.ruler + l.track_h + (free - h) * 0.5;
    let mut keyboard = el()
        .size(w, h)
        .absolute(x.round(), y.round())
        .child(super::dialogs::keybed(s, w, true).absolute(0., header));
    if header > 0. {
        let recording = s.recording.is_some();
        keyboard = keyboard.child(
            row()
                .size(w, 28.)
                .center_y()
                .gap(6.)
                .child(txt("Play the keys", 13., 620., main()))
                .child(el().grow(1.))
                .child(
                    chip(
                        "first-octave",
                        &format!("C{}  ·  Z / X", s.ui.octave),
                        83.,
                        clear(),
                        sub(),
                        |s| s.open(Modal::Input),
                    )
                    .help("Z / X to shift octave · More playing options"),
                )
                .child(
                    action("first-record", "Record keys · R", 120., 28.)
                        .fill(if recording {
                            red().alpha(0.19)
                        } else {
                            raised()
                        })
                        .gap(6.)
                        .child(glyph(if recording { &STOP } else { &DOT }, 12., red()))
                        .child(txt(
                            if recording {
                                "Finish · R"
                            } else {
                                "Record · R"
                            },
                            12.,
                            600.,
                            main(),
                        ))
                        .on_press(move |s: &mut Studio| {
                            s.act(Command::Record {
                                enabled: !recording,
                            })
                        }),
                )
                .absolute(0., 0.),
        );
    }
    if import {
        keyboard = keyboard.child(
            titled(
                "first-import",
                "Drop a WAV or MIDI file here",
                &OPEN,
                224.,
                dim(),
                |s| s.open(Modal::Import),
            )
            .help("Import a WAV or MIDI file at the playhead")
            .absolute((w - 224.) * 0.5, h - 32.),
        );
    }
    keyboard
}

fn navigator(s: &Studio, l: Layout) -> El {
    let p = s.timeline();
    let h = l.navigator;
    let w = l.timeline();
    let first = (s.ui.start / 4.).floor() as u32 + 1;
    let last = ((s.ui.start + s.ui.beats) / 4.).ceil() as u32;
    let bars = (p.length / 4.).ceil() as u32;
    let title = format!("{first}–{last}/{bars}");
    let size = if l.tiny {
        20.
    } else if l.compact {
        22.
    } else {
        25.
    };
    let mut rail = row().size(l.rail, h).center_y().px(4.);
    let form_w = if l.compact { size } else { 59. };
    let mut form = action(
        "form",
        "Form · Hear, repeat and rearrange sections · Ctrl F",
        form_w,
        h - 2.,
    )
    .gap(4.)
    .child(glyph(&FORM, 14., lilac()))
    .on_press(|s: &mut Studio| s.open(Modal::Form));
    if !l.compact {
        form = form.child(txt("Form", 11.5, 620., lilac()));
    }
    rail = rail.child(form);
    let range_w = l.rail - 3. * size - form_w - 9.;
    rail = rail.child(
        action(
            "range-fit",
            "Show the whole song · Double-click the overview to return",
            range_w,
            h - 2.,
        )
        .child(txt(title, if l.tiny { 10. } else { 11. }, 550., sub()).max_w(range_w))
        .on_press(Studio::toggle_fit),
    );
    rail = rail.child(
        action("follow", "Follow the playhead as it moves", size, h - 2.)
            .child(glyph(&FIT, 14., if s.ui.follow { accent() } else { sub() }))
            .on_press(|s: &mut Studio| {
                s.ui.follow = !s.ui.follow;
                if s.ui.follow {
                    s.follow_playhead();
                }
            }),
    );
    for (key, name, glyph_, factor) in [
        ("zoom-out", "Zoom out", &MINUS, 2.),
        ("zoom-in", "Zoom in", &PLUS, 0.5),
    ] {
        rail = rail.child(
            action(key, name, size, h - 2.)
                .child(glyph(glyph_, 14., sub()))
                .on_press(move |s: &mut Studio| s.zoom(factor, 0.5)),
        );
    }
    let px = |beat: f64| (beat / p.length) as f32 * w;
    let mut shape = Shape::new();
    let tracks = p.tracks.len().max(1);
    let step = ((h - 7.) / tracks as f32).min(4.5);
    let y0 = (h - step * tracks as f32) * 0.5;
    for (i, t) in p.tracks.iter().enumerate() {
        let color = lane(t.color).alpha(if t.muted { 0.23 } else { 0.82 });
        let y = y0 + step * i as f32;
        for clip in &t.clips {
            let start = px(clip.start);
            let width = (px(clip.length) - 1.2).max(1.);
            shape = shape.rect(
                [start, y, width, (step * 0.8).max(0.7)],
                if clip.muted { color.alpha(0.2) } else { color },
            );
        }
    }
    let x = px(s.ui.start);
    let width = px(s.ui.beats).max(2.);
    let mut over = panel(w, h, c(0x121216))
        .key("overview")
        .clip_rounded(0.)
        .role("slider")
        .label(format!(
            "Song overview · Bars {first} through {last} of {bars}"
        ))
        .help("Drag to navigate · Drag an edge to zoom · Double-click to fit · Shift-click to seek")
        .cursor(Cursor::Grab)
        .child(canvas(shape).size(w, h).absolute(0., 0.).inert());
    if p.looping {
        over = over.child(
            panel(px(p.loop_end - p.loop_start), 2., accent()).absolute(px(p.loop_start), 0.),
        );
    }
    over = over
        .child(panel(x, h, base().alpha(0.45)).absolute(0., 0.))
        .child(panel((w - x - width).max(0.), h, base().alpha(0.45)).absolute(x + width, 0.))
        .child(
            panel(width, h - 4., main().alpha(0.08))
                .radius(3.)
                .border(1., main().alpha(0.58))
                .absolute(x, 2.),
        );
    if width > 19. {
        for edge in [x + 1., x + width - 4.] {
            over = over.child(
                panel(3., h - 11., main().alpha(0.7))
                    .radius(1.5)
                    .absolute(edge, 5.5),
            );
        }
    }
    over = over
        .child(live::cursor(h, &s.ui.live.overview, false))
        .on_drag(|s: &mut Studio, d, tx| {
            tx.instant();
            s.overview(d);
        });
    panel(l.w, h, c(0x1c1c21))
        .key("navigator")
        .child(rail.absolute(0., 0.))
        .child(over.absolute(l.rail, 0.))
}

fn rail_header(s: &Studio, l: Layout) -> El {
    let mut buttons = row()
        .size(l.rail, l.ruler)
        .px(7.)
        .center_y()
        .justify_between()
        .fill(c(0x1d1d22));
    let add = if l.tiny {
        tool("add-track", "Add track", &PLUS, main(), |s| {
            s.open(Modal::AddTrack)
        })
    } else {
        titled(
            "add-track",
            if l.compact { "Track" } else { "Add track" },
            &PLUS,
            if l.compact { 67. } else { 89. },
            main(),
            |s| s.open(Modal::AddTrack),
        )
    };
    buttons = buttons.child(add);
    let total = s.project().tracks.len();
    let first = l.offset(s);
    let last = (first + l.visible).min(total);
    if total <= l.visible {
        let count = if total == 1 {
            "1 track".into()
        } else {
            format!("{total} tracks")
        };
        return buttons.child(label(count, 11., dim()));
    }
    let up = first > 0;
    let down = last < total;
    let size = if l.compact { 18. } else { 22. };
    let mut pages = row().center_y().gap(1.);
    let title = if l.compact {
        format!("{}–{last}/{total}", first + 1)
    } else {
        format!("{}–{last} / {total}", first + 1)
    };
    pages = pages
        .child(
            action("track-page", "Previous tracks", size, 26.)
                .child(glyph(&UP, 13., if up { main() } else { dim() }))
                .on_press(move |s: &mut Studio| {
                    s.ui.track_offset = first.saturating_sub(l.visible)
                }),
        )
        .child(
            action(
                "show-selected-track",
                "Show selected track",
                if l.compact { 44. } else { 57. },
                26.,
            )
            .child(txt(title, if l.compact { 10. } else { 11. }, 560., sub()))
            .on_press(move |s: &mut Studio| {
                if let Some(i) = s
                    .project()
                    .tracks
                    .iter()
                    .position(|t| Some(t.id) == s.selection.track)
                {
                    s.ui.track_offset = i.saturating_sub(l.visible / 2);
                }
            }),
        )
        .child(
            action("next-tracks", "More tracks", size, 26.)
                .child(glyph(&CHEVRON, 13., if down { main() } else { dim() }))
                .on_press(move |s: &mut Studio| {
                    s.ui.track_offset = (first + l.visible).min(total.saturating_sub(l.visible))
                }),
        );
    buttons.child(pages)
}

fn ruler(s: &Studio, l: Layout) -> El {
    let w = l.timeline();
    let start = s.ui.start;
    let span = s.ui.beats;
    let bar = (w / span as f32) * 4.;
    let step = if bar > 38. {
        1
    } else if bar > 18. {
        2
    } else {
        ((44. / bar).ceil() as usize).next_power_of_two()
    };
    let first = (start / 4.).floor() as usize / step * step;
    let mut r = panel(w, l.ruler, c(0x1d1d22))
        .key("ruler")
        .cursor(Cursor::Crosshair)
        .help("Click to seek · Drag to loop · Shift for fine steps")
        .clip_rounded(0.)
        .on_drag(|s: &mut Studio, d, tx| {
            tx.instant();
            s.ruler_drag(d)
        });
    let p = s.timeline();
    let x = (((p.loop_start - start) / span) as f32 * w).max(0.);
    let end = (((p.loop_end - start) / span) as f32 * w).min(w);
    if end > x {
        let fill = if p.looping { accent() } else { c(0x6c6668) };
        r = r.child(panel(end - x, 3., fill).radius(1.).absolute(x, 4.));
        for pos in [x, end - 3.] {
            r = r.child(panel(3., 7., fill).absolute(pos, 4.));
        }
    }
    for i in (first..=((start + span) / 4.).ceil() as usize).step_by(step) {
        let x = ((i as f64 - start / 4.) as f32 * bar).round();
        if x < -1. || x > w - 13. {
            continue;
        }
        let bold = i % 4 == 0;
        let color = if bold { main() } else { sub() };
        r = r
            .child(
                txt(
                    (i + 1).to_string(),
                    11.5,
                    if bold { 660. } else { 490. },
                    color,
                )
                .absolute(x + 5., l.ruler - 20.),
            )
            .child(panel(1., 8., if bold { sub() } else { dim() }).absolute(x, l.ruler - 8.));
    }
    r.child(rule(0., l.ruler - 1., w, 1.))
}

fn track(s: &Studio, t: &Track, index: usize, l: Layout, selected: bool, muted: bool) -> El {
    let id = t.id;
    let w = l.rail;
    let h = l.track_h;
    let color = lane(t.color);
    let fg = if muted { dim() } else { main() };
    let bg = if selected {
        tint(color, 0.088)
    } else {
        surface()
    };
    let mut row = panel(w, h, bg)
        .key(format!("lane-{id}"))
        .child(rule(0., h - 1., w, 1.));
    if selected {
        row = row.child(panel(3., h - 1., color).absolute(0., 0.));
    }
    let compact = l.compact;
    let icon = if t.patch.graph.is_some() {
        &GRID
    } else {
        instrument(t.patch.instrument)
    };
    let icon_d = if compact { 21. } else { 29. };
    let x = if compact { 7. } else { 12. };
    let icon_fg = if muted { dim() } else { color };
    let name_x = if l.tiny {
        7.
    } else {
        x + icon_d + if compact { 4. } else { 9. }
    };
    let button_w = if compact { 20. } else { 23. };
    let meter_w = if compact { 3. } else { 15. };
    let button_x = w - 2. * button_w - meter_w - 8.;
    let name_w = button_x - name_x - 3.;
    let show_sub = h >= 43. && !compact;
    let mut select = el()
        .size(button_x - 1., h - 1.)
        .key(format!("track-{id}"))
        .role("button")
        .label(format!("{} · {}", t.name, voice_name(t)))
        .focusable(true)
        .focus_ring(1.5, -1., color)
        .cursor(Cursor::Pointer)
        .hover(main().alpha(0.05))
        .on_press(move |s: &mut Studio| {
            let _ = s.select(Some(id), None, None, None);
            s.selection.notes.clear();
            s.ui.clip_focus = false;
        })
        .on_double_press(move |s: &mut Studio| {
            let _ = s.select(Some(id), None, None, Some(Panel::Sound));
        })
        .on_secondary_press(move |s: &mut Studio, _, _| {
            let _ = s.select(Some(id), None, None, None);
            s.open(Modal::Track);
        });
    if !l.tiny {
        select = select.child(
            panel(
                icon_d,
                icon_d,
                if compact {
                    clear()
                } else {
                    tint(icon_fg, 0.078)
                },
            )
            .radius(6.)
            .center()
            .child(glyph(icon, if compact { 17. } else { 19. }, icon_fg))
            .absolute(x, (h - icon_d) * 0.5),
        );
    }
    let y = if show_sub { h / 2. - 16. } else { h / 2. - 8. };
    select = select.child(
        txt(&t.name, if compact { 12. } else { 13.5 }, 620., fg)
            .w(name_w)
            .absolute(name_x, y),
    );
    if show_sub {
        select = select.child(
            label(voice_name(t), 11., if selected { sub() } else { dim() })
                .w(name_w)
                .absolute(name_x, y + 17.),
        );
    }
    row = row.child(select.absolute(0., 0.));
    for (i, (code, on)) in [("M", t.muted), ("S", t.solo)].into_iter().enumerate() {
        let help = match (i, on) {
            (0, false) => "Mute",
            (0, true) => "Unmute",
            (_, false) => "Solo",
            _ => "Clear solo",
        };
        let bg = if on {
            if i == 0 { red() } else { c(0xffd47c) }
        } else {
            if selected {
                base().alpha(0.5)
            } else {
                raised()
            }
        };
        row = row.child(
            action(
                format!("{}-{id}", if i == 0 { "mute" } else { "solo" }),
                &format!("{help} {}", t.name),
                button_w,
                button_w,
            )
            .radius(5.)
            .fill(bg)
            .child(txt(code, 11., 660., if on { ink() } else { sub() }))
            .on_press(move |s: &mut Studio| s.toggle_channel(id, i == 1))
            .absolute(button_x + i as f32 * (button_w + 3.), (h - button_w) * 0.5),
        );
    }
    if !compact {
        row = row.child(
            live::vertical(s, index, h - 15., if muted { dim() } else { color })
                .absolute(w - 13., 7.),
        );
    }
    row
}

fn clip_card(
    s: &Studio,
    t: &Track,
    cx: &Clip,
    (w, h): (f32, f32),
    selected: bool,
    track_muted: bool,
    proposed: bool,
) -> El {
    let p = s.project();
    let take = s.recording.as_ref().filter(|take| take.clip == cx.id);
    let recorded = take.map_or(&[][..], |take| take.notes.as_slice());
    let count = cx.notes.len() + recorded.len();
    let muted = track_muted || cx.muted;
    let color = lane(t.color);
    let (bg, fg, stroke) = if muted {
        (c(0x27272e), dim(), c(0x44444a))
    } else if selected {
        (color, ink(), main().alpha(0.95))
    } else {
        (tint(color, 0.123), color, c(0x1a1a1e).mix(color, 0.26))
    };
    let edge = if take.is_some() {
        red()
    } else if proposed {
        lilac()
    } else {
        stroke
    };
    let mut card = panel(w, h, bg)
        .key(format!("clip-{}", cx.id))
        .radius(5.)
        .clip_rounded(5.)
        .role("group")
        .label(if cx.audio.is_some() {
            format!("{} · Audio · {:.2} s", cx.name, cx.length * 60. / p.bpm)
        } else {
            format!("{} · {} · {} beats", cx.name, note_count(count), cx.length)
        })
        .border(if selected || proposed { 1.6 } else { 1. }, edge)
        .hover_brightness(1.17)
        .cursor(Cursor::Grab);
    let label_h = if w > 38. && h >= 30. { 16. } else { 2. };
    if label_h > 2. {
        card = card.child(
            txt(&cx.name, 11.5, if selected { 680. } else { 600. }, fg)
                .w(w - 13.)
                .absolute(7., 2.),
        );
    }
    if (count > 0 || cx.audio.is_some()) && w > 6. {
        let inset = if w > 17. { 5. } else { 2. };
        let plot_w = w - inset * 2.;
        let plot_h = (h - label_h - 4.).max(3.);
        let shape = if cx.audio.is_some() {
            super::audio::miniature(p, cx, plot_w, plot_h, fg)
        } else if let Some(sample) = p.sampler(t)
            && t.patch.instrument == Instrument::Sampler
            && recorded.is_empty()
            && cx.notes.len() == 1
            && cx.notes[0].length > cx.length * 0.6
        {
            waveform(
                sample,
                plot_w,
                plot_h,
                fg,
                t.patch.sample_start,
                t.patch.sample_end,
            )
        } else {
            miniature(cx, recorded, plot_w, plot_h, fg)
        };
        card = card.child(
            canvas(shape)
                .size(plot_w, plot_h)
                .absolute(inset, label_h)
                .inert(),
        );
    }
    if selected && w > 25. {
        card = card.child(
            panel(2., (h - 18.).max(7.), fg.alpha(0.65))
                .radius(1.)
                .absolute(w - 5., 9.)
                .cursor(Cursor::ResizeEw),
        );
    }
    card
}

fn miniature(c: &Clip, take: &[NoteInput], w: f32, h: f32, color: Color) -> Shape {
    let notes = c
        .notes
        .iter()
        .copied()
        .map(NoteInput::from)
        .chain(take.iter().copied());
    let lo = notes.clone().map(|n| n.pitch).min().unwrap_or(0);
    let hi = notes.clone().map(|n| n.pitch).max().unwrap_or(lo);
    let range = (hi - lo).max(1) as f32;
    let mut shape = Shape::new();
    let thickness = (h * 0.14).clamp(1.5, 3.2);
    for n in notes.step_by((c.notes.len() + take.len()).div_ceil(600).max(1)) {
        let x = (n.start / c.length) as f32 * w;
        let y = if hi == lo {
            h * 0.45
        } else {
            (hi - n.pitch) as f32 / range * (h - thickness - 1.).max(0.)
        };
        let width = ((n.length / c.length) as f32 * w - 0.6)
            .max(1.8)
            .min(w - x + 0.1);
        shape = shape.rounded_rect(
            [x, y, width.max(0.), thickness],
            0.6,
            color.alpha(0.53 + n.velocity * 0.42),
        );
    }
    shape
}

pub fn waveform(sample: &Sample, w: f32, h: f32, color: Color, start: f32, end: f32) -> Shape {
    let mut shape = Shape::new();
    let n = (w / 2.).floor().clamp(2., 1024.) as usize;
    let len = sample.frame_count();
    for i in 0..n {
        let at = |j: usize| ((start + (end - start) * j as f32 / n as f32) * len as f32) as usize;
        let a = at(i).min(len);
        let b = at(i + 1).min(len).max(a);
        let peak = if sample.disk.is_some() {
            sample.peaks(a..b).height()
        } else {
            sample.frames[a..b]
                .iter()
                .step_by((b - a).div_ceil(32).max(1))
                .map(|f| f[0].abs().max(f[1].abs()))
                .fold(0f32, f32::max)
        }
        .sqrt()
        .min(1.);
        let height = (h * peak).max(1.);
        shape = shape.rect(
            [
                i as f32 * w / n as f32,
                (h - height) / 2.,
                (w / n as f32 - 0.5).max(0.8),
                height,
            ],
            color,
        );
    }
    shape
}
