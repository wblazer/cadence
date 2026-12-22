use super::*;

pub struct Gesture {
    view: Canvas,
    tool: Tool,
    revision: u64,
    snap: bool,
    anchor: Point,
    hit: Option<Point>,
    stroke: Vec<Point>,
    pub(super) tip: Point,
}

pub(super) fn editable(s: &mut Studio) -> bool {
    if s.recording.is_some() || s.input.take.is_some() {
        s.error("Finish recording before drawing curves");
    } else if s.session.variation().is_some() {
        s.error("Keep or discard the take before drawing curves");
    } else if !s.launcher.active() && s.ui.modal.is_none() && !s.midi_input.performing() {
        return true;
    }
    false
}

impl Canvas {
    pub(super) fn clear(self, s: &mut Studio) {
        if !s.hand_editing() && editable(s) && self.active(s) {
            let edit = match self.lane {
                Lane::Midi(clip, controller) => Edit::PerformanceRange {
                    clip,
                    controller,
                    start: 0.,
                    end: self.length,
                    points: Vec::new(),
                },
                Lane::Track(track, param) => Edit::Automate {
                    track,
                    param,
                    points: Vec::new(),
                },
            };
            s.edit(format!("Clear {}", self.lane.name()), vec![edit]);
        }
    }

    fn active(self, s: &Studio) -> bool {
        match self.lane {
            Lane::Midi(id, cc) => {
                s.selection.panel == Panel::Notes
                    && s.ui.roll.controller == Some(cc)
                    && s.selection.clip == Some(id)
                    && s.session
                        .project()
                        .clip(id)
                        .is_some_and(|(_, c)| c.audio.is_none())
            }
            Lane::Track(id, p) => {
                s.selection.panel == Panel::Automation
                    && s.selection.track == Some(id)
                    && s.ui.param == p
                    && s.session.project().track(id).is_some()
            }
        }
    }

    pub(super) fn nearest(self, p: &Project, x: f32, y: f32) -> Option<Point> {
        let distance = |p: Point| (self.x(p.beat) - x).hypot(self.y(p.value) - y);
        self.lane
            .source(p)
            .events(
                self.time((x - 9.).clamp(0., self.w)),
                self.time((x + 9.).clamp(0., self.w)),
            )
            .map(|p| (distance(p), p))
            .filter(|(d, _)| *d <= 9.)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, p)| p)
    }

    pub(super) fn cursor(self, x: f32, y: f32, snap: bool) -> Point {
        let raw = self.time(x.clamp(0., self.w));
        let beat = if snap {
            (raw / self.grid).round() * self.grid
        } else {
            raw
        };
        let mut pos = 1. - (y - self.pad()) / self.usable();
        if matches!(
            self.lane,
            Lane::Midi(_, Controller::Bend) | Lane::Track(_, Param::Pan | Param::Gain)
        ) {
            let target = if matches!(self.lane, Lane::Midi(..)) {
                (pos * 4.).round() / 4.
            } else {
                0.5
            };
            if (pos - target).abs() * self.usable() <= 2. {
                pos = target;
            }
        }
        Point {
            beat: beat.clamp(self.start, (self.start + self.span).min(self.length)),
            value: self.lane.value(pos),
        }
    }

    pub(super) fn drag(self, s: &mut Studio, d: &Drag, secondary: bool) {
        if d.phase == Phase::Down {
            if s.hand_editing() || !self.active(s) || !editable(s) {
                return;
            }
            let tool = if secondary {
                Tool::Erase
            } else if d.press_mods.shift {
                Tool::Line
            } else if d.press_mods.ctrl || d.press_mods.cmd {
                Tool::Point
            } else {
                self.tool(s)
            };
            let hit = matches!(tool, Tool::Point | Tool::Erase)
                .then(|| self.nearest(s.session.project(), d.x, d.y))
                .flatten();
            let snap = s.ui.curves.snap(tool) && !d.press_mods.alt;
            let anchor = self.cursor(d.x, d.y, snap);
            s.ui.auto_drag = Some(Gesture {
                view: self,
                tool,
                revision: s.session.revision(),
                snap,
                anchor,
                hit,
                stroke: vec![anchor],
                tip: hit.unwrap_or(anchor),
            });
        }
        let Some(mut g) = s.ui.auto_drag.take() else {
            return;
        };
        if d.cancelled()
            || g.view.lane != self.lane
            || g.revision != s.session.revision()
            || !g.view.active(s)
            || !editable(s)
        {
            s.ui.value_tip = None;
            s.cancel_preview();
            return;
        }
        let p = s.session.project();
        let point = g.pointer(p, d);
        if point != g.tip || d.phase == Phase::Down {
            let edit = g.update(p, point);
            g.tip = point;
            s.ui.value_tip = Some(g.view.readout(p, point));
            if let Some(edit) = edit {
                s.trial(&[edit]);
            } else {
                s.cancel_preview();
            }
        }
        if d.phase == Phase::Up {
            s.end_trial(&format!("{} · {}", self.lane.name(), g.tool.name()), d);
        } else {
            s.ui.auto_drag = Some(g);
        }
    }
}

impl Gesture {
    fn pointer(&self, project: &Project, d: &Drag) -> Point {
        let view = self.view;
        let mut p = view.cursor(d.x, d.y, self.snap);
        let source = view.lane.source(project);
        if self.tool == Tool::Point {
            let fine = d.press_mods.ctrl || d.press_mods.cmd;
            let anchor = self.hit.unwrap_or(self.anchor);
            if let Some(hit) = self.hit {
                if d.dx.abs() <= 2. || fine {
                    p.beat = hit.beat;
                } else {
                    p.beat = view.cursor(view.x(hit.beat) + d.dx, d.y, self.snap).beat;
                    if let Source::Midi(..) = source {
                        if p.beat < hit.beat {
                            if let Some(prev) = source.events(0., hit.beat.next_down()).next_back()
                            {
                                p.beat = p.beat.max((prev.beat + MIN_BEAT).min(hit.beat));
                            }
                        } else if let Some(next) =
                            source.events(hit.beat.next_up(), view.length).next()
                        {
                            p.beat = p.beat.min((next.beat - MIN_BEAT).max(hit.beat));
                        }
                    }
                }
                p.value = if d.dy == 0. {
                    hit.value
                } else {
                    view.cursor(0., view.y(hit.value) + d.dy, false).value
                };
            }
            if fine {
                let base = self.hit.map_or_else(|| source.at(anchor.beat), |q| q.value);
                p.beat = anchor.beat;
                p.value = match view.lane {
                    Lane::Midi(_, Controller::Bend) => (base - d.dy.round()).clamp(-8192., 8191.),
                    Lane::Midi(..) => (base - (d.dy / 3.).round()).clamp(0., 127.),
                    Lane::Track(..) => view.lane.value(view.lane.position(base) - d.dy * 0.001),
                };
            }
            if matches!(view.lane, Lane::Midi(..)) && p.beat == view.length {
                p.beat = (view.length - MIN_BEAT).max(0.);
            }
        }
        p
    }

    fn update(&mut self, project: &Project, p: Point) -> Option<Edit> {
        let source = self.view.lane.source(project);
        if self.tool == Tool::Point {
            if Some(p) == self.hit {
                return None;
            }
            return source.adjust(self.hit, Some(p));
        }
        let erase = self.tool == Tool::Erase;
        if erase {
            if let Source::Track(track, param) = source
                && track.curve(param).is_none()
            {
                return None;
            }
            if p.beat == self.anchor.beat {
                return self.hit.and_then(|p| source.adjust(Some(p), None));
            }
        }
        if self.tool == Tool::Draw {
            let lo = self
                .stroke
                .partition_point(|q| q.beat < p.beat.min(self.tip.beat));
            let hi = self
                .stroke
                .partition_point(|q| q.beat <= p.beat.max(self.tip.beat));
            if p.beat == self.tip.beat {
                self.stroke[lo] = p;
            } else if p.beat > self.tip.beat {
                self.stroke.splice(lo + 1..hi, [p]);
            } else {
                self.stroke.splice(lo..hi - 1, [p]);
            }
        } else {
            self.stroke.clear();
            if p.beat != self.anchor.beat {
                self.stroke.push(self.anchor);
            }
            self.stroke.push(p);
            self.stroke.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        }
        let mut dab;
        let path = if self.stroke.len() > 1 {
            &self.stroke[..]
        } else {
            let width = if self.snap {
                self.view.grid
            } else {
                self.view.span * 5. / f64::from(self.view.w)
            };
            dab = [p, p];
            dab[1].beat = (p.beat + width).min(self.view.length);
            if dab[1].beat == p.beat {
                dab[0].beat = (p.beat - width).max(0.);
            }
            &dab
        };
        Some(source.paint(path, self.view.length, erase))
    }
}
