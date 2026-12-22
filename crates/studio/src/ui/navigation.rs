use super::{Studio, layout::Layout};
use cadence_core::{Command, Panel};
use rune::{Drag, El, Key, KeyEvent, Phase, PointerButton, WheelEvent};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Navigation {
    pan: Option<Pan>,
    restore: Option<(f64, f64)>,
    row_scroll: f32,
    pub hovered: bool,
}

#[derive(Clone, Copy)]
struct Pan {
    start: f64,
    row: usize,
    follow: bool,
}

impl Studio {
    pub(super) fn pan_hint(&self) -> &'static str {
        let end = self.timeline().length;
        if self.ui.beats >= end - 1e-6 {
            if self.project().tracks.len() > self.ui.live.layout.get().visible {
                "The whole song fits. Wheel to scroll tracks. Click Back or + to pan time again."
            } else {
                "All tracks and the whole song fit. Click Back or + to zoom in, then pan time."
            }
        } else if self.ui.start <= 1e-6 {
            "At the start. Wheel down over clips or middle-drag left to see later bars."
        } else if self.ui.start + self.ui.beats >= end - 1e-6 {
            "At the end. Wheel up over clips or middle-drag right to see earlier bars."
        } else {
            "Wheel over clips for time or track names for rows. Middle-drag to pan both."
        }
    }

    pub(crate) fn panning(&self) -> bool {
        self.ui.navigation.pan.is_some()
    }

    pub(super) fn cancel_pan(&mut self) {
        if let Some(origin) = self.ui.navigation.pan.take() {
            self.ui.start = origin.start;
            self.ui.track_offset.set(origin.row);
            self.ui.follow = origin.follow;
        }
    }

    fn pan_drag(&mut self, d: &Drag, l: Layout) {
        if d.cancelled() {
            self.cancel_pan();
            return;
        }
        if d.phase == Phase::Down && !self.hand_editing() {
            self.ui.navigation.pan = Some(Pan {
                start: self.ui.start,
                row: l.offset(self),
                follow: self.ui.follow,
            });
            self.ui.navigation.row_scroll = 0.;
        }
        let Some(origin) = self.ui.navigation.pan else {
            return;
        };
        self.pan_time(origin.start, d.dx, l);
        self.scroll_to(origin.row, (-d.dy / l.track_h).round() as isize, l);
        if d.phase == Phase::Up {
            self.ui.navigation.pan = None;
        }
    }

    fn pan_time(&mut self, origin: f64, pixels: f32, l: Layout) {
        let start = origin - pixels as f64 * self.ui.beats / l.timeline() as f64;
        let start = start.clamp(0., (self.timeline().length - self.ui.beats).max(0.));
        if start != self.ui.start {
            self.ui.start = start;
            self.ui.follow = false;
        }
    }

    fn scroll_to(&mut self, origin: usize, delta: isize, l: Layout) {
        self.ui.track_offset.set(
            origin
                .saturating_add_signed(delta)
                .min(self.project().tracks.len().saturating_sub(l.visible)),
        );
    }

    fn scroll_rows(&mut self, rows: f32, l: Layout) {
        let accumulated = self.ui.navigation.row_scroll + rows;
        let step = accumulated.trunc() as isize;
        let first = l.offset(self);
        self.scroll_to(first, step, l);
        self.ui.navigation.row_scroll = if step != 0 && self.ui.track_offset.get() == first {
            0.
        } else {
            accumulated - step as f32
        };
    }

    fn navigate_wheel(&mut self, e: WheelEvent, l: Layout) {
        if e.cancelled || self.hand_editing() {
            return;
        }
        let dominant = if e.dx.abs() > e.dy.abs() { e.dx } else { e.dy };
        if e.mods.ctrl || e.mods.cmd {
            let factor = e.ticks.filter(|n| *n != 0.).map_or_else(
                || (-dominant as f64 / 200.).exp(),
                |ticks| 1.2f64.powf(-f64::from(ticks)),
            );
            self.zoom(factor, anchor(e.x, l));
            return;
        }
        let vertical = self.project().tracks.len() > l.visible;
        let horizontal = self.ui.beats < self.timeline().length;
        let precise = (e.precise || e.touch) && !e.notch;
        if e.mods.shift {
            self.pan_time(self.ui.start, dominant, l);
        } else if vertical && (precise || e.x < l.rail || !horizontal) {
            let rows = if precise {
                -e.dy / l.track_h
            } else {
                -e.ticks.unwrap_or(e.dy / 40.)
            };
            self.scroll_rows(rows, l);
            if e.dx.abs() > e.dy.abs() * 0.1 {
                self.pan_time(self.ui.start, e.dx, l);
            }
        } else {
            self.pan_time(self.ui.start, dominant, l);
        }
    }

    pub(super) fn zoom(&mut self, factor: f64, anchor: f64) {
        let length = self.timeline().length;
        let beats = (self.ui.beats * factor).clamp(0.25f64.min(length), length);
        if self.ui.beats != beats {
            self.ui.follow = false;
            self.ui.start =
                (self.ui.start + (self.ui.beats - beats) * anchor).clamp(0., length - beats);
            self.ui.beats = beats;
        }
    }

    pub(super) fn toggle_fit(&mut self) {
        let length = self.timeline().length;
        if self.ui.beats >= length - 1e-6 {
            let (start, span) = self
                .ui
                .navigation
                .restore
                .take()
                .filter(|(_, span)| *span < length - 1e-6)
                .unwrap_or_else(|| {
                    let span = (length / 2.).clamp(0.25, 64.);
                    (self.status.beat - span / 2., span)
                });
            self.ui.beats = span.min(length);
            self.ui.start = start.clamp(0., length - self.ui.beats);
            self.ui.follow = false;
        } else {
            self.ui.navigation.restore = Some((self.ui.start, self.ui.beats));
            self.ui.start = 0.;
            self.ui.beats = length;
        }
    }

    pub(super) fn toggle_follow(&mut self) {
        self.ui.follow = !self.ui.follow;
        if self.ui.follow {
            self.follow_playhead();
        }
    }

    pub(super) fn go_home(&mut self) {
        self.act(Command::Seek { beat: 0. });
        self.follow_playhead();
    }

    pub(crate) fn follow_playhead(&mut self) -> bool {
        let beat = self.song_beat();
        let span = self.ui.beats;
        if beat >= self.ui.start && beat < self.ui.start + span {
            return false;
        }
        let page = (beat / span).floor() * span;
        let start = page.clamp(0., (self.timeline().length - span).max(0.));
        let changed = self.ui.start != start;
        self.ui.start = start;
        changed
    }
}

fn anchor(x: f32, l: Layout) -> f64 {
    if x < l.rail {
        0.5
    } else {
        ((x - l.rail) / l.timeline()).clamp(0., 1.) as f64
    }
}

pub(super) fn arrangement(widget: El, l: Layout) -> El {
    navigable(
        widget.on_hover_change(|s: &mut Studio, inside, _| s.ui.navigation.hovered = inside),
        l,
        false,
    )
}

pub(super) fn curve(widget: El, l: Layout) -> El {
    navigable(widget, l, true)
}

fn navigable(widget: El, l: Layout, time_only: bool) -> El {
    let offset = if time_only { l.rail } else { 0. };
    widget
        .pointer_buttons([PointerButton::Middle])
        .on_drag(move |s: &mut Studio, d, tx| {
            if tx.button() == PointerButton::Middle {
                tx.instant();
                let mut drag = *d;
                if time_only {
                    drag.dy = 0.;
                }
                s.pan_drag(&drag, l);
            }
        })
        .on_wheel(move |s: &mut Studio, mut e, tx| {
            tx.instant();
            e.x += offset;
            e.mods.shift |= time_only;
            s.navigate_wheel(e, l);
            true
        })
        .on_magnify(move |s: &mut Studio, e, tx| {
            tx.instant();
            if !e.cancelled && !s.hand_editing() {
                s.zoom(
                    1. / (1. + e.delta as f64).max(0.01),
                    anchor(e.x + offset, l),
                );
            }
            true
        })
}

pub(super) fn key(s: &mut Studio, k: &KeyEvent) -> bool {
    if s.ui.modal.is_some()
        || s.hand_editing()
        || s.selection.panel == Panel::Grid
        || k.mods.ctrl
        || k.mods.cmd
        || k.mods.alt
    {
        return false;
    }
    let l = s.ui.live.layout.get();
    match &k.key {
        Key::Text(t) if t == "=" || t == "+" => s.zoom(0.5, 0.5),
        Key::Text(t) if t == "-" => s.zoom(2., 0.5),
        Key::Text(t) if t == "0" => s.toggle_fit(),
        Key::Text(t) if t == "\\" => s.toggle_follow(),
        Key::Text(t) if t == "[" => s.pan_time(s.ui.start, l.timeline() * 0.75, l),
        Key::Text(t) if t == "]" => s.pan_time(s.ui.start, -l.timeline() * 0.75, l),
        _ => return false,
    }
    true
}
