use super::*;
use crate::ui::automation::{Canvas, Lane};

pub(super) const BAR: f32 = 27.;

const CONTROLLERS: [Controller; 5] = [
    Controller::Bend,
    Controller::Modulation,
    Controller::Expression,
    Controller::Brightness,
    Controller::Pressure,
];

impl Studio {
    pub(crate) fn show_performance(&mut self, controller: Controller) {
        if self.clip().is_some_and(|c| c.audio.is_none()) && !self.hand_editing() {
            self.show_panel(Panel::Notes);
            if self.using_steps() {
                self.ui.drum_steps = false;
            }
            self.ui.roll.controller = Some(controller);
        }
    }
}

impl Roll {
    pub(super) fn curve(&self, s: &Studio) -> Option<Canvas> {
        Some(Canvas {
            lane: Lane::Midi(self.clip, s.ui.roll.controller?),
            start: self.start,
            span: self.span,
            length: self.length,
            grid: self.grid,
            w: self.width(),
            h: self.velocities,
        })
    }

    pub(super) fn tabs(&self, s: &Studio, clip: &Clip) -> El {
        let active = s.ui.roll.controller;
        let color = accent_for(s);
        let w = self.w;
        let tiny = w < 540.;
        let (labels, widths) = if w >= 930. {
            (
                [
                    "Velocity",
                    "Pitch bend",
                    "Mod · CC1",
                    "Expression · CC11",
                    "Brightness · CC74",
                    "Pressure",
                ],
                [66., 85., 83., 126., 124., 75.],
            )
        } else if w >= 690. {
            (
                [
                    "Vel",
                    "Bend",
                    "Mod CC1",
                    "Expr CC11",
                    "Bright CC74",
                    "Pressure",
                ],
                [41., 51., 69., 76., 87., 71.],
            )
        } else {
            (
                ["Vel", "Bend", "Mod", "Expr", "Bright", "Press"],
                if tiny {
                    [32., 42., 37., 38., 47., 43.]
                } else {
                    [36., 46., 42., 43., 50., 46.]
                },
            )
        };
        let mut x = 4.;
        let mut bar = panel(w, BAR, surface()).clip_rounded(0.);
        if !tiny {
            x = self.keys.min(if w < 690. { 41. } else { 52. });
            bar = bar.child(txt("MIDI", 10.5, 700., dim()).absolute((x - 26.) * 0.5, 7.));
        }
        for (i, lane) in std::iter::once(None)
            .chain(CONTROLLERS.map(Some))
            .enumerate()
        {
            let key = lane.map_or("Velocity", |cc| Lane::Midi(clip.id, cc).name());
            let has_data = lane.is_some_and(|cc| {
                clip.performance
                    .iter()
                    .any(|p| cc.get(p.state) != cc.get(Expression::default()))
            });
            let selected = lane == active;
            let mut tab = action(
                format!("midi-lane-{i}"),
                &format!("{key} · This MIDI clip only"),
                widths[i],
                23.,
            )
            .fill(if selected { color.alpha(0.13) } else { clear() })
            .child(txt(
                labels[i],
                11.,
                if selected { 670. } else { 540. },
                if selected { color } else { sub() },
            ))
            .on_press(move |s: &mut Studio| s.ui.roll.controller = lane);
            if has_data {
                tab = tab.child(panel(4., 4., color).radius(2.).absolute(widths[i] - 6., 3.));
            }
            bar = bar.child(tab.absolute(x, 2.));
            x += widths[i];
        }
        if let Some(view) = self.curve(s) {
            let width = (w - x - 3.).min(310.);
            bar = bar.child(view.tools(s, width).absolute(w - width - 2., 2.));
        } else if w - x >= 250. {
            bar = bar.child(
                txt("Drag stems   ·   Shift draws a ramp", 11., 500., dim()).absolute(w - 202., 7.),
            );
        }
        bar
    }

    pub(super) fn scale(&self, cc: Controller) -> El {
        let bend = cc == Controller::Bend;
        let labels = if bend {
            ["+2 st", "0", "−2 st"]
        } else {
            ["127", "64", "0"]
        };
        let mut scale = panel(self.keys, self.velocities, surface());
        for (i, text) in labels.iter().enumerate() {
            if i == 1 && self.velocities < 50. {
                continue;
            }
            let y = 2. + (self.velocities - 17.) * i as f32 * 0.5;
            scale = scale.child(
                panel(self.keys, 13., clear())
                    .center()
                    .child(txt(*text, 10.5, 580., sub()))
                    .absolute(0., y),
            );
        }
        scale
    }
}
