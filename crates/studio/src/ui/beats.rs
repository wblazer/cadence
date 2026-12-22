mod pads;
mod touch;

#[cfg(test)]
mod tests;

use super::{controls, icons, live, style::*};
use crate::Studio;
use cadence_core::{Clip, Command, Edit, MIN_BEAT, Note, NoteInput, Side};
use rune::{Cursor, El, Live, Phase, Shape, canvas, el};
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub struct Editor {
    nav: RefCell<Navigation>,
    lights: Lights,
    stroke: Option<touch::Stroke>,
    strength: bool,
    keyboard: bool,
    wheel: f32,
}

impl Editor {
    pub fn editing(&self) -> bool {
        self.stroke.is_some()
    }
}

#[derive(Default)]
struct Navigation {
    clip: u64,
    pads: Vec<u8>,
    bar: usize,
    top: usize,
    lane: usize,
    column: usize,
    part: usize,
    selection: Option<(u64, u8, u64)>,
    captured: usize,
}

impl Navigation {
    fn show_lane(&mut self, lane: usize, visible: usize) {
        self.lane = lane;
        self.top = self.top.min(lane).max((lane + 1).saturating_sub(visible));
    }

    fn scroll(&mut self, amount: isize, visible: usize) {
        self.top = self
            .top
            .saturating_add_signed(amount)
            .min(self.pads.len() - visible);
        self.lane = self.lane.clamp(self.top, self.top + visible - 1);
    }
}

#[derive(Clone, Copy, Default)]
struct Grid {
    id: u64,
    start: f64,
    length: f64,
    swing: f32,
    snap: f64,
    bar: usize,
    bars: usize,
    origin: f64,
    span: f64,
    group: usize,
    step: f64,
    columns: usize,
    stride: usize,
    keys: f32,
    width: f32,
    head: f32,
    ruler: f32,
    row: f32,
    rows: usize,
}

impl Grid {
    fn new(s: &Studio, clip: &Clip, w: f32, h: f32) -> Self {
        let keys = if w < 640. {
            100.
        } else if w < 825. {
            116.
        } else {
            134.
        };
        let head = if h < 147. {
            0.
        } else if h < 200. {
            32.
        } else {
            37.
        };
        let ruler = if head == 0. {
            23.
        } else if h < 200. {
            19.
        } else {
            23.
        };
        let space = (h - head - ruler - 4.).max(1.);
        let steps = (4. / s.ui.grid).round() as usize;
        let quarters = match steps {
            3 | 6 | 12 => 12,
            0..=16 => 16,
            _ => steps.next_multiple_of(4).min(64),
        };
        let mut nav = s.ui.beat_editor.nav.borrow_mut();
        let recording = s.recording.as_ref().filter(|take| take.clip == clip.id);
        let baseline = s
            .session
            .variation()
            .and_then(|_| s.session.original().clip(clip.id));
        let mut used = [false; 128];
        for n in clip
            .notes
            .iter()
            .chain(baseline.into_iter().flat_map(|(_, c)| &c.notes))
        {
            used[n.pitch as usize] = true;
        }
        for n in recording.into_iter().flat_map(|take| &take.notes) {
            used[n.pitch as usize] = true;
        }
        let opening = nav.clip != clip.id || nav.pads.is_empty();
        if opening {
            *nav = Navigation {
                clip: clip.id,
                pads: vec![36, 38, 42, 39, 37, 46, 41, 70, 51, 49, 56, 75],
                ..Default::default()
            };
        }
        for p in 0..=127u8 {
            if used[p as usize] && !nav.pads.contains(&p) {
                nav.pads.push(p);
            }
        }
        if opening {
            nav.pads.sort_by_key(|&p| !used[p as usize]);
        }
        let target = if h < 200. { 21. } else { 25. };
        let rows = ((space / target).floor() as usize).clamp(3, nav.pads.len());
        let p = s.project();
        let first = p.measure(clip.start).index;
        let bars = (p.bars_until(clip.start + clip.length) - first).max(1);
        let selected = s
            .selection
            .notes
            .first()
            .and_then(|id| clip.notes.iter().find(|n| n.id == *id));
        let selection = selected.map(|n| (n.id, n.pitch, n.start.to_bits()));
        let focus = s.ui.beat_editor.stroke.is_none() && nav.selection != selection;
        if focus {
            nav.selection = selection;
            if let Some(n) = selected {
                nav.bar = p.measure(clip.start + n.start).index - first;
            }
        }
        nav.bar = nav.bar.min(bars - 1);
        let bar = p.measure(p.bar_start(first + nav.bar));
        let start = bar.start.max(clip.start);
        let span = bar.end - start;
        let mut group = (bar.pulse() * quarters as f64 * 0.25).round().max(1.) as usize;
        while group * usize::from(bar.numerator) > 256 {
            group /= 2;
        }
        let step = bar.pulse() / group as f64;
        let columns = ((span / step - 1e-9).ceil() as usize).max(1);
        let stride = (s.ui.grid / step).round().max(1.) as usize;
        let g = Self {
            id: clip.id,
            start: clip.start,
            length: clip.length,
            swing: s.project().swing,
            snap: s.ui.grid,
            bars,
            bar: nav.bar,
            origin: start - clip.start,
            span,
            group,
            step,
            columns,
            stride: if (step * stride as f64 - s.ui.grid).abs() < 1e-8 {
                stride
            } else {
                1
            },
            keys,
            width: w - keys - 25.,
            head,
            ruler,
            row: space / rows as f32,
            rows,
        };
        if focus
            && let Some(note) = selected
            && let Some(i) = nav.pads.iter().position(|p| *p == note.pitch)
        {
            nav.show_lane(i, rows);
            nav.column = g.column(note.start).unwrap_or(0);
            nav.part = clip
                .notes
                .iter()
                .take_while(|n| n.id != note.id)
                .filter(|n| n.pitch == note.pitch && g.column(n.start) == Some(nav.column))
                .count();
        }
        let captured = recording.map_or(0, |r| r.notes.len());
        if nav.captured != captured
            && let Some(n) = recording.and_then(|r| r.notes.last())
            && let Some(i) = nav.pads.iter().position(|p| *p == n.pitch)
        {
            nav.show_lane(i, rows);
        }
        nav.captured = captured;
        nav.scroll(0, rows);
        nav.column = nav.column.min(g.last());
        g
    }

    fn subdivision(self) -> f64 {
        self.step
    }

    fn beat(self, column: usize) -> f64 {
        self.origin + column as f64 * self.subdivision()
    }

    fn last(self) -> usize {
        let available = (self.length - self.origin).min(self.span) - MIN_BEAT;
        (((available / self.step) + 1e-9).floor() as usize).min(self.columns - 1)
    }

    fn column(self, start: f64) -> Option<usize> {
        let t = start - self.origin;
        (t >= 0. && t < self.span && start < self.length)
            .then(|| ((t / self.step).round() as usize).min(self.last()))
    }

    fn at(self, x: f32) -> usize {
        ((x / self.cell()).floor() as usize).min(self.last())
    }

    fn cell(self) -> f32 {
        self.width / self.columns as f32
    }

    fn bounds(self, column: usize) -> (f32, f32) {
        let cell = self.cell();
        let gap = (cell * 0.09).clamp(1., 4.);
        let gutter = (gap * 2.2).min(cell * 0.26);
        let pad = |i: usize| {
            if i.is_multiple_of(self.group) {
                gutter / 2.
            } else {
                gap / 2.
            }
        };
        let x = (column as f32 * cell + pad(column)).round();
        let end = ((column + 1) as f32 * cell - pad(column + 1)).round();
        (x, (end - x).max(1.))
    }

    fn part(self, x: f32, count: usize) -> usize {
        let (start, w) = self.bounds(self.at(x));
        (((x - start) / w * count as f32) as usize).min(count.saturating_sub(1))
    }

    fn height(self) -> f32 {
        self.row * self.rows as f32
    }

    fn heard(self, column: usize) -> f64 {
        self.swing_time(self.beat(column))
    }

    fn swing_time(self, local: f64) -> f64 {
        let t = self.start + local;
        let grid = (4. * t).round();
        if grid as i64 & 1 != 0 && (grid - 4. * t).abs() < 0.25 {
            t + f64::from(self.swing) * 0.15
        } else {
            t
        }
    }

    fn new_hit(self, pitch: u8, column: usize, velocity: f32) -> Option<NoteInput> {
        let start =
            self.origin + ((self.beat(column) - self.origin) / self.snap).round() * self.snap;
        if self.column(start) != Some(column) {
            return None;
        }
        let length =
            (self.length.min(self.origin + self.span) - start).min(self.subdivision() * 0.9);
        (length >= MIN_BEAT && self.swing_time(start) < self.start + self.length).then_some(
            NoteInput {
                id: 0,
                pitch,
                start,
                length,
                velocity,
            },
        )
    }

    fn seek(self, s: &mut Studio, column: usize) {
        s.act(Command::Seek {
            beat: self.start + self.beat(column),
        });
    }
}

struct Lights {
    view: Cell<Grid>,
    playing_bar: Cell<Option<usize>>,
    overview: Cell<(usize, usize, f32)>,
    needle: Live<[f32; 2]>,
    step: Live<[f32; 2]>,
    phrase: Live<[f32; 2]>,
    hover: Live<[f32; 2]>,
}

const HIDDEN: [f32; 2] = [-4096., 0.];

impl Default for Lights {
    fn default() -> Self {
        Self {
            view: Cell::default(),
            playing_bar: Cell::default(),
            overview: Cell::default(),
            needle: Live::new(HIDDEN),
            step: Live::new(HIDDEN),
            phrase: Live::new(HIDDEN),
            hover: Live::new(HIDDEN),
        }
    }
}

pub fn update(s: &Studio) -> bool {
    let lights = &s.ui.beat_editor.lights;
    let g = lights.view.get();
    if Some(g.id) != s.selection.clip {
        return false;
    }
    light(s, g);
    let t = s.status.beat - g.start;
    let playing = (s.status.playing && (0. ..g.length).contains(&t)).then(|| {
        s.timeline()
            .measure(s.status.beat)
            .index
            .saturating_sub(s.timeline().measure(g.start).index)
    });
    let previous = lights.playing_bar.replace(playing);
    if let Some(next) = playing
        && next != g.bar
        && Some(next) != previous
        && s.ui.beat_editor.stroke.is_none()
        && (s.recording.is_some() || s.ui.follow && previous.is_none_or(|bar| bar == g.bar))
    {
        s.ui.beat_editor.nav.borrow_mut().bar = next;
        return true;
    }
    false
}

fn light(s: &Studio, g: Grid) {
    let lights = &s.ui.beat_editor.lights;
    let local = s.status.beat - g.start;
    let t = local - g.beat(0);
    let (first, count, w) = lights.overview.get();
    let bar = s.timeline().measure(s.status.beat);
    let origin = bar.start.max(g.start);
    let progress = bar.index as f64 - (s.timeline().measure(g.start).index + first) as f64
        + (s.status.beat - origin) / (bar.end - origin).max(MIN_BEAT);
    lights.phrase.set(
        if (0. ..count as f64).contains(&progress) && (0. ..g.length).contains(&local) {
            [progress as f32 * w, 0.]
        } else {
            HIDDEN
        },
    );
    if (0. ..g.span).contains(&t) && local < g.length {
        lights
            .needle
            .set([(t as f32 * g.width / g.span as f32).round(), 0.]);
        let column = (t / g.subdivision()).floor() as usize;
        let active = (0..=column).rev().find(|&i| s.status.beat >= g.heard(i));
        lights
            .step
            .set(active.map_or(HIDDEN, |i| [i as f32 * g.cell(), 0.]));
    } else {
        lights.needle.set(HIDDEN);
        lights.step.set(HIDDEN);
    }
}

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let Some(clip) = s.clip() else {
        return super::piano::view(s, w, h);
    };
    let g = Grid::new(s, clip, w, h);
    let editor = &s.ui.beat_editor;
    let lights = &editor.lights;
    if lights.view.get().id != g.id {
        lights.hover.set(HIDDEN);
        lights.playing_bar.set(None);
    }
    lights.view.set(g);
    let nav = editor.nav.borrow();
    let top = g.head + g.ruler;
    let mut body = panel(w, h, c(0x1c1c21))
        .key("steps")
        .clip_rounded(0.)
        .on_wheel(move |s: &mut Studio, wheel, tx| {
            tx.instant();
            if s.ui.beat_editor.stroke.is_none() {
                let editor = &mut s.ui.beat_editor;
                let nav = editor.nav.get_mut();
                let along = wheel.dx.abs() > wheel.dy.abs();
                editor.wheel -= if along { wheel.dx } else { wheel.dy };
                if editor.wheel.abs() < 16. {
                    tx.live_only();
                    return true;
                }
                let by = editor.wheel.signum() as isize;
                editor.wheel = 0.;
                if wheel.mods.shift || along {
                    nav.bar = nav.bar.saturating_add_signed(by).min(g.bars - 1);
                } else {
                    nav.scroll(by, g.rows);
                }
            }
            true
        });
    if g.head > 0. {
        body = body.child(header(s, clip, g, w, nav.pads[nav.lane]).absolute(0., 0.));
    }
    body = body
        .child(pager(g).absolute(0., 0.))
        .child(ruler(g).absolute(g.keys, g.head))
        .child(pads::rows(s, g, &nav).absolute(0., top))
        .child(pads::matrix(s, clip, g, &nav).absolute(g.keys, top))
        .child(pads::scrollbar(g, &nav).absolute(w - 24., top));
    if g.head > 0. {
        let swing = s.project().swing;
        let knob = el()
            .key("beat-swing")
            .size(g.keys, g.ruler)
            .center()
            .child(txt(
                format!("Swing  {:.0}%", swing * 100.),
                11.,
                560.,
                sub(),
            ));
        let widget = if s.session.variation().is_none() && s.recording.is_none() {
            controls::scrub(knob, controls::Control::Swing, swing)
                .help("Song swing · Drag up or down · Double-click to reset")
        } else {
            knob
        };
        body = body.child(widget.absolute(0., g.head));
    }
    light(s, g);
    let tall = g.height() + g.ruler;
    body.child(
        el().size(g.width, tall)
            .absolute(g.keys, g.head)
            .clip_rounded(0.)
            .inert()
            .child(
                panel(g.cell(), tall, main().alpha(0.08))
                    .absolute(0., 0.)
                    .live_offset(&lights.step),
            )
            .child(live::cursor(tall, &lights.needle, false)),
    )
}

fn pager(g: Grid) -> El {
    let h = if g.head == 0. { g.ruler } else { g.head };
    let name = if g.keys > 110. && g.bars < 100 {
        format!("Bar {} / {}", g.bar + 1, g.bars)
    } else {
        format!("{} / {}", g.bar + 1, g.bars)
    };
    let mut bar = el().size(g.keys, h).child(
        action("beat-cue", "Cue this bar", g.keys - 46., h - 2.)
            .child(txt(name, 11.5, 640., main()).max_w(g.keys - 47.))
            .on_press(move |s: &mut Studio| g.seek(s, 0))
            .absolute(23., 1.),
    );
    for (key, name, icon, x, index) in [
        (
            "beat-prev",
            "Previous bar · Page Up",
            &icons::BACK,
            0.,
            g.bar.saturating_sub(1),
        ),
        (
            "beat-next",
            "Next bar · Page Down",
            &icons::NEXT,
            g.keys - 23.,
            (g.bar + 1).min(g.bars - 1),
        ),
    ] {
        let color = if index == g.bar { line() } else { main() };
        bar = bar.child(
            action(key, name, 23., h - 2.)
                .child(glyph(icon, 16., color))
                .on_press(move |s: &mut Studio| s.ui.beat_editor.nav.get_mut().bar = index)
                .absolute(x, 1.),
        );
    }
    bar
}

fn tools(s: &Studio, g: Grid, w: f32, pitch: u8) -> (El, f32) {
    if let Some(take) = &s.recording {
        let n = take.notes.len();
        let badge = rune::row()
            .gap(7.)
            .size(254., 25.)
            .center()
            .child(glyph(&icons::DOT, 10., red()))
            .child(txt(format!("{n} captured"), 11.5, 640., red()))
            .child(label("Tap pads to record · R to finish", 11., sub()));
        return (badge, 254.);
    }
    if let Some(v) = s.session.variation() {
        let mut badge = rune::row().gap(7.).size(266., 25.).center();
        if v.side == Side::B {
            badge = badge
                .child(panel(13., 11., clear()).radius(3.).border(1.5, lilac()))
                .child(label("Original", 11., sub()))
                .child(panel(13., 3., lilac()).radius(1.))
                .child(label("Changed", 11., lilac()))
                .child(label("·  Keep to edit", 11., sub()));
        } else {
            badge = badge.child(label("Original · Switch to B to see changes", 11.5, sub()));
        }
        return (badge, 266.);
    }
    let color = pads::color(pitch);
    let strength = s.ui.beat_editor.strength;
    let mut line = rune::row().gap(4.).size(0., 25.).center_y();
    let mut width = 0.;
    let start = g.start + g.beat(0);
    let end = (start + g.span).min(g.start + g.length);
    if w >= 640. && end - start >= 1. / 16. {
        let p = s.project();
        let looping = p.looping && p.loop_start == start && p.loop_end == end;
        let tint = if looping { accent() } else { sub() };
        let label = if looping {
            "Stop looping this bar"
        } else {
            "Loop this bar · Space to play"
        };
        line = line.child(
            action("beat-loop", label, 86., 25.)
                .fill(if looping {
                    accent().alpha(0.15)
                } else {
                    raised()
                })
                .gap(6.)
                .child(glyph(&icons::REPEAT, 14., tint))
                .child(txt("Loop bar", 11.5, 580., tint))
                .on_press(move |s: &mut Studio| {
                    s.edit(
                        if looping {
                            "Disable bar loop"
                        } else {
                            "Loop drum bar"
                        },
                        vec![Edit::Loop {
                            start: Some(start),
                            end: Some(end),
                            enabled: Some(!looping),
                        }],
                    );
                    if !looping && s.project().loop_start == start && s.project().loop_end == end {
                        g.seek(s, 0);
                    }
                }),
        );
        width += 90.;
    }
    let divisions = g.columns / g.stride;
    if divisions > 0 && (divisions as f64 * g.snap - g.span).abs() < 1e-8 {
        let mut n = divisions;
        let mut counts = vec![n];
        while n.is_multiple_of(2) && counts.len() < 3 {
            n /= 2;
            counts.push(n);
        }
        let fill_width = if w < 640. { 75. } else { 96. };
        width += fill_width + 4.;
        line = line.child(el().size(fill_width, 25.).center().child(
            txt(format!("Fill {}", pads::name(pitch)), 11.5, 580., sub()).max_w(fill_width - 2.),
        ));
        for n in counts.into_iter().rev() {
            let name = format!("Add up to {n} evenly spaced hits to this bar · Keep existing hits");
            line = line.child(
                action(format!("beat-fill-{n}"), &name, 30., 25.)
                    .fill(surface().mix(color, 0.12))
                    .child(txt(n.to_string(), 12., 650., color))
                    .on_press(move |s: &mut Studio| touch::fill(s, g, pitch, n)),
            );
            width += 34.;
        }
    }
    width += 106.;
    line = line.w(width).child(el().size(2., 25.)).child(
        action(
            "beat-strength",
            "Paint strength across a row · Alt-drag",
            96.,
            25.,
        )
        .gap(6.)
        .fill(if strength { color } else { raised() })
        .child(glyph(
            &icons::SOUND,
            15.,
            if strength { ink() } else { sub() },
        ))
        .child(txt(
            "Strength",
            11.5,
            610.,
            if strength { ink() } else { main() },
        ))
        .on_press(|s: &mut Studio| s.ui.beat_editor.strength = !s.ui.beat_editor.strength),
    );
    (line, width)
}

fn header(s: &Studio, clip: &Clip, g: Grid, w: f32, pitch: u8) -> El {
    let h = g.head;
    let y = (h - 25.) / 2.;
    let (tools, tools_w) = tools(s, g, w, pitch);
    let x = w - tools_w - 8.;
    let line = panel(w, h, surface())
        .child(rule(0., h - 1., w, 1.))
        .child(tools.absolute(x, y));
    let available = x - g.keys - 9.;
    let count = g.bars.min((available / 31.).floor().max(1.) as usize);
    let first = g.bar.saturating_sub(count / 2).min(g.bars - count);
    let width = (available / count as f32).min(110.);
    let mut strip = el().size(width * count as f32, 25.).clip_rounded(0.);
    let mut levels = vec![[0f32; 16]; count];
    let origin = s.project().measure(g.start).index;
    for note in &clip.notes {
        let t = note.start + g.start;
        let m = s.project().measure(t);
        let start = m.start.max(g.start);
        let at = ((t - start) * 16. / (m.end - start)).floor() as usize;
        if let Some(bar) = levels.get_mut(m.index.wrapping_sub(first + origin)) {
            bar[at.min(15)] = bar[at.min(15)].max(note.velocity);
        }
    }
    let tint = accent_for(s);
    for (i, bar) in levels.iter().enumerate() {
        let index = first + i;
        let selected = g.bar == index;
        let mut dots = Shape::new();
        let step = (width - 12.) / 16.;
        for (j, &level) in bar.iter().enumerate() {
            let height = 1. + 13. * level;
            dots = dots.rect(
                [
                    4. + step * j as f32,
                    20. - height,
                    (step * 0.66).max(0.8),
                    height,
                ],
                if selected { tint } else { dim() },
            );
        }
        strip = strip.child(
            action(
                format!("beat-bar-{index}"),
                &format!("Show bar {}", index + 1),
                width - 4.,
                25.,
            )
            .fill(if selected {
                surface().mix(tint, 0.18)
            } else {
                raised()
            })
            .radius(4.)
            .child(canvas(dots).size(width - 4., 25.).inert())
            .on_press(move |s: &mut Studio| s.ui.beat_editor.nav.get_mut().bar = index)
            .absolute(width * i as f32 + 2., 0.),
        );
    }
    let lights = &s.ui.beat_editor.lights;
    lights.overview.set((first, count, width));
    line.child(
        strip
            .child(live::cursor(25., &lights.phrase, false))
            .absolute(g.keys, y),
    )
}

fn ruler(g: Grid) -> El {
    let mut ticks = el()
        .key("beat-ruler")
        .size(g.width, g.ruler)
        .cursor(Cursor::Pointer)
        .help("Click to cue a step")
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase != Phase::Up {
                let i = g.at(d.x);
                if d.phase == Phase::Down || d.data != i as f32 {
                    g.seek(s, i);
                    d.data = i as f32;
                }
            }
        });
    let group = g.group;
    let label_stride = (24. / (group as f32 * g.cell())).ceil().max(1.) as usize;
    for i in 0..=g.last() {
        let beat = i.is_multiple_of(group);
        if (beat && !(i / group).is_multiple_of(label_stride)) || (!beat && g.cell() < 8.) {
            continue;
        }
        let text = if beat {
            (i / group + 1).to_string()
        } else if group == 4 {
            ["", "e", "&", "a"][i % 4].to_string()
        } else if group == 3 && g.cell() >= 27. {
            ["", "trip", "let"][i % 3].to_string()
        } else if g.cell() >= 13. && (i * 2).is_multiple_of(group) {
            "&".into()
        } else {
            "·".into()
        };
        let color = if beat {
            main()
        } else if i.is_multiple_of(g.stride) {
            dim()
        } else {
            c(0x63626b)
        };
        ticks = ticks.child(
            el().size(g.cell(), g.ruler)
                .center()
                .inert()
                .child(txt(
                    text,
                    if beat { 12. } else { 10.5 },
                    if beat { 690. } else { 510. },
                    color,
                ))
                .absolute(i as f32 * g.cell(), 0.),
        );
    }
    ticks
}
