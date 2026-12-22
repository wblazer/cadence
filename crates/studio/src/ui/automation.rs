use super::{Modal, controls::Control, icons::*, layout::Layout, live, navigation, style::*};
use crate::Studio;
use cadence_core::*;
use rune::{Cursor, Drag, El, Phase, ScrollSpec, Shape, canvas, col, row};

mod data;
mod gesture;
mod graph;
mod toolbar;

#[cfg(test)]
mod tests;

pub(super) use data::Lane;
use data::Source;
pub use gesture::Gesture;
pub(super) use toolbar::Settings;
use toolbar::Tool;

#[derive(Clone, Copy)]
pub(super) struct Canvas {
    pub lane: Lane,
    pub start: f64,
    pub span: f64,
    pub length: f64,
    pub grid: f64,
    pub w: f32,
    pub h: f32,
}

fn points(t: &Track, param: Param) -> &[Point] {
    t.curve(param).map_or(&[], |a| a.points.as_slice())
}

impl Studio {
    pub(super) fn clear_automation(&mut self) {
        if !self.hand_editing()
            && gesture::editable(self)
            && let Some(track) = self.selection.track
        {
            self.edit(
                "Clear automation",
                vec![Edit::Automate {
                    track,
                    param: self.ui.param,
                    points: vec![],
                }],
            );
        }
    }
}

fn rail(s: &Studio, t: &Track, w: f32, h: f32) -> El {
    let color = lane(t.color);
    let mut list = col()
        .w(w - 12.)
        .gap(5.)
        .child(txt(&t.name, 14., 650., color).max_w(w - 26.));
    let half = (w - 31.) * 0.5;
    for pair in Param::ALL.chunks(2) {
        let mut line = row().gap(5.);
        for &param in pair {
            let label = match param {
                Param::Resonance => "Reso",
                Param::Reverb => "Space",
                Param::Gain => "Volume",
                _ => param.name(),
            };
            let active = param == s.ui.param;
            let automated = !points(t, param).is_empty();
            let mut choose = action(format!("auto-{param:?}"), param.name(), half, 24.)
                .fill(if active { color.alpha(0.16) } else { raised() })
                .child(txt(
                    label,
                    if w < 175. { 10.5 } else { 11.5 },
                    590.,
                    if active { color } else { sub() },
                ));
            if automated {
                choose = choose.child(panel(4., 4., color).radius(2.).absolute(half - 8., 4.));
            }
            line = line.child(choose.on_press(move |s: &mut Studio| s.ui.param = param));
        }
        list = list.child(line);
    }
    let count = points(t, s.ui.param).len();
    if count > 0 {
        list = list.child(
            action(
                "auto-clear",
                "Clear automation for this parameter",
                w - 28.,
                27.,
            )
            .gap(6.)
            .child(glyph(&TRASH, 12., sub()))
            .child(txt(format!("Clear {count} points"), 11., 550., sub()))
            .on_press(Studio::clear_automation),
        );
    }
    col()
        .key("automation-controls")
        .size(w, h)
        .fill(surface())
        .padding(10.)
        .scroll(ScrollSpec::default())
        .child(list)
}

pub fn view(s: &Studio, l: Layout) -> El {
    let h = l.dock_body();
    let Some(t) = s.track() else {
        return panel(l.w, h, surface()).center().child(
            titled("add-auto-track", "Add a track", &PLUS, 130., main(), |s| {
                s.open(Modal::AddTrack)
            })
            .fill(raised()),
        );
    };
    let color = lane(t.color);
    let w = l.timeline();
    let height = h - 51.;
    let view = Canvas {
        lane: Lane::Track(t.id, s.ui.param),
        start: s.ui.start,
        span: s.ui.beats,
        length: s.timeline().length,
        grid: s.ui.grid,
        w,
        h: height,
    };
    s.ui.live.motion_width.set(w);
    let mut time = panel(w, 24., surface())
        .key("auto-time")
        .clip_rounded(0.)
        .cursor(Cursor::Pointer)
        .help("Click to cue · Ctrl + wheel zooms · Middle-drag or scroll to pan")
        .on_drag(move |s: &mut Studio, d, _| {
            if !d.cancelled() && !s.hand_editing() {
                s.act(Command::Seek {
                    beat: view.time(d.x).clamp(0., view.length),
                });
            }
        });
    let mut last_label = -100.;
    for tick in super::music_grid::ticks(
        s.timeline(),
        view.start,
        view.span,
        11. * view.span / f64::from(w),
    ) {
        let x = view.x(tick.beat);
        let width = super::music_grid::bar_label_width(tick.bar);
        if tick.pulse == 0 && x - last_label > width.max(42.) && x + width <= w {
            time =
                time.child(txt((tick.bar + 1).to_string(), 11., 570., sub()).absolute(x + 5., 6.));
            last_label = x;
        }
    }
    let mut graph = view.graph(s, color);
    for v in [0., 1.] {
        let y = if v == 0. { height - 19. } else { 4. };
        graph = graph.child(
            txt(view.lane.format(view.lane.value(v)), 10.5, 600., sub())
                .absolute(7., y)
                .inert(),
        );
    }
    let width = if w < 540. { 223. } else { 280. };
    let title = if w < 450. {
        view.lane.name().to_string()
    } else {
        format!("Track   ·   {}", view.lane.name())
    };
    let bar = panel(w, 27., c(0x25252b))
        .child(
            txt(title, 11.5, 640., color)
                .max_w(w - width - 24.)
                .absolute(10., 6.),
        )
        .child(
            view.tools(s, if w < 540. { width + 25. } else { 310. })
                .absolute(w - width, 2.),
        );
    let body = panel(w, h, base())
        .key("track-curves")
        .clip_rounded(0.)
        .child(bar.absolute(0., 0.))
        .child(view.readout_bar(s, time).absolute(0., 27.))
        .child(graph.absolute(0., 51.))
        .child(live::cursor(h - 27., &s.ui.live.motion, false).absolute(0., 27.));
    panel(l.w, h, base())
        .child(rail(s, t, l.rail, h).absolute(0., 0.))
        .child(navigation::curve(body, l).absolute(l.rail, 0.))
}
