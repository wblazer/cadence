use super::*;
use anyhow::{Context, Result, ensure};
use rune::{Cursor, Drag, Phase, Shape, canvas};
use std::sync::{Arc, Weak};

#[derive(Clone, Copy, Default, PartialEq)]
enum Unit {
    #[default]
    Keep,
    Bars,
    Beats,
    Seconds,
}

pub(super) struct Editor {
    source: Weak<Sample>,
    region: AudioRegion,
    clip: u64,
    before: f64,
    peaks: Vec<f32>,
    unit: Unit,
    length: TextEdit,
    pitch: TextEdit,
    mode: StretchMode,
    pins: Vec<WarpPoint>,
    selected: Option<usize>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            source: Weak::new(),
            region: Default::default(),
            clip: 0,
            before: 0.,
            peaks: vec![],
            unit: Unit::Keep,
            length: TextEdit::new(""),
            pitch: TextEdit::new("0"),
            mode: StretchMode::Music,
            pins: vec![],
            selected: None,
        }
    }
}

pub(super) fn open(s: &mut Studio) {
    let Some(c) = s.clip() else { return };
    if c.takes.is_some() {
        return;
    }
    let Some(region) = c.audio else { return };
    let Some(source) = s.project().sample(region.source) else {
        return;
    };
    let d = &s.ui.dialog.stretch;
    let before = s.project().duration(c.start, c.length);
    if d.clip == c.id
        && d.region == region
        && d.before == before
        && d.source.as_ptr() == Arc::as_ptr(source)
    {
        return;
    }
    s.ui.dialog.stretch = Editor {
        source: Arc::downgrade(source),
        region,
        clip: c.id,
        before,
        peaks: source_peaks(source, region, before),
        ..Default::default()
    };
}

fn source_peaks(s: &Sample, region: AudioRegion, seconds: f64) -> Vec<f32> {
    let rate = s.sample_rate as f64;
    let first = (region.offset * rate).round() as usize;
    let end = ((region.offset + seconds * region.speed) * rate).round() as usize;
    let n = end.saturating_sub(first);
    let mut peaks = Vec::with_capacity(1024);
    for i in 0..1024 {
        let bin = if region.reverse { 1023 - i } else { i };
        let lo = first + bin * n / 1024;
        let hi = first + ((bin + 1) * n).div_ceil(1024);
        let t = (i as f64 + 0.5) * seconds / 1024.;
        peaks.push(s.peaks(lo..hi).height() * region.gain_at(t, seconds - t));
    }
    let scale = 0.91 / peaks.iter().copied().fold(0.125, f32::max);
    peaks.iter_mut().for_each(|x| *x *= scale);
    peaks
}

#[test]
fn pin_axis_shows_elapsed_seconds_in_the_audible_trim() {
    let mut s = Sample {
        name: "Clave".into(),
        sample_rate: 8192,
        frames: vec![[0.; 2]; 24576],
        disk: None,
    };
    s.frames[200] = [1., 0.];
    s.frames[8192 + 2048] = [0., 0.5];
    let mut a = AudioRegion {
        offset: 1.,
        speed: 2.,
        ..Default::default()
    };
    assert!(source_peaks(&s, a, 0.5)[256] > 0.9);
    a.reverse = true;
    let peaks = source_peaks(&s, a, 0.5);
    assert!(peaks[767] > 0.9);
    assert_eq!(peaks.iter().filter(|&&v| v > 0.).count(), 1);
}

fn set_unit(s: &mut Studio, unit: Unit) {
    let Some(c) = s.clip() else { return };
    let p = s.project();
    let duration = match unit {
        Unit::Keep => String::new(),
        Unit::Bars => {
            let n = p.measure(c.start + c.length);
            let first = p.measure(c.start).index;
            let nearest = n.index + usize::from(c.start + c.length > (n.start + n.end) * 0.5);
            nearest.saturating_sub(first).max(1).to_string()
        }
        Unit::Beats => ((c.length * 2.).round().max(1.) * 0.5).to_string(),
        Unit::Seconds => format!("{:.4}", p.duration(c.start, c.length)),
    };
    let d = &mut s.ui.dialog.stretch;
    if d.unit != unit {
        d.unit = unit;
        d.length = TextEdit::new(duration);
    }
}

impl Editor {
    fn beats(&self, s: &Studio) -> Result<Option<f64>> {
        let len = self.length.text.trim();
        let start = s.clip().context("Select an audio clip")?.start;
        let beats = match self.unit {
            Unit::Keep | Unit::Seconds => return Ok(None),
            Unit::Beats => len.parse().context("Enter a number of beats")?,
            Unit::Bars => {
                let bars = len.parse::<u32>().context("Enter whole bars")?;
                let p = s.project();
                let end = p
                    .measure(start)
                    .index
                    .checked_add(bars as usize)
                    .context("Too many bars")?;
                p.bar_start(end) - start
            }
        };
        ensure!(
            beats >= MIN_BEAT && start + beats <= MAX_BEATS,
            "Choose a length inside the song"
        );
        Ok(Some(beats))
    }

    fn request(&self, s: &Studio) -> Result<StretchRequest> {
        let beats = self.beats(s)?;
        let mut r = StretchRequest {
            semitones: self
                .pitch
                .text
                .trim()
                .parse()
                .context("Enter semitones from −24 to +24")?,
            mode: self.mode,
            beats,
            ..Default::default()
        };
        if self.unit == Unit::Seconds {
            r.seconds = Some(self.length.text.trim().parse().context("Enter seconds")?);
        }
        if let Some(beats) = beats {
            r.anchors = self
                .pins
                .iter()
                .map(|pin| WarpPoint {
                    seconds: pin.seconds,
                    beat: pin.beat * beats,
                })
                .collect();
        }
        Ok(r)
    }
}

fn preview(s: &mut Studio) {
    match s.ui.dialog.stretch.request(s) {
        Ok(request) => s.act(Command::Stretch(request)),
        Err(e) => s.error(e.to_string()),
    }
}

fn step(s: &mut Studio, pitch: bool, direction: f64) {
    let d = &mut s.ui.dialog.stretch;
    let field = if pitch { &mut d.pitch } else { &mut d.length };
    let prev = field.text.trim().parse::<f64>().unwrap_or(0.);
    let v = if pitch {
        (prev + direction).clamp(-24., 24.)
    } else {
        let step = match d.unit {
            Unit::Seconds => 0.01,
            Unit::Beats => 0.25,
            _ => 1.,
        };
        (prev + step * direction).max(step)
    };
    *field = TextEdit::new(((v * 10000.).round() / 10000.).to_string());
}

fn value(s: &Studio, pitch: bool) -> El {
    let d = &s.ui.dialog.stretch;
    let (key, name, field) = if pitch {
        ("pitch", "Semitones", &d.pitch)
    } else {
        ("length", "Target duration", &d.length)
    };
    row()
        .center_y()
        .gap(4.)
        .child(
            chip(
                format!("stretch-{key}-down"),
                "−",
                28.,
                raised(),
                main(),
                move |s| step(s, pitch, -1.),
            )
            .help(format!("Decrease {name}")),
        )
        .child(
            text_input(field, TextStyle::new(14., 610.))
                .key(format!("stretch-{key}"))
                .label(name)
                .single_line()
                .color(main())
                .fill(base())
                .border(1., line())
                .radius(5.)
                .focus_ring(1.5, 0., mint())
                .padding(6.)
                .size(82., 31.)
                .on_edit(move |s: &mut Studio| {
                    if pitch {
                        &mut s.ui.dialog.stretch.pitch
                    } else {
                        &mut s.ui.dialog.stretch.length
                    }
                })
                .on_submit(|s: &mut Studio, _| preview(s)),
        )
        .child(
            chip(
                format!("stretch-{key}-up"),
                "+",
                28.,
                raised(),
                main(),
                move |s| step(s, pitch, 1.),
            )
            .help(format!("Increase {name}")),
        )
}

fn drag(s: &mut Studio, d: &mut Drag, beats: f64) {
    let grid = s.ui.grid;
    let editor = &mut s.ui.dialog.stretch;
    let x = (d.x / d.w).clamp(0., 1.) as f64;
    if d.phase == Phase::Down {
        let source = d.y < d.h * 0.62;
        let at = |pt: &WarpPoint| {
            if source {
                pt.seconds / editor.before
            } else {
                pt.beat
            }
        };
        let closest = editor
            .pins
            .iter()
            .enumerate()
            .map(|(i, p)| (i, (at(p) - x).abs()))
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .filter(|&(_, gap)| gap * d.w as f64 <= 9.)
            .map(|(i, _)| i);
        if d.clicks >= 2 {
            if let Some(i) = closest {
                editor.pins.remove(i);
            }
            editor.selected = None;
            return;
        }
        if let Some(i) = closest {
            editor.selected = Some(i);
            d.data = 1.;
        } else if source && x > 0. && x < 1. && editor.pins.len() < MAX_POINTS {
            let seconds = x * editor.before;
            let i = editor.pins.partition_point(|a| a.seconds < seconds);
            let left = editor.pins[..i].last().map_or(0., |a| a.beat);
            let right = editor.pins.get(i).map_or(1., |a| a.beat);
            let beat = if x > left && x < right {
                x
            } else {
                (left + right) * 0.5
            };
            editor.pins.insert(i, WarpPoint { seconds, beat });
            editor.selected = Some(i);
        } else {
            editor.selected = None;
        }
    }
    let Some(i) = editor.selected else {
        return;
    };
    if d.data == 1. && d.dx.abs() < 2. {
        return;
    }
    let beat = if d.press_mods.shift {
        x
    } else {
        ((x * beats / grid).round() * grid) / beats
    };
    let left = editor.pins[..i].last().map_or(0., |a| a.beat);
    let right = editor.pins.get(i + 1).map_or(1., |a| a.beat);
    if beat > left && beat < right {
        editor.pins[i].beat = beat;
    }
}

fn waveform(s: &Studio, w: f32, h: f32, beats: Option<f64>) -> El {
    let d = &s.ui.dialog.stretch;
    let height = if beats.is_some() { h * 0.48 } else { h - 14. };
    let mut wave = Shape::new();
    let n = (w / 1.7).floor().clamp(2., 1024.) as usize;
    let dx = w / n as f32;
    for i in 0..n {
        let range = i * d.peaks.len() / n..(i + 1) * d.peaks.len() / n;
        let peak = d.peaks[range].iter().copied().fold(0., f32::max);
        let size = (peak * height).max(0.85);
        wave = wave.rect(
            [i as f32 * dx, (height - size) * 0.5, dx - 0.35, size],
            mint(),
        );
    }
    let panel = panel(w, h, base())
        .radius(7.)
        .clip_rounded(7.)
        .child(canvas(wave).size(w, height).absolute(0., 6.).inert());
    let Some(beats) = beats else {
        return panel;
    };
    let mut marks = Shape::new();
    let grid = s.ui.grid.max(0.125);
    let stride = grid * (beats / grid * 7. / w as f64).ceil().max(1.);
    let mut tick = 0.;
    while tick < beats {
        let x = (tick / beats) as f32 * w;
        let whole = (tick - tick.round()).abs() < 0.00001;
        let size = if whole { h * 0.32 } else { h * 0.13 };
        marks = marks.rect(
            [x, h - size, 1., size],
            sub().alpha(if whole { 0.44 } else { 0.24 }),
        );
        tick += stride;
    }
    for (i, pin) in d.pins.iter().enumerate() {
        let a = (pin.seconds / d.before) as f32 * w;
        let b = pin.beat as f32 * w;
        let color = if Some(i) == d.selected {
            accent()
        } else {
            main()
        };
        marks = marks
            .stroke(
                vec![[a, 0.], [a, h * 0.54], [b, h * 0.84], [b, h]],
                1.7,
                color,
            )
            .rect([a - 3., 0., 6., 5.], color)
            .rect([b - 4., h - 8., 8., 8.], color);
    }
    panel
        .key("stretch-pins")
        .label("Timing pins")
        .cursor(Cursor::Crosshair)
        .child(canvas(marks).size(w, h).absolute(0., 0.).inert())
        .help("Drag a hit toward a beat · Shift to move freely · Double-click removes a pin")
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            drag(s, d, beats);
        })
}

pub(super) fn view(s: &Studio, w: f32, short: bool) -> El {
    if s.session.variation().is_some() {
        return body(w).child(info(
            "Keep or discard take B before stretching another clip.",
            w,
        ));
    }
    let Some(c) = s.clip().filter(|c| c.audio.is_some()) else {
        return body(w).child(info("Choose an audio clip first.", w));
    };
    if c.takes.is_some() {
        return body(w).child(info(
            "Print the comp in Punch & comp takes before stretching or changing key.",
            w,
        ));
    }
    let d = &s.ui.dialog.stretch;
    if let Some((job, percent, _)) = s.stretch.progress() {
        return body(w)
            .child(heading(format!("Rendering take B  ·  {percent}%")))
            .child(
                panel(w, 5., base())
                    .radius(3.)
                    .child(panel(w * percent as f32 / 100., 5., mint()).radius(3.)),
            )
            .child(primary("stretch-stop", "Cancel render", 148., move |s| {
                s.act(Command::CancelStretch { job });
                s.dismiss();
            }));
    }
    let beats = d.beats(s).ok().flatten();
    let plan = d.request(s).and_then(|r| r.plan(s.project(), Some(c.id)));
    let duration = plan.as_ref().map_or(d.before, |p| p.seconds);
    let arrow = format!(
        "{:.3} s   →   {:.3} s    ·    {:.1}%",
        d.before,
        duration,
        duration / d.before * 100.
    );
    let mut lengths = line_of(w);
    for (unit, name, width, tip) in [
        (
            Unit::Keep,
            "As is",
            53.,
            "Keep the current timing · Change key only",
        ),
        (
            Unit::Bars,
            "Bars",
            54.,
            "End on the Nth barline from this clip · Follows tempo changes",
        ),
        (
            Unit::Beats,
            "Beats",
            60.,
            "Quarter-note beats · Follows tempo changes",
        ),
        (
            Unit::Seconds,
            "Seconds",
            76.,
            "Set a precise duration without following the tempo map",
        ),
    ] {
        lengths = lengths.child(
            option(
                format!("stretch-{name}"),
                name,
                width,
                d.unit == unit,
                mint(),
                move |s| set_unit(s, unit),
            )
            .help(tip),
        );
    }
    lengths = lengths.child(el().grow(1.));
    if d.unit != Unit::Keep {
        lengths = lengths.child(value(s, false));
    } else {
        lengths = lengths.child(label("Keep timing", 12., sub()));
    }
    let mut pitch = line_of(w)
        .child(heading("Semitones"))
        .child(value(s, true))
        .child(el().grow(1.));
    for (name, n) in [("−12", -12), ("Reset", 0), ("+12", 12)] {
        pitch = pitch.child(chip(
            format!("stretch-octave-{n}"),
            name,
            53.,
            raised(),
            main(),
            move |s| {
                if n == 0 {
                    s.ui.dialog.stretch.pitch = TextEdit::new("0");
                } else {
                    step(s, true, n as f64);
                }
            },
        ));
    }
    let mut hint = line_of(w);
    if let Some(beats) = beats
        && let Some(i) = d.selected
        && let Some(pin) = d.pins.get(i)
    {
        hint = hint
            .child(heading(format!(
                "Pin {}    ·    {:.3} s    →    +{:.3} beats",
                i + 1,
                pin.seconds,
                pin.beat * beats
            )))
            .child(el().grow(1.))
            .child(chip(
                "stretch-remove",
                "Remove pin",
                97.,
                raised(),
                main(),
                move |s| {
                    let editor = &mut s.ui.dialog.stretch;
                    editor.pins.remove(i);
                    editor.selected = None;
                },
            ));
    } else {
        let text = if beats.is_some() {
            "Drag a hit to the lower grid to pin it. Shift moves freely."
        } else if d.pins.is_empty() {
            "Choose Bars or Beats to follow tempo changes and pin hits."
        } else {
            "Pins paused. Choose Bars or Beats to use them."
        };
        hint = hint.child(label(text, 12., sub()));
    }
    if !d.pins.is_empty() && beats.is_some() {
        hint = hint.child(chip("stretch-clear", "Clear", 55., raised(), main(), |s| {
            s.ui.dialog.stretch.pins.clear();
            s.ui.dialog.stretch.selected = None;
        }));
    }
    let mut actions = line_of(w);
    for (mode, name, tip) in [
        (
            StretchMode::Music,
            "Music",
            "Longer windows for chords, leads and vocals",
        ),
        (
            StretchMode::Drums,
            "Drums",
            "Short windows and sharp original attacks for drum loops",
        ),
    ] {
        actions = actions.child(
            option(
                format!("stretch-mode-{name}"),
                name,
                63.,
                d.mode == mode,
                lilac(),
                move |s| s.ui.dialog.stretch.mode = mode,
            )
            .help(tip),
        );
    }
    actions = actions.child(el().grow(1.));
    if let Some(original) = d.region.original {
        actions = actions.child(
            chip(
                "stretch-restore",
                &format!("Original {:.2} s", original.seconds),
                123.,
                raised(),
                main(),
                |s| {
                    s.act(Command::Stretch(StretchRequest {
                        restore: true,
                        ..Default::default()
                    }));
                },
            )
            .help("Audition the entire first source window, even after a trim or split"),
        );
    }
    let mut card = col()
        .w(w)
        .gap(if short { 7. } else { 12. })
        .child(
            line_of(w)
                .child(txt(&c.name, 13., 640., main()).max_w(w - 245.))
                .child(el().grow(1.))
                .child(txt(arrow, 12., 600., mint())),
        )
        .child(lengths)
        .child(waveform(s, w, if short { 66. } else { 102. }, beats))
        .child(hint.h(28.))
        .child(pitch);
    if !short {
        card = card.child(divider(w));
    }
    if let Err(e) = plan {
        card = card.child(info(e.to_string(), w));
        actions = actions.child(
            panel(119., 34., raised())
                .radius(6.)
                .center()
                .child(heading("Hear B")),
        );
    } else {
        let message = if d.region.original.is_some() {
            "Original restores the whole first window, even after a trim or split."
        } else if d.mode == StretchMode::Drums {
            "Drums protects the attacks. Compare A and B before keeping."
        } else if d.unit == Unit::Keep {
            "Pitch only. Enter fractional semitones for fine tuning."
        } else {
            "Hear B loops the edit. A keeps your recording untouched."
        };
        card = card.child(info(message, w));
        actions = actions.child(
            primary("stretch-try", "Hear B", 119., preview)
                .help("Loop the edit as take B · A keeps the original"),
        );
    }
    card.child(actions)
}
