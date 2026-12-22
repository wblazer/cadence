use super::*;
use anyhow::{Context, Result, ensure};
use rune::{Cursor, Drag, Phase, Shape, canvas};

#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Tempo,
    Meter,
}

pub(super) struct Editor {
    lane: Lane,
    source: Option<f64>,
    position: TextEdit,
    value: TextEdit,
    ramp: bool,
    page: usize,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            lane: Lane::Tempo,
            source: None,
            position: field("0"),
            value: field(""),
            ramp: false,
            page: 0,
        }
    }
}

fn field(value: impl ToString) -> TextEdit {
    let value = value.to_string();
    let len = value.len();
    let mut input = TextEdit::new(value);
    input.set_selection(0, len);
    input
}

fn decimal(number: f64) -> String {
    let text = format!("{number:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

const ROWS: usize = 4;

impl Lane {
    fn color(self) -> Color {
        match self {
            Self::Tempo => mint(),
            Self::Meter => lilac(),
        }
    }

    fn count(self, p: &Project) -> usize {
        match self {
            Self::Tempo => 1 + p.conductor.tempos().len(),
            Self::Meter => p.conductor.meters().len(),
        }
    }

    fn beat(self, p: &Project, index: usize) -> f64 {
        match self {
            Self::Tempo if index == 0 => 0.,
            Self::Tempo => p.conductor.tempos()[index - 1].beat,
            Self::Meter => p.conductor.meters()[index].beat,
        }
    }

    fn index(self, p: &Project, at: f64) -> usize {
        match self {
            Self::Tempo => {
                usize::from(at > 0.) + p.conductor.tempos().partition_point(|v| v.beat < at)
            }
            Self::Meter => p.conductor.meters().partition_point(|v| v.beat < at),
        }
    }

    fn has(self, p: &Project, at: f64) -> bool {
        let i = self.index(p, at);
        i < self.count(p) && self.beat(p, i) == at
    }
}

impl Editor {
    fn select(p: &Project, lane: Lane, at: f64) -> Self {
        let bar = p.measure(at);
        let i = lane.index(p, at);
        let source = lane.has(p, at).then_some(at);
        let ramp =
            lane == Lane::Tempo && source.is_some() && i > 0 && p.conductor.tempos()[i - 1].ramp;
        let value = match lane {
            Lane::Tempo => {
                if source.is_some() {
                    field(p.bpm_at(at))
                } else {
                    field(decimal(p.bpm_at(at)))
                }
            }
            Lane::Meter => field(format!("{}/{}", bar.numerator, bar.denominator)),
        };
        Self {
            lane,
            source,
            ramp,
            value,
            position: field(at),
            page: i.min(lane.count(p).saturating_sub(1)) / ROWS,
        }
    }

    fn beat(&self, p: &Project) -> Result<f64> {
        let text = self.position.text.trim();
        let at = if let Some(bar) = text.strip_prefix('#') {
            let index: usize = bar.parse().context("Use #1 for the first bar")?;
            p.bar_start(index.checked_sub(1).context("Bars start at #1")?)
        } else {
            text.parse()
                .context("Enter a beat such as 7.5 or a bar such as #3")?
        };
        ensure!(
            (0. ..=p.length).contains(&at),
            "Use a beat from 0 to {}",
            decimal(p.length)
        );
        Ok(at)
    }

    fn edit(&self, p: &Project) -> Result<(Edit, f64)> {
        let beat = self.beat(p)?;
        let value = self.value.text.trim();
        let from = self.source;
        ensure!(
            from == Some(beat) || !self.lane.has(p, beat),
            "A change already exists here. Select its row to edit it."
        );
        let edit = match self.lane {
            Lane::Tempo => {
                let bpm: f64 = value.parse().context("Enter a tempo such as 112.5")?;
                ensure!((30. ..=300.).contains(&bpm), "Use 30–300 BPM");
                if beat == 0. {
                    Edit::Tempo { bpm }
                } else {
                    Edit::TempoPoint {
                        beat,
                        bpm,
                        ramp: Some(self.ramp),
                        from: from.filter(|b| *b > 0.),
                    }
                }
            }
            Lane::Meter => {
                let (n, d) = value.split_once('/').context("Use a meter such as 7/8")?;
                let numerator: u8 = n.trim().parse().context("Enter 1–255 pulses per bar")?;
                let denominator: u8 = d
                    .trim()
                    .parse()
                    .context("Use a power of two such as 4 or 8")?;
                ensure!(
                    numerator > 0 && denominator.is_power_of_two(),
                    "Use 1–255 pulses and a power-of-two denominator"
                );
                Edit::Meter {
                    beat,
                    numerator,
                    denominator,
                    from,
                }
            }
        };
        Ok((edit, beat))
    }
}

impl Studio {
    pub(crate) fn open_conductor(&mut self) {
        self.open(Modal::Conductor);
        if self.ui.modal == Some(Modal::Conductor) {
            self.choose_change(
                Lane::Tempo,
                self.song_beat().clamp(0., self.project().length),
            );
        }
    }

    fn choose_change(&mut self, lane: Lane, beat: f64) {
        self.ui.dialog.conductor = Editor::select(self.project(), lane, beat);
        self.notice = None;
    }

    fn save_change(&mut self) {
        let e = &self.ui.dialog.conductor;
        let lane = e.lane;
        let (edit, beat) = match e.edit(self.project()) {
            Ok(edits) => edits,
            Err(error) => return self.error(error.to_string()),
        };
        let revision = self.session.revision();
        self.edit(
            if lane == Lane::Tempo {
                "Set tempo"
            } else {
                "Set meter"
            },
            vec![edit],
        );
        if self.session.revision() != revision {
            self.choose_change(lane, beat);
        }
    }

    fn new_change(&mut self) {
        let e = &self.ui.dialog.conductor;
        let p = self.project();
        let mut beat = e.beat(p).unwrap_or(self.song_beat());
        while e.lane.has(p, beat) && beat < p.length {
            beat = p.measure(beat).end;
        }
        if beat > p.length || e.lane.has(p, beat) {
            beat = 0.;
            while e.lane.has(p, beat) && beat < p.length {
                beat = (beat + self.ui.grid).min(p.length);
            }
        }
        self.choose_change(e.lane, beat);
    }
}

fn input(s: &Studio, position: bool, w: f32) -> El {
    let e = &s.ui.dialog.conductor;
    let label = if position {
        "Beat or #bar"
    } else if e.lane == Lane::Tempo {
        "BPM"
    } else {
        "Meter"
    };
    let text = if position { &e.position } else { &e.value };
    let entry = text_input(text, TextStyle::new(14., 590.))
        .key(if position { "map-beat" } else { "map-value" })
        .label(label)
        .single_line()
        .color(main())
        .fill(base())
        .radius(6.)
        .focus_ring(1.5, 0., e.lane.color())
        .padding(8.)
        .size(w, 33.)
        .on_edit(move |s: &mut Studio| {
            let e = &mut s.ui.dialog.conductor;
            if position {
                &mut e.position
            } else {
                &mut e.value
            }
        })
        .on_submit(|s: &mut Studio, _| s.save_change());
    col().w(w).gap(4.).child(heading(label)).child(entry)
}

#[derive(Clone, Copy)]
struct Plot {
    width: f32,
    low: f64,
    high: f64,
}

const PLOT: f32 = 91.;
const HEIGHT: f32 = PLOT + 29.;

impl Plot {
    fn y(self, bpm: f64) -> f32 {
        9. + (PLOT - 18.) * ((self.high - bpm) / (self.high - self.low)) as f32
    }

    fn drag(self, s: &mut Studio, d: &Drag) {
        let p = s.project();
        let x = (d.x - 8.).clamp(0., self.width);
        let raw = f64::from(x / self.width) * p.length;
        let snap = (raw / s.ui.grid).round() * s.ui.grid;
        if d.phase == Phase::Down {
            let lane = if d.y > PLOT { Lane::Meter } else { Lane::Tempo };
            let i = lane.index(p, raw);
            let at = (i.saturating_sub(1)..=(i.min(lane.count(p).saturating_sub(1))))
                .filter(|&n| n < lane.count(p))
                .map(|n| lane.beat(p, n))
                .filter(|b| ((b - raw) / p.length).abs() * (self.width as f64) < 8.)
                .min_by(|a, b| (a - raw).abs().total_cmp(&(b - raw).abs()))
                .unwrap_or(snap.min(p.length));
            s.choose_change(lane, at);
        } else if d.phase != Phase::Up && (d.dx.abs() > 2. || d.dy.abs() > 2.) {
            let at = if d.press_mods.alt {
                raw
            } else {
                snap.min(p.length)
            };
            let e = &mut s.ui.dialog.conductor;
            if d.dx.abs() > 2. && !(e.lane == Lane::Tempo && e.source == Some(0.)) {
                e.position = field(decimal(at));
            }
            if e.lane == Lane::Tempo && d.dy.abs() > 2. {
                let frac = ((PLOT - 9. - d.y) / (PLOT - 18.)).clamp(0., 1.);
                e.value = field(
                    (self.low + (self.high - self.low) * f64::from(frac))
                        .round()
                        .clamp(30., 300.),
                );
            }
        }
    }
}

fn overview(s: &Studio, w: f32) -> El {
    let p = s.project();
    let e = &s.ui.dialog.conductor;
    let width = w - 16.;
    let x = |beat: f64| 8. + (beat / p.length) as f32 * width;
    let (min, max) = p
        .conductor
        .tempos()
        .iter()
        .fold((p.bpm, p.bpm), |(lo, hi), pt| {
            (lo.min(pt.bpm), hi.max(pt.bpm))
        });
    let plot = Plot {
        width,
        low: (min - 24.).max(30.),
        high: (max + 24.).min(300.),
    };
    let mut graph = panel(w, HEIGHT, base())
        .key("map-plot")
        .role("group")
        .label("Tempo curve and meter changes")
        .help("Select a point or drag to move it, then Apply. Use the lower lane for meters.")
        .radius(8.)
        .clip_rounded(8.)
        .cursor(Cursor::Crosshair)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            plot.drag(s, d);
        });
    let mut shape = Shape::new().rect([0., PLOT, w, 29.], lilac().alpha(0.09));
    let mut bar = 0;
    while p.bar_start(bar) < p.length {
        let pos = x(p.bar_start(bar)).round();
        shape = shape.rect([pos, 0., 1., PLOT], main().alpha(0.07));
        bar = (bar + 1).max(p.bars_until(p.bar_start(bar) + p.length * 14. / width as f64));
    }
    let mut path = vec![[8., plot.y(p.bpm)]];
    let mut y = path[0][1];
    let mut prev = 8.;
    for v in p.conductor.tempos() {
        let at = x(v.beat);
        if at < prev + 0.75 {
            continue;
        }
        if !v.ramp {
            path.push([at, y]);
        }
        y = plot.y(v.bpm);
        path.push([at, y]);
        shape = shape.rect([at - 2.5, y - 2.5, 5., 5.], mint());
        prev = at;
    }
    path.push([w - 8., y]);
    shape = shape.stroke(path, 1.8, mint());
    let mut markers = Vec::new();
    let mut last_label = -60.;
    let mut last_mark = -1.;
    let mut marker = |at: f32, name: String| {
        if at >= last_label + 52. && at < w - 34. {
            markers.push(
                txt(name, 11.5, 630., lilac())
                    .absolute(at + 4., PLOT + 7.)
                    .inert(),
            );
            last_label = at;
        }
    };
    if p.conductor.meters().first().is_none_or(|v| v.beat > 0.) {
        marker(8., "4/4".into());
    }
    for v in p.conductor.meters() {
        let at = x(v.beat);
        if at < last_mark + 2. {
            continue;
        }
        last_mark = at;
        shape = shape.rect([at, PLOT, 1.5, 29.], lilac());
        marker(at, format!("{}/{}", v.numerator, v.denominator));
    }
    graph = graph.child(canvas(shape).size(w, HEIGHT).inert().absolute(0., 0.));
    for label in markers {
        graph = graph.child(label);
    }
    if let Ok(at) = e.beat(p) {
        let pos = x(at);
        let color = e.lane.color();
        let y = if e.lane == Lane::Tempo {
            plot.y(e
                .value
                .text
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .unwrap_or(p.bpm_at(at))
                .clamp(plot.low, plot.high))
        } else {
            PLOT + 14.
        };
        graph = graph
            .child(
                panel(1., HEIGHT, color.alpha(0.5))
                    .absolute(pos, 0.)
                    .inert(),
            )
            .child(
                panel(11., 11., color)
                    .border(2., base())
                    .radius(6.)
                    .absolute(pos - 5.5, y - 5.5)
                    .inert(),
            );
    }
    s.ui.live.map_width.set(width);
    graph.child(
        panel(1., HEIGHT, main().alpha(0.68))
            .absolute(8., 0.)
            .live_offset(&s.ui.live.map_cursor)
            .inert(),
    )
}

fn events(s: &Studio, w: f32) -> El {
    let e = &s.ui.dialog.conductor;
    let p = s.project();
    let lane = e.lane;
    let count = lane.count(p);
    let page = e.page.min(count.saturating_sub(1) / ROWS);
    let mut items = col().w(w).gap(3.).min_h(137.);
    if count == 0 {
        return items.child(info(
            "4/4 from the first bar. Enter a meter above to change it.",
            w,
        ));
    }
    for i in page * ROWS..((page + 1) * ROWS).min(count) {
        let at = lane.beat(p, i);
        let title = match lane {
            Lane::Meter => {
                let m = p.measure(at);
                format!("{}/{}", m.numerator, m.denominator)
            }
            Lane::Tempo => format!("{} BPM", decimal(p.bpm_at(at))),
        };
        let detail = if i == 0 && at == 0. {
            "Opening"
        } else if lane == Lane::Meter {
            "New bar"
        } else if p.conductor.tempos()[i - 1].ramp {
            "Ramp"
        } else {
            "Step"
        };
        let selected = e.source == Some(at);
        let stamp = p.stamp(at);
        let seconds = clock((p.seconds_at(at) * 10.).round() as u64);
        let label = format!("Edit {title} at {stamp}, beat {}", decimal(at));
        let item = action(format!("map-row-{i}"), &label, w - 38., 30.)
            .px(10.)
            .fill(if selected {
                lane.color().alpha(0.115)
            } else {
                raised().alpha(0.53)
            })
            .child(txt(stamp, 12., 610., main()).w(82.))
            .child(txt(format!("Beat {}", decimal(at)), 11.5, 520., sub()).w((w * 0.22).min(143.)))
            .child(txt(seconds, 11.5, 500., sub()).w(86.))
            .child(txt(title, 12.5, 650., lane.color()).w(95.))
            .child(el().grow(1.))
            .child(txt(detail, 11.5, 560., sub()))
            .on_press(move |s: &mut Studio| s.choose_change(lane, at));
        items = items.child(row().w(w).gap(6.).center_y().child(item).child(tool(
            format!("map-cue-{i}"),
            "Cue this change",
            &PLAY,
            sub(),
            move |s| {
                s.seek(at);
                if !s.status.playing {
                    s.toggle_play();
                }
            },
        )));
    }
    if count > ROWS {
        let pages = count.div_ceil(ROWS);
        items = items.child(
            line_of(w)
                .child(el().grow(1.))
                .child(tool(
                    "map-prev",
                    "Previous changes",
                    &BACK,
                    main(),
                    move |s| s.ui.dialog.conductor.page = page.saturating_sub(1),
                ))
                .child(heading(format!("{} / {pages}", page + 1)))
                .child(tool("map-next", "Next changes", &NEXT, main(), move |s| {
                    s.ui.dialog.conductor.page = (page + 1).min(pages - 1)
                })),
        );
    }
    items
}

pub(super) fn view(s: &Studio, w: f32) -> El {
    let p = s.project();
    let e = &s.ui.dialog.conductor;
    let lane = e.lane;
    let tempo = lane == Lane::Tempo;
    let beat = e.beat(p).ok();
    let adding = e.source.is_none() || (tempo && e.source == Some(0.) && beat != Some(0.));
    let can_remove = e.source.is_some_and(|at| at > 0. || !tempo);
    let mut header = line_of(w);
    for (kind, key, name) in [
        (Lane::Tempo, "map-tempo", "Tempo"),
        (Lane::Meter, "map-meter", "Meter"),
    ] {
        header = header.child(option(
            key,
            name,
            73.,
            lane == kind,
            kind.color(),
            move |s| {
                s.choose_change(kind, beat.unwrap_or(s.song_beat()));
            },
        ));
    }
    let duration = clock((p.seconds_at(p.length) * 10.).round() as u64);
    header = header
        .child(el().grow(1.))
        .child(heading(format!(
            "{} bars   ·   {duration}",
            p.bars_until(p.length)
        )))
        .child(el().grow(1.))
        .child(tool(
            "map-play",
            "Play or pause",
            if s.status.playing { &PAUSE } else { &PLAY },
            main(),
            Studio::toggle_play,
        ))
        .child(tool(
            "map-click",
            "Toggle metronome",
            &CLOCK,
            if p.metronome { accent() } else { sub() },
            |s| {
                s.edit(
                    "Metronome",
                    vec![Edit::Metronome {
                        enabled: !s.project().metronome,
                    }],
                );
            },
        ));
    let mut middle = line_of(w)
        .child(input(s, true, (w * 0.21).min(137.)))
        .child(input(s, false, 86.));
    if tempo {
        let mut options = row().gap(4.);
        for (ramp, key, label) in [(false, "map-step", "Step"), (true, "map-ramp", "Ramp")] {
            options = options.child(option(key, label, 58., e.ramp == ramp, mint(), move |s| {
                s.ui.dialog.conductor.ramp = ramp
            }));
        }
        middle = middle.child(col().gap(6.).child(heading("Arrive by")).child(options));
    } else {
        let mut options = row().gap(4.);
        for label in ["4/4", "3/4", "6/8", "7/8"]
            .into_iter()
            .take(if w < 520. { 3 } else { 4 })
        {
            options = options.child(option(
                format!("map-{label}"),
                label,
                37.,
                e.value.text == label,
                lilac(),
                move |s| s.ui.dialog.conductor.value = field(label),
            ));
        }
        middle = middle.child(col().gap(6.).child(heading("Quick set")).child(options));
    }
    middle = middle.child(el().grow(1.));
    if can_remove {
        middle = middle.child(tool(
            "map-remove",
            "Remove change",
            &TRASH,
            red(),
            move |s| {
                let Some(at) = s.ui.dialog.conductor.source else {
                    return;
                };
                let revision = s.session.revision();
                s.edit(
                    "Remove change",
                    vec![if tempo {
                        Edit::RemoveTempo { beat: at }
                    } else {
                        Edit::RemoveMeter { beat: at }
                    }],
                );
                if s.session.revision() != revision {
                    s.choose_change(lane, at);
                }
            },
        ));
    }
    middle = middle.child(primary(
        "map-apply",
        if adding { "Insert" } else { "Apply" },
        76.,
        Studio::save_change,
    ));
    let preview = match beat {
        Some(at) => format!(
            "{}    ·    {}",
            p.stamp(at),
            clock((p.seconds_at(at) * 10.).round() as u64)
        ),
        None => "Check position".into(),
    };
    let editbar = line_of(w)
        .child(
            titled(
                "map-new",
                "New",
                &PLUS,
                74.,
                lane.color(),
                Studio::new_change,
            )
            .fill(raised()),
        )
        .child(chip(
            "map-now",
            "At playhead",
            100.,
            raised(),
            main(),
            |s| {
                s.ui.dialog.conductor.position = field(s.song_beat());
            },
        ))
        .child(el().grow(1.))
        .child(heading(preview))
        .child(el().grow(1.))
        .child(tool("map-undo", "Undo", &UNDO, main(), |s| {
            history(s, Command::Undo)
        }))
        .child(tool("map-redo", "Redo", &REDO, main(), |s| {
            history(s, Command::Redo)
        }));
    let hint = if tempo {
        "Drag a point or enter a beat (0 = start) or #bar. Ramp glides from the previous tempo."
    } else {
        "A meter starts a new bar here. Beat positions stay in quarter notes. Type any meter, e.g. 11/16."
    };
    col()
        .w(w)
        .gap(9.)
        .child(header)
        .child(overview(s, w))
        .child(editbar)
        .child(middle)
        .child(info(hint, w))
        .child(divider(w))
        .child(events(s, w))
}

fn history(s: &mut Studio, command: Command) {
    let lane = s.ui.dialog.conductor.lane;
    let beat = s.ui.dialog.conductor.beat(s.project()).unwrap_or(0.);
    let revision = s.session.revision();
    s.act(command);
    if revision != s.session.revision() && s.ui.modal == Some(Modal::Conductor) {
        s.choose_change(lane, beat.min(s.project().length));
    }
}
