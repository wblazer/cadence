use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Tool {
    #[default]
    Draw,
    Line,
    Point,
    Erase,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Draw => "Draw",
            Self::Line => "Line",
            Self::Point => "Point",
            Self::Erase => "Erase",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::Draw => "Pencil · Drag freely over a passage · Shift draws a straight line",
            Self::Line => "Ramp across a span in either direction · Alt bypasses snap",
            Self::Point => {
                "Add or move points · Ctrl-drag vertically for fine control · Right-click removes"
            }
            Self::Erase => "Remove a point · Drag to reset just this range",
        }
    }
}

pub(in crate::ui) struct Settings {
    pub(super) hover: Option<(Lane, f32, f32)>,
    midi: Tool,
    track: Tool,
    free: bool,
    pencil_grid: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hover: None,
            midi: Tool::Draw,
            track: Tool::Point,
            free: false,
            pencil_grid: false,
        }
    }
}

impl Settings {
    pub(in crate::ui) fn hint(&self, panel: Panel) -> Option<&'static str> {
        match panel {
            Panel::Automation => Some(self.track.help()),
            Panel::Notes if matches!(self.hover, Some((Lane::Midi(..), ..))) => Some(
                "Shift draws a line · Ctrl fine-tunes a point · Right-drag resets a range · Alt bypasses snap",
            ),
            _ => None,
        }
    }

    pub(super) fn snap(&self, tool: Tool) -> bool {
        if tool == Tool::Draw {
            self.pencil_grid
        } else {
            !self.free
        }
    }
}

impl Canvas {
    pub(super) fn tool(self, s: &Studio) -> Tool {
        match self.lane {
            Lane::Midi(..) => s.ui.curves.midi,
            Lane::Track(..) => s.ui.curves.track,
        }
    }

    pub(in crate::ui) fn tools(self, s: &Studio, w: f32) -> El {
        let active = self.tool(s);
        let snap = s.ui.curves.snap(active);
        let color = accent_for(s);
        let mut tools = row().h(24.).gap(2.);
        let icon = w >= 310.;
        let bw = if icon {
            55.
        } else {
            ((w - 82.) / 4.).floor().min(51.)
        };
        for tool in [Tool::Draw, Tool::Line, Tool::Point, Tool::Erase] {
            let fg = if active == tool { color } else { sub() };
            let mut button = action(format!("curve-{tool:?}"), tool.help(), bw, 23.)
                .fill(if active == tool {
                    color.alpha(0.15)
                } else {
                    clear()
                })
                .gap(4.);
            if icon && tool == Tool::Draw {
                button = button.child(glyph(&PENCIL, 12., fg));
            }
            tools = tools.child(button.child(txt(tool.name(), 11., 620., fg)).on_press(
                move |s: &mut Studio| match self.lane {
                    Lane::Midi(..) => s.ui.curves.midi = tool,
                    Lane::Track(..) => s.ui.curves.track = tool,
                },
            ));
        }
        tools = tools.child(
            action(
                "curve-snap",
                "Toggle snap · Alt bypasses · Right-click for grid",
                44.,
                23.,
            )
            .fill(raised())
            .child(txt(
                if snap {
                    grid_name(self.grid)
                } else {
                    "Free".into()
                },
                11.,
                600.,
                if snap { main() } else { sub() },
            ))
            .on_press(move |s: &mut Studio| {
                if active == Tool::Draw {
                    s.ui.curves.pencil_grid = !snap;
                } else {
                    s.ui.curves.free = snap;
                }
            })
            .on_secondary_press_local(|s: &mut Studio, _, _| s.open(Modal::Snap)),
        );
        if matches!(self.lane, Lane::Midi(..)) {
            tools = tools.child(
                action(
                    "curve-clear",
                    &format!("Clear {} in this clip only", self.lane.name()),
                    25.,
                    23.,
                )
                .child(glyph(&TRASH, 13., sub()))
                .on_press(move |s: &mut Studio| self.clear(s)),
            );
        }
        tools
    }
}
