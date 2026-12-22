use super::*;
use rune::{PointerButton, WheelEvent};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rows {
    pub top: f32,
    pub count: f32,
}

impl Rows {
    fn new(top: f32, count: f32, len: usize) -> Self {
        let count = count.clamp(1., len as f32);
        Self {
            top: top.clamp(0., len as f32 - count),
            count,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Window {
    start: f64,
    span: f64,
    rows: Rows,
    auto_rows: bool,
    follow: bool,
}

#[derive(Clone)]
pub(super) struct Roll {
    pub w: f32,
    pub h: f32,
    pub keys: f32,
    pub ruler: f32,
    pub velocities: f32,
    pub tabs: f32,
    pub pitches: Arc<[u8]>,
    pub rows: Rows,
    pub clip: u64,
    pub length: f64,
    pub start: f64,
    pub span: f64,
    pub grid: f64,
    pub kit: bool,
}

impl Roll {
    pub fn new(s: &Studio, clip: &Clip, w: f32, h: f32) -> Self {
        let kit = s
            .track()
            .is_some_and(|t| t.patch.instrument == Instrument::Kit && t.patch.graph.is_none());
        let ruler = 24.;
        let midi = s.ui.roll.controller.is_some();
        let tabs = if midi || s.ui.roll.large_velocity || !clip.performance.is_empty() {
            performance::BAR
        } else {
            0.
        };
        let velocities = if midi {
            (h * 0.49).round().min(h - ruler - tabs - 16.)
        } else if s.ui.roll.large_velocity {
            (h * 0.4).clamp(39., 162.).round()
        } else {
            (h * 0.18).clamp(30., 59.).round()
        };
        let usable = (h - ruler - tabs - velocities).max(1.);
        let source = s.session.project().clip(clip.id).map_or(clip, |(_, c)| c);
        let pitches = s.ui.roll.guide.pitches(source, kit);
        let rows = if let Some(rows) = s.ui.roll.rows {
            Rows::new(rows.top, rows.count, pitches.len())
        } else if kit {
            let count = (usable / 13.).floor().max(4.);
            Rows::new(pitches.len() as f32 - count, count, pitches.len())
        } else {
            let center = pitches.partition_point(|&p| i32::from(p) > s.ui.center_pitch);
            let span = source
                .notes
                .iter()
                .map(|n| n.pitch)
                .max()
                .unwrap_or(0)
                .saturating_sub(source.notes.iter().map(|n| n.pitch).min().unwrap_or(0));
            let row_min = if midi {
                6.
            } else if s.ui.roll.guide.folded() {
                11.
            } else {
                9.
            };
            let count = (usable / 15.)
                .floor()
                .clamp(4., 40.)
                .max((span as f32 + 3.).min((usable / row_min).floor()));
            Rows::new(
                center as f32 - ((count - 1.) * 0.5).floor(),
                count,
                pitches.len(),
            )
        };
        let span = s.ui.note_beats.min(clip.length).max(MIN_BEAT);
        Self {
            w,
            h,
            keys: if kit { 68. } else { 52. },
            ruler,
            velocities,
            tabs,
            pitches,
            rows,
            clip: clip.id,
            length: clip.length,
            start: s.ui.note_start.clamp(0., (clip.length - span).max(0.)),
            span,
            grid: s.ui.grid.min(clip.length),
            kit,
        }
    }

    fn current(s: &Studio) -> Option<Self> {
        let c = s.clip().filter(|c| c.audio.is_none())?;
        let l = s.ui.live.layout.get();
        Some(Self::new(
            s,
            c,
            (l.w - l.rack_w()).max(100.),
            l.dock_body().max(96.),
        ))
    }

    pub fn width(&self) -> f32 {
        self.w - self.keys
    }
    pub fn height(&self) -> f32 {
        self.h - self.ruler - self.tabs - self.velocities
    }
    pub fn row(&self) -> f32 {
        self.height() / self.rows.count
    }
    pub fn x(&self, beat: f64) -> f32 {
        ((beat - self.start) / self.span) as f32 * self.width()
    }
    pub fn time(&self, x: f32) -> f64 {
        self.start + f64::from(x / self.width()) * self.span
    }
    pub fn pitch(&self, y: f32) -> u8 {
        let y = y.clamp(0., (self.height() - 0.01).max(0.));
        let row = (self.rows.top + y / self.row()).floor() as usize;
        self.pitches[row.min(self.pitches.len() - 1)]
    }
    pub fn index(&self, pitch: u8) -> Option<usize> {
        self.pitches.binary_search_by(|p| pitch.cmp(p)).ok()
    }
    pub fn y(&self, pitch: u8) -> Option<f32> {
        let y = (self.index(pitch)? as f32 - self.rows.top) * self.row();
        (y < self.height() && y + self.row() > 0.).then_some(y)
    }
    pub fn visible(&self) -> impl Iterator<Item = (usize, u8, f32)> + '_ {
        let from = self.rows.top.floor() as usize;
        let to = (self.rows.top + self.rows.count).ceil() as usize;
        self.pitches
            .iter()
            .enumerate()
            .take(to)
            .skip(from)
            .map(|(i, &pitch)| (i, pitch, (i as f32 - self.rows.top) * self.row()))
    }
    fn window(&self, s: &Studio) -> Window {
        Window {
            start: self.start,
            span: self.span,
            rows: self.rows,
            auto_rows: s.ui.roll.rows.is_none(),
            follow: s.ui.roll.follow,
        }
    }
    fn set(&self, s: &mut Studio, window: Window) {
        let span = window.span.min(self.length);
        s.ui.note_start = window.start.clamp(0., self.length - span);
        s.ui.note_beats = span;
        s.ui.roll.follow = window.follow;
        s.ui.roll.rows = (!window.auto_rows)
            .then(|| Rows::new(window.rows.top, window.rows.count, self.pitches.len()));
    }
    fn zoom(&self, s: &mut Studio, factor: f64, x: f32, y: f32, vertical: bool) {
        let mut view = self.window(s);
        if vertical {
            view.auto_rows = false;
            let count = (self.rows.count * factor as f32).clamp(2., self.pitches.len() as f32);
            let frac = ((y - self.ruler) / self.height()).clamp(0., 1.);
            view.rows.top += frac * (self.rows.count - count);
            view.rows.count = count;
        } else {
            let span = (self.span * factor).clamp(0.0625f64.min(self.length), self.length);
            let anchor = ((x - self.keys) / self.width()).clamp(0., 1.);
            view.start += (self.span - span) * f64::from(anchor);
            view.span = span;
            view.follow &= span == self.span;
        }
        self.set(s, view);
        s.ui.roll.restore = None;
    }
    fn pan(&self, s: &mut Studio, mut view: Window, dx: f32, dy: f32) {
        view.span = view.span.min(self.length);
        let start = (view.start - view.span * f64::from(dx / self.width()))
            .clamp(0., self.length - view.span);
        view.follow &= start == view.start;
        view.start = start;
        view.auto_rows &= dy == 0.;
        view.rows.top -= dy * view.rows.count / self.height();
        self.set(s, view);
    }
    fn wheel(&self, s: &mut Studio, e: WheelEvent) {
        if e.cancelled || s.hand_editing() || s.ui.modal.is_some() {
            return;
        }
        let dominant = if e.dx.abs() > e.dy.abs() { e.dx } else { e.dy };
        let keys = e.x < self.keys;
        if e.mods.ctrl || e.mods.cmd {
            let factor = e.ticks.filter(|t| *t != 0.).map_or_else(
                || (-dominant as f64 / 200.).exp(),
                |t| 1.2f64.powf(-f64::from(t)),
            );
            self.zoom(s, factor, e.x, e.y, keys || e.mods.shift);
            return;
        }
        let (dx, dy) = if e.mods.shift || e.y >= self.h - self.velocities - self.tabs {
            (dominant, 0.)
        } else if (e.precise || e.touch) && !e.notch {
            (e.dx, e.dy)
        } else if (keys || (self.span >= self.length && e.y >= self.ruler))
            && e.dy.abs() >= e.dx.abs()
        {
            (0., e.ticks.unwrap_or(e.dy / 40.) * self.row() * 2.)
        } else {
            (dominant, 0.)
        };
        self.pan(s, self.window(s), dx, dy);
        s.ui.roll.restore = None;
    }
    fn grab(&self, s: &mut Studio, d: &Drag) {
        if d.phase == Phase::Down && !s.hand_editing() {
            s.ui.piano_drag = Some(Gesture::Pan(self.window(s)));
        }
        let Some(Gesture::Pan(origin)) = s.ui.piano_drag else {
            return;
        };
        if d.cancelled() {
            self.set(s, origin);
        } else {
            self.pan(s, origin, d.dx, d.dy);
            if d.phase == Phase::Up {
                s.ui.roll.restore = None;
            }
        }
        if d.phase == Phase::Up {
            s.ui.piano_drag = None;
        }
    }
    pub fn navigable(&self, widget: El) -> El {
        let drag = self.clone();
        let wheel = self.clone();
        let pinch = self.clone();
        widget
            .pointer_buttons([PointerButton::Middle])
            .on_drag(move |s: &mut Studio, d, tx| {
                if tx.button() == PointerButton::Middle {
                    tx.instant();
                    drag.grab(s, d);
                }
            })
            .on_wheel(move |s: &mut Studio, e, tx| {
                tx.instant();
                wheel.wheel(s, e);
                true
            })
            .on_magnify(move |s: &mut Studio, e, tx| {
                tx.instant();
                if !e.cancelled && !s.hand_editing() && s.ui.modal.is_none() {
                    pinch.zoom(
                        s,
                        1. / (1. + e.delta as f64).max(0.01),
                        e.x,
                        e.y,
                        e.x < pinch.keys,
                    );
                }
                true
            })
    }
    fn frame_rows(&self, pitches: impl Iterator<Item = u8>) -> Rows {
        let mut first = self.pitches.len();
        let mut last = 0;
        for index in pitches.filter_map(|p| self.index(p)) {
            first = first.min(index);
            last = last.max(index);
        }
        if first > last {
            return self.rows;
        }
        let count = ((last - first + 3) as f32).max((self.height() / 22.).floor().clamp(5., 18.));
        Rows::new(
            (((first + last + 1) as f32 - count) * 0.5).floor(),
            count,
            self.pitches.len(),
        )
    }
}

impl Studio {
    pub(crate) fn roll_status(&self) -> Option<serde_json::Value> {
        if self.selection.panel != Panel::Notes || self.using_steps() {
            return None;
        }
        let r = Roll::current(self)?;
        let guide = self.ui.roll.guide;
        Some(serde_json::json!({
            "start":r.start,"beats":r.span,"follow": self.ui.roll.follow,
            "high":r.pitch(0.),"low":r.pitch(r.height()-0.01),
            "reference":guide.reference,"scale":guide.name(),
            "fold":guide.folded(),"velocity_expanded":self.ui.roll.large_velocity,
            "controller":self.ui.roll.controller
        }))
    }

    pub(crate) fn fit_roll(&mut self) {
        let Some(r) = Roll::current(self) else { return };
        if let Some(previous) = self.ui.roll.restore.take() {
            r.set(self, previous);
            return;
        }
        let c = self.clip().unwrap();
        let pitches = c
            .notes
            .iter()
            .map(|n| n.pitch)
            .chain(self.ui.roll.guide.ghosts(self, c).map(|n| n.pitch));
        let rows = r.frame_rows(pitches);
        self.ui.roll.restore = Some(r.window(self));
        r.set(
            self,
            Window {
                start: 0.,
                span: r.length,
                rows,
                auto_rows: false,
                follow: self.ui.roll.follow,
            },
        );
    }

    pub(crate) fn focus_notes(&mut self) {
        let Some(r) = Roll::current(self) else { return };
        let Some(bounds) = self.note_bounds(&r) else {
            return;
        };
        let pad = ((bounds.end - bounds.start) * 0.1).max(r.grid);
        self.ui.roll.restore = Some(r.window(self));
        r.set(
            self,
            Window {
                start: bounds.start - pad,
                span: bounds.end - bounds.start + 2. * pad,
                rows: bounds.rows,
                auto_rows: false,
                follow: false,
            },
        );
    }

    fn note_bounds(&self, r: &Roll) -> Option<Bounds> {
        let c = self.clip()?;
        let ids: HashSet<_> = self.selection.notes.iter().copied().collect();
        let selected = c.notes.iter().filter(|n| ids.contains(&n.id));
        let start = selected.clone().map(|n| n.start).reduce(f64::min)?;
        let end = selected
            .clone()
            .map(|n| n.start + n.length)
            .reduce(f64::max)?;
        let rows = r.frame_rows(selected.map(|n| n.pitch));
        Some(Bounds { start, end, rows })
    }

    pub(in crate::ui) fn reveal_notes(&mut self) {
        let Some(r) = Roll::current(self) else { return };
        let Some(b) = self.note_bounds(&r) else {
            return;
        };
        let mut view = r.window(self);
        if b.start < r.start || b.end > r.start + r.span {
            let pad = (r.span * 0.08).min(((r.span - b.end + b.start) / 2.).max(0.));
            view.start = if b.start < r.start || b.end - b.start > r.span {
                b.start - pad
            } else {
                b.end - r.span + pad
            };
            view.follow = false;
        }
        if let Some(c) = self.clip() {
            let selected: HashSet<_> = self.selection.notes.iter().copied().collect();
            if c.notes
                .iter()
                .filter(|n| selected.contains(&n.id))
                .any(|n| r.y(n.pitch).is_none())
            {
                view.rows = b.rows;
                view.auto_rows = false;
            }
        }
        r.set(self, view);
        self.ui.roll.restore = None;
    }
}

struct Bounds {
    start: f64,
    end: f64,
    rows: Rows,
}

pub(in crate::ui) fn poll(s: &mut Studio, tx: &mut rune::Tx) -> bool {
    if let Some((d, at)) = s.ui.roll.edge {
        let elapsed = at.elapsed();
        if elapsed < touch::INTERVAL {
            tx.wake_after(touch::INTERVAL - elapsed);
            return false;
        }
        s.ui.roll.edge = None;
        if let Some(r) = Roll::current(s)
            && r.scroll_drag(s, &d)
        {
            tx.wake_after(touch::INTERVAL);
            return true;
        }
    }
    follow(s)
}

pub(super) fn follow(s: &mut Studio) -> bool {
    if !s.status.playing
        || !s.ui.roll.follow
        || s.selection.panel != Panel::Notes
        || s.using_steps()
        || s.hand_editing()
        || s.ui.modal.is_some()
        || s.input.take.is_some()
    {
        return false;
    }
    let Some(c) = s.clip().filter(|c| c.audio.is_none()) else {
        return false;
    };
    let beat = s.song_beat() - c.start;
    let span = s.ui.note_beats;
    if beat < 0. || beat >= c.length || (s.ui.note_start..s.ui.note_start + span).contains(&beat) {
        return false;
    }
    s.ui.note_start = ((beat / span).floor() * span).clamp(0., (c.length - span).max(0.));
    true
}
