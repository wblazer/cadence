use super::*;
use rune::{Color, PointerButton};

impl Canvas {
    pub(super) fn x(self, beat: f64) -> f32 {
        ((beat - self.start) / self.span) as f32 * self.w
    }

    pub(super) fn time(self, x: f32) -> f64 {
        self.start + self.span * f64::from(x / self.w)
    }

    pub(super) fn pad(self) -> f32 {
        (self.h * 0.12).clamp(4., 10.)
    }

    pub(super) fn usable(self) -> f32 {
        (self.h - 2. * self.pad()).max(1.)
    }

    pub(super) fn y(self, value: f32) -> f32 {
        self.pad() + (1. - self.lane.position(value)) * self.usable()
    }

    pub(super) fn readout(self, project: &Project, point: Point) -> String {
        let origin = match self.lane.source(project) {
            Source::Midi(clip, _) => clip.start,
            Source::Track(..) => 0.,
        };
        format!(
            "{}   {}   ·   {:.3} b   ·   {}",
            self.lane.name(),
            self.lane.format(point.value),
            point.beat,
            project.stamp(origin + point.beat)
        )
    }

    fn hover(self, s: &Studio) -> Option<Point> {
        if let Some(g) = &s.ui.auto_drag {
            return Some(g.tip);
        }
        let (lane, x, y) = s.ui.curves.hover?;
        if lane != self.lane || x > self.w || y > self.h || s.hand_editing() || s.ui.modal.is_some()
        {
            return None;
        }
        let p = s.project();
        if let Some(q) = self.nearest(p, x, y) {
            return Some(q);
        }
        let beat = self.time(x).clamp(0., self.length);
        Some(Point {
            beat,
            value: self.lane.source(p).at(beat),
        })
    }

    pub(in crate::ui) fn readout_bar(self, s: &Studio, bar: El) -> El {
        let Some(point) = self.hover(s) else {
            return bar;
        };
        let text = self.readout(s.project(), point);
        let w = (text.chars().count() as f32 * 6.6 + 22.).min(self.w);
        bar.child(
            panel(w, 24., base())
                .center()
                .child(txt(text, 11.5, 620., main()).max_w(w - 10.))
                .absolute(self.w - w, 0.)
                .inert(),
        )
    }

    fn path(self, source: Source, color: Color, mut shape: Shape) -> Shape {
        let steps = matches!(source, Source::Midi(..));
        let mut path = vec![[0., self.y(source.at(self.start))]];
        let mut dots = Vec::new();
        let end = self.start + self.span;
        let mut events = source.events(self.start, end).peekable();
        while let Some(p) = events.next() {
            let x = self.x(p.beat);
            let y = self.y(p.value);
            if steps {
                path.push([x, path.last().unwrap()[1]]);
            }
            path.push([x, y]);
            let (mut min, mut max, mut last) = (y, y, y);
            while let Some(q) = events.next_if(|q| self.x(q.beat).floor() == x.floor()) {
                last = self.y(q.value);
                min = min.min(last);
                max = max.max(last);
            }
            if min != max {
                shape = shape.rect([x, min, 1., max - min], color);
                path.push([x, last]);
            }
            dots.push([x, last]);
        }
        path.push([self.w, self.y(source.at(end))]);
        let floor = if matches!(
            self.lane,
            Lane::Midi(_, Controller::Bend) | Lane::Track(_, Param::Pan)
        ) {
            self.y(0.)
        } else {
            self.h
        };
        for pair in path.windows(2) {
            let ([xa, ya], [xb, yb]) = (pair[0], pair[1]);
            let mut x = xa;
            while x < xb {
                let y = ya + (yb - ya) * (x - xa) / (xb - xa);
                let w = if ya == yb { xb - x } else { (xb - x).min(2.) };
                shape = shape.rect([x, y.min(floor), w, (floor - y).abs()], color.alpha(0.11));
                x += w;
            }
        }
        shape = shape.stroke(path, 1.8, color);
        let mut last = -12.;
        for (index, [x, y]) in dots.iter().copied().enumerate() {
            if x - last > 9. && dots.get(index + 1).is_none_or(|p| p[0] - x > 9.) {
                shape = shape
                    .rounded_rect([x - 4.5, y - 4.5, 9., 9.], 4.5, base())
                    .rounded_rect([x - 3.25, y - 3.25, 6.5, 6.5], 3.25, color);
            }
            last = x;
        }
        shape
    }

    pub(in crate::ui) fn graph(self, s: &Studio, color: Color) -> El {
        let source = self.lane.source(s.project());
        let (key, offset, empty) = match source {
            Source::Midi(clip, cc) => (
                "performance",
                clip.start,
                !clip
                    .performance
                    .iter()
                    .any(|p| cc.get(p.state) != cc.get(Expression::default())),
            ),
            Source::Track(t, param) => ("automation-canvas", 0., t.curve(param).is_none()),
        };
        let mut chart = panel(self.w, self.h, c(0x1b1b20))
            .key(key).clip_rounded(0.).role("group").label(self.lane.name())
            .help("Shift draws a line · Ctrl fine-tunes a point · Alt bypasses snap · Right-drag resets a range")
            .cursor(Cursor::Crosshair)
            .pointer_buttons([PointerButton::Secondary])
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                self.drag(s, d, tx.button() == PointerButton::Secondary);
            })
            .on_hover_change(|s: &mut Studio, inside, _| {
                if !inside { s.ui.curves.hover = None; }
            })
            .on_pointer_move_local(move |s: &mut Studio, e, tx| {
                if e.pressing { tx.live_only(); }
                else { tx.instant(); s.ui.curves.hover = Some((self.lane, e.x, e.y)); }
            });
        let mut shape = Shape::new();
        for i in 0..=4 {
            let y = self.y(self.lane.value(i as f32 * 0.25));
            shape = shape.rect(
                [0., y, self.w, 1.],
                main().alpha(if i == 2 { 0.17 } else { 0.06 }),
            );
        }
        let min = 10. * self.span / f64::from(self.w);
        if self.grid >= min {
            let first = (self.start / self.grid).ceil() as usize;
            let last = ((self.start + self.span) / self.grid).floor() as usize;
            for i in first..=last {
                shape = shape.rect(
                    [self.x(i as f64 * self.grid).round(), 0., 1., self.h],
                    main().alpha(0.035),
                );
            }
        }
        for tick in
            super::super::music_grid::ticks(s.timeline(), self.start + offset, self.span, min)
        {
            shape = shape.rect(
                [self.x(tick.beat - offset).round(), 0., 1., self.h],
                main().alpha(if tick.pulse == 0 { 0.16 } else { 0.055 }),
            );
        }
        if s.session.variation().is_some_and(|v| v.side == Side::B) {
            let original = s.session.original();
            if match self.lane {
                Lane::Midi(id, _) => original.clip(id).is_some(),
                Lane::Track(id, _) => original.track(id).is_some(),
            } {
                shape = self.path(self.lane.source(original), lilac().alpha(0.43), shape);
            }
        }
        shape = self.path(source, if empty { color.alpha(0.53) } else { color }, shape);
        if let Some(p) = self.hover(s) {
            let x = self.x(p.beat);
            let y = self.y(p.value);
            shape = shape
                .rect([x, 0., 1., self.h], main().alpha(0.45))
                .rect([0., y, self.w, 1.], main().alpha(0.21))
                .rounded_rect([x - 5., y - 5., 10., 10.], 5., main())
                .rounded_rect([x - 3., y - 3., 6., 6.], 3., color);
        }
        chart = chart.child(canvas(shape).size(self.w, self.h).absolute(0., 0.).inert());
        if empty && self.hover(s).is_none() {
            let hint = match self.tool(s) {
                Tool::Draw => "Drag to draw · Shift for line",
                Tool::Line => "Drag to draw a line",
                Tool::Point => "Click to set a point",
                Tool::Erase => "Nothing to erase · Try Draw",
            };
            chart = chart.child(
                panel(198., 22., base().alpha(0.9))
                    .radius(6.)
                    .center()
                    .child(txt(hint, 11.5, 550., sub()))
                    .absolute((self.w - 198.) / 2., (self.h - 22.) / 2.)
                    .inert(),
            );
        }
        chart
    }
}
