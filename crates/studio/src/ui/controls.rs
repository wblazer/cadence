use super::style::*;
use crate::studio::{Studio, presets};
use cadence_core::*;
use rune::{Color, Cursor, Drag, El, LineCap, Phase, Shape, canvas, col, el};

#[derive(Default)]
pub struct Channel {
    pub name: Option<String>,
    pub color: Option<u8>,
    pub gain: Option<f32>,
    pub pan: Option<f32>,
    pub muted: Option<bool>,
    pub solo: Option<bool>,
    pub reverb: Option<f32>,
    pub delay: Option<f32>,
}

impl Channel {
    pub fn edit(self, track: u64) -> Edit {
        Edit::Track {
            track,
            name: self.name,
            color: self.color,
            gain: self.gain,
            pan: self.pan,
            muted: self.muted,
            solo: self.solo,
            reverb: self.reverb,
            delay: self.delay,
        }
    }
}

pub fn clip_move(clip: u64, track: Option<u64>, start: Option<f64>, length: Option<f64>) -> Edit {
    Edit::Clip {
        clip,
        track,
        start,
        length,
        name: None,
        muted: None,
        audio: None,
    }
}

pub fn note_edit(
    clip: u64,
    note: u64,
    start: Option<f64>,
    length: Option<f64>,
    pitch: Option<u8>,
    velocity: Option<f32>,
) -> Edit {
    Edit::Note {
        clip,
        note,
        start,
        length,
        pitch,
        velocity,
    }
}

impl Studio {
    pub fn trial(&mut self, edits: &[Edit]) {
        if self.recording.is_some() {
            self.error("Stop recording before editing");
            return;
        }
        match self.session.stage(edits, presets()) {
            Ok(change) => self.install_preview(change.project),
            Err(e) => {
                self.cancel_preview();
                self.error(format!("{e:#}"));
            }
        }
    }

    pub fn end_trial(&mut self, label: &str, drag: &Drag) {
        self.ui.value_tip = None;
        if drag.cancelled() {
            self.cancel_preview();
            return;
        }
        if let Some(project) = self.preview.take() {
            match self.session.commit(label, Author::You, project) {
                Ok(true) => self.changed(),
                Ok(false) => self.update_engine(),
                Err(e) => {
                    self.error(format!("{e:#}"));
                    self.update_engine();
                }
            }
        }
    }

    pub fn toggle_channel(&mut self, id: u64, solo: bool) {
        if let Some(t) = self.project().track(id) {
            let name = t.name.clone();
            let change = if solo {
                Channel {
                    solo: Some(!t.solo),
                    ..Default::default()
                }
            } else {
                Channel {
                    muted: Some(!t.muted),
                    ..Default::default()
                }
            };
            self.edit(
                if solo {
                    format!("Solo {}", short(&name))
                } else {
                    format!("Mute {}", short(&name))
                },
                vec![change.edit(id)],
            );
        }
    }
}

fn short(s: &str) -> String {
    s.chars().take(48).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Bpm,
    Swing,
    Master,
    ClipGain(u64),
    Speed(u64),
    Track(u64, Param),
    Patch(u64, Field),
    Mod(u64, usize),
    Fx(Option<u64>, usize, EffectKind, EffectField),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Attack,
    Decay,
    Sustain,
    Release,
    Blend,
    LayerPitch,
    Detune,
    Interval,
    Fm,
    Lfo,
    SampleStart,
    SampleEnd,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EffectField {
    Mix,
    Amount,
    Tone,
    Time,
}

impl Control {
    pub fn automated(self, p: &Project) -> bool {
        matches!(self, Self::Track(id, param) if p.track(id).and_then(|t| t.curve(param)).is_some())
    }

    pub fn display(self, s: &Studio, color: Color) -> (f32, Color, bool) {
        if let Self::Track(id, param) = self
            && let Some(track) = s.project().track(id)
            && track.curve(param).is_some()
        {
            (track.value_at(param, s.song_beat()), lilac(), true)
        } else {
            (self.read(s.project()), color, false)
        }
    }

    pub fn automation_link(self, widget: El) -> El {
        let Self::Track(id, param) = self else {
            return widget;
        };
        let label = format!(
            "{} follows automation · Click to edit the curve",
            self.name()
        );
        widget
            .role("button")
            .label(label.clone())
            .help(label)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(1.5, -1., lilac())
            .hover(lilac().alpha(0.08))
            .on_press(move |s: &mut Studio| {
                if s.select(Some(id), None, None, Some(Panel::Automation))
                    .is_ok()
                {
                    s.ui.param = param;
                }
            })
    }

    pub fn name(self) -> &'static str {
        use Field::*;
        match self {
            Self::Bpm => "Tempo",
            Self::Swing => "Swing",
            Self::Master => "Master",
            Self::ClipGain(_) => "Gain",
            Self::Speed(_) => "Speed",
            Self::Track(_, p) => match p {
                Param::Gain => "Volume",
                Param::Reverb => "Space",
                Param::Resonance => "Reso",
                p => p.name(),
            },
            Self::Patch(_, p) => match p {
                Attack => "Attack",
                Decay => "Decay",
                Sustain => "Sustain",
                Release => "Release",
                Blend => "Blend",
                LayerPitch => "Pitch",
                Detune => "Detune",
                Interval => "Interval",
                Fm => "FM",
                Lfo => "LFO rate",
                SampleStart => "Start",
                SampleEnd => "End",
            },
            Self::Mod(_, _) => "Amount",
            Self::Fx(_, _, kind, f) => super::effects::name(kind, f),
        }
    }

    pub fn read(self, p: &Project) -> f32 {
        use Field::*;
        match self {
            Self::Bpm => p.bpm as f32,
            Self::Swing => p.swing,
            Self::Master => p.master,
            Self::ClipGain(id) => p.clip(id).and_then(|(_, c)| c.audio).map_or(1., |a| a.gain),
            Self::Speed(id) => p
                .clip(id)
                .and_then(|(_, c)| c.audio)
                .map_or(1., |a| a.speed as f32),
            Self::Track(id, k) => p.track(id).map_or(0., |t| t.base(k)),
            Self::Patch(id, k) => {
                let Some(t) = p.track(id) else { return 0. };
                let v = &t.patch;
                match k {
                    Attack => v.attack,
                    Decay => v.decay,
                    Sustain => v.sustain,
                    Release => v.release,
                    Blend => v.layer_mix,
                    LayerPitch => v.layer_semitones as f32,
                    Detune => v.detune,
                    Interval => v.interval as f32,
                    Fm => v.fm,
                    Lfo => v.lfo_rate,
                    SampleStart => v.sample_start,
                    SampleEnd => v.sample_end,
                }
            }
            Self::Mod(id, i) => p
                .track(id)
                .and_then(|t| t.patch.mods.get(i))
                .map_or(0., |m| m.amount),
            Self::Fx(id, i, _, k) => {
                let inserts = id
                    .and_then(|id| p.track(id))
                    .map_or(&p.inserts, |t| &t.inserts);
                let Some(e) = inserts.get(i) else { return 0. };
                match k {
                    EffectField::Mix => e.mix,
                    EffectField::Amount => e.amount,
                    EffectField::Tone => e.tone,
                    EffectField::Time => e.time,
                }
            }
        }
    }

    pub fn bounds(self) -> (f32, f32) {
        use Field::*;
        match self {
            Self::Bpm => (30., 300.),
            Self::Master | Self::ClipGain(_) => (0., 2.),
            Self::Speed(_) => (0.25, 4.),
            Self::Track(_, p) => p.range(),
            Self::Patch(_, k) => match k {
                Attack => (0., 10.),
                Decay | Release => (0., 12.),
                LayerPitch | Interval => (-24., 24.),
                Detune => (-100., 100.),
                Lfo => (0.01, 30.),
                _ => (0., 1.),
            },
            Self::Mod(_, _) => (-1., 1.),
            _ => (0., 1.),
        }
    }

    fn curved(self) -> bool {
        matches!(
            self,
            Self::Master
                | Self::Patch(
                    _,
                    Field::Attack | Field::Decay | Field::Release | Field::Lfo
                )
        )
    }

    pub fn position(self, v: f32) -> f32 {
        if matches!(self, Self::Speed(_)) {
            return (v.log2() / 4. + 0.5).clamp(0., 1.);
        }
        let (lo, hi) = self.bounds();
        let raw = ((v - lo) / (hi - lo)).clamp(0., 1.);
        if self.curved() { raw.sqrt() } else { raw }
    }

    pub fn value(self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        if matches!(self, Self::Speed(_)) {
            return (t * 4. - 2.).exp2();
        }
        let (lo, hi) = self.bounds();
        let t = if self.curved() { t * t } else { t };
        let v = lo + (hi - lo) * t;
        if matches!(
            self,
            Self::Bpm | Self::Patch(_, Field::Interval | Field::LayerPitch)
        ) {
            v.round()
        } else {
            v
        }
    }

    pub fn format(self, v: f32) -> String {
        match self {
            Self::Fx(_, _, kind, f) => super::effects::value(kind, f, v),
            Self::Bpm => format!("{} BPM", v.round() as i32),
            Self::Speed(_) => format!("{v:.2}×"),
            Self::Master | Self::ClipGain(_) | Self::Track(_, Param::Gain) => {
                if v < 0.0001 {
                    "−∞ dB".into()
                } else {
                    format!("{:+.1} dB", 20. * v.log10())
                }
            }
            Self::Track(_, Param::Pan) => {
                if v.abs() < 0.01 {
                    "Center".into()
                } else {
                    format!("{} {:.0}", if v < 0. { "L" } else { "R" }, v.abs() * 100.)
                }
            }
            Self::Patch(_, Field::Attack | Field::Decay | Field::Release) => {
                if v < 1. {
                    format!("{:.0} ms", v * 1000.)
                } else {
                    format!("{v:.2} s")
                }
            }
            Self::Patch(_, Field::LayerPitch | Field::Interval) => format!("{v:+.0} st"),
            Self::Patch(_, Field::Detune) => format!("{v:+.1} ct"),
            Self::Patch(_, Field::Lfo) => format!("{v:.2} Hz"),
            _ => format!("{:.0}%", v * 100.),
        }
    }

    pub(super) fn reset(self) -> f32 {
        match self {
            Self::Fx(_, _, kind, f) => {
                let fx = Effect::new(kind);
                match f {
                    EffectField::Mix => fx.mix,
                    EffectField::Amount => fx.amount,
                    EffectField::Tone => fx.tone,
                    EffectField::Time => fx.time,
                }
            }
            Self::Bpm => 120.,
            Self::Master => 1.,
            Self::ClipGain(_) | Self::Speed(_) => 1.,
            Self::Track(_, Param::Gain) => 0.7,
            Self::Track(_, Param::Pan | Param::Delay) | Self::Mod(_, _) | Self::Swing => 0.,
            Self::Track(_, Param::Reverb) => 0.1,
            Self::Patch(_, k) => {
                let mut p = Project::blank("Reset");
                p.tracks[0].patch = Patch::default();
                Self::Patch(1, k).read(&p)
            }
            _ => 0.5,
        }
    }

    pub fn edit(self, p: &Project, v: f32) -> Option<Edit> {
        use Field::*;
        let change = match self {
            Self::Bpm => Edit::Tempo { bpm: v as f64 },
            Self::Swing => Edit::Swing { amount: v },
            Self::Master => Edit::Master { gain: v },
            Self::ClipGain(id) => super::audio::edit(
                id,
                AudioUpdate {
                    gain: Some(v),
                    ..Default::default()
                },
            ),
            Self::Speed(id) => super::audio::edit(
                id,
                AudioUpdate {
                    speed: Some(v.into()),
                    ..Default::default()
                },
            ),
            Self::Track(id, k) => {
                let mut ch = Channel::default();
                let mut patch = PatchUpdate::default();
                match k {
                    Param::Gain => ch.gain = Some(v),
                    Param::Pan => ch.pan = Some(v),
                    Param::Reverb => ch.reverb = Some(v),
                    Param::Delay => ch.delay = Some(v),
                    Param::Tone => patch.tone = Some(v),
                    Param::Resonance => patch.resonance = Some(v),
                    Param::Morph => patch.morph = Some(v),
                    Param::Motion => patch.motion = Some(v),
                    Param::Width => patch.width = Some(v),
                }
                if matches!(k, Param::Gain | Param::Pan | Param::Reverb | Param::Delay) {
                    ch.edit(id)
                } else {
                    Edit::Patch { track: id, patch }
                }
            }
            Self::Patch(id, k) => {
                let mut patch = PatchUpdate::default();
                match k {
                    Attack => patch.attack = Some(v),
                    Decay => patch.decay = Some(v),
                    Sustain => patch.sustain = Some(v),
                    Release => patch.release = Some(v),
                    Blend => patch.layer_mix = Some(v),
                    LayerPitch => patch.layer_semitones = Some(v.round() as i8),
                    Detune => patch.detune = Some(v),
                    Interval => patch.interval = Some(v.round() as i8),
                    Fm => patch.fm = Some(v),
                    Lfo => patch.lfo_rate = Some(v),
                    SampleStart => {
                        patch.sample_start =
                            Some(v.min(p.track(id)?.patch.sample_end - 0.001).max(0.))
                    }
                    SampleEnd => {
                        patch.sample_end =
                            Some(v.max(p.track(id)?.patch.sample_start + 0.001).min(1.))
                    }
                }
                Edit::Patch { track: id, patch }
            }
            Self::Mod(id, i) => {
                let mut routes = p.track(id)?.patch.mods.clone();
                routes.get_mut(i)?.amount = v;
                Edit::Patch {
                    track: id,
                    patch: PatchUpdate {
                        mods: Some(routes),
                        ..Default::default()
                    },
                }
            }
            Self::Fx(id, i, _, k) => {
                let mut effects = id
                    .and_then(|id| p.track(id))
                    .map_or(&p.inserts, |t| &t.inserts)
                    .clone();
                let fx = effects.get_mut(i)?;
                match k {
                    EffectField::Mix => fx.mix = v,
                    EffectField::Amount => fx.amount = v,
                    EffectField::Tone => fx.tone = v,
                    EffectField::Time => fx.time = v,
                }
                Edit::Inserts { track: id, effects }
            }
        };
        Some(change)
    }
}

pub fn slider(widget: El, control: Control, value: f32) -> El {
    let (lo, hi) = control.bounds();
    let name = control.name();
    widget
        .role("slider")
        .label(name)
        .focusable(true)
        .focus_ring(1.5, -1., accent())
        .range_value(value as f64, lo as f64, hi as f64)
        .on_set_value(move |s: &mut Studio, v, _| {
            if let Some(edit) = control.edit(s.project(), (v as f32).clamp(lo, hi)) {
                s.edit(name, vec![edit]);
            }
        })
        .on_step(move |s: &mut Studio, n, _| {
            let step = if matches!(
                control,
                Control::Bpm | Control::Patch(_, Field::Interval | Field::LayerPitch)
            ) {
                1.
            } else {
                (hi - lo) * 0.01
            };
            let v = (control.read(s.project()) + n as f32 * step).clamp(lo, hi);
            if let Some(edit) = control.edit(s.project(), v) {
                s.edit(name, vec![edit]);
            }
        })
}

pub fn scrub(widget: El, control: Control, value: f32) -> El {
    let (lo, hi) = control.bounds();
    let name = control.name();
    slider(widget, control, value)
        .help(format!(
            "{} · {}   Drag up / down · Shift for fine control · Double-click to reset",
            name,
            control.format(value)
        ))
        .cursor(Cursor::ResizeNs)
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = control.read(s.project());
            }
            if d.phase == Phase::Up {
                s.end_trial(name, d);
                return;
            }
            let fine = if d.press_mods.shift { 0.15 } else { 1. };
            let delta = (d.dx - d.dy) * fine;
            let value = if d.clicks >= 2 && d.phase == Phase::Down {
                control.reset()
            } else if control == Control::Bpm {
                (d.data + delta * 0.45).round().clamp(lo, hi)
            } else {
                control.value(control.position(d.data) + delta / 145.)
            };
            if (d.phase == Phase::Move || d.clicks >= 2)
                && let Some(edit) = control.edit(s.session.project(), value)
            {
                s.trial(&[edit]);
            }
            s.ui.value_tip = Some(format!("{name}   {}", control.format(value)));
        })
}

pub fn arc(center: f32, r: f32, from: f32, to: f32) -> Vec<[f32; 2]> {
    let span = to - from;
    let steps = (span.abs() * r * 0.65).ceil().max(4.) as usize;
    (0..=steps)
        .map(|i| {
            let angle = from + span * i as f32 / steps as f32;
            [center + angle.cos() * r, center + angle.sin() * r]
        })
        .collect()
}

pub fn knob(
    s: &Studio,
    key: &str,
    control: Control,
    color: Color,
    d: f32,
    w: f32,
    show_value: bool,
) -> El {
    let (val, color, automated) = control.display(s, color);
    let fraction = control.position(val);
    let r = d * 0.5;
    let first = std::f32::consts::PI * 0.74;
    let end = std::f32::consts::PI * 2.26;
    let angle = first + (end - first) * fraction;
    let mut ring = Shape::new().stroke(arc(r, r - 2., first, end), 2.6, c(0x45454e));
    if fraction > 0.001 {
        ring = ring.stroke(arc(r, r - 2., first, angle), 2.8, color);
    }
    let point = |dist: f32| [r + angle.cos() * dist, r + angle.sin() * dist];
    ring = ring.line(point(r * 0.19), point(r * 0.59), 2., LineCap::Round, main());
    let face = el()
        .size(d, d)
        .child(
            el().absolute(5., 5.)
                .size(d - 10., d - 10.)
                .radius(r)
                .gradient(c(0x47474d), c(0x28282f))
                .border(1., c(0x151519))
                .shadow(2., 3., Color::BLACK.alpha(0.28)),
        )
        .child(canvas(ring).size(d, d).absolute(0., 0.));
    let mut dial = col()
        .key(key.to_owned())
        .w(w.min((d + 12.).max(60.)))
        .gap(3.)
        .items_center()
        .radius(9.)
        .hover(main().alpha(0.065))
        .child(face)
        .child(label(
            control.name(),
            11.5,
            if automated { lilac() } else { sub() },
        ));
    if show_value {
        dial = dial.child(if automated {
            txt("Auto", 11., 620., lilac())
        } else {
            txt(control.format(val), 11., 600., main())
        });
    }
    let target = if automated {
        control.automation_link(dial)
    } else {
        scrub(dial, control, val)
    };
    col().w(w).items_center().child(target)
}
