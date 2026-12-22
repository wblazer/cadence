use super::{icons, layout::Layout, style::*};
use crate::studio::Studio;
use rune::{Color, El, Live, LiveText, el};
use std::{
    cell::{Cell, Ref, RefCell},
    collections::HashMap,
};

type Meter = [Live<f32>; 2];

pub(super) struct Channel {
    id: u64,
    meter: Meter,
    pub motion: super::mixer::Motion,
}

pub(super) fn channel(s: &Studio, index: usize) -> Ref<'_, Channel> {
    let id = s.timeline().tracks.get(index).map_or(0, |t| t.id);
    let shown = &s.ui.live.channels;
    if !shown.borrow().get(&index).is_some_and(|c| c.id == id) {
        shown.borrow_mut().insert(
            index,
            Channel {
                id,
                meter: std::array::from_fn(|_| Live::new(0.)),
                motion: super::mixer::Motion::default(),
            },
        );
    }
    Ref::map(shown.borrow(), |channels| &channels[&index])
}

pub struct Readouts {
    pub layout: Cell<Layout>,
    pub position: LiveText,
    pub tempo: LiveText,
    pub map_cursor: Live<[f32; 2]>,
    pub map_width: Cell<f32>,
    last_bpm: i32,
    pub timeline: Live<[f32; 2]>,
    pub overview: Live<[f32; 2]>,
    pub piano: Live<[f32; 2]>,
    pub motion: Live<[f32; 2]>,
    pub audio: Live<[f32; 2]>,
    pub audio_range: Cell<(f32, f32)>,
    pub audition: Live<[f32; 2]>,
    pub audition_width: Cell<f32>,
    pub roll_width: Cell<f32>,
    pub motion_width: Cell<f32>,
    master: Meter,
    channels: RefCell<HashMap<usize, Channel>>,
    pub bank: super::mixer::Bank,
    pub voice_warning: bool,
    pub last_step: i64,
}

impl Default for Readouts {
    fn default() -> Self {
        Self {
            layout: Cell::new(Layout::default()),
            position: LiveText::new("01.1.1"),
            tempo: LiveText::new(""),
            map_cursor: Live::new([0.; 2]),
            map_width: Cell::new(0.),
            last_bpm: -1,
            timeline: Live::new([0.; 2]),
            overview: Live::new([0.; 2]),
            piano: Live::new([0.; 2]),
            motion: Live::new([0.; 2]),
            audio: Live::new([0.; 2]),
            audio_range: Cell::new((0., 0.)),
            audition: Live::new([0.; 2]),
            audition_width: Cell::new(0.),
            roll_width: Cell::new(0.),
            motion_width: Cell::new(0.),
            master: std::array::from_fn(|_| Live::new(0.)),
            channels: RefCell::default(),
            bank: super::mixer::Bank::default(),
            voice_warning: false,
            last_step: -1,
        }
    }
}

pub fn update(s: &mut Studio) {
    if s.ui.modal == Some(super::Modal::Routing) {
        super::mixer::routing::update(s);
    }
    let song_beat = s.song_beat();
    let bar = s.timeline().measure(song_beat);
    let part = ((song_beat - bar.start) / bar.pulse() * 4. + 1e-7).floor() as i64;
    let step = bar.index as i64 * 1024 + part;
    if step != s.ui.live.last_step {
        s.ui.live.position.set(bar.stamp(song_beat));
        s.ui.live.last_step = step;
    }
    let bpm = s.timeline().bpm_at(song_beat).round() as i32;
    if bpm != s.ui.live.last_bpm {
        s.ui.live.tempo.set(bpm.to_string());
        s.ui.live.last_bpm = bpm;
    }
    cursors(s);
    let live = &s.ui.live;
    let layout = live.layout.get();
    let start = layout.offset(s);
    let arrange = start..start + layout.visible;
    let mut hot = false;
    let mut meter = |m: &Meter, peak: [f32; 2]| {
        for (value, channel) in peak.into_iter().zip(m) {
            let value = if value <= 0.0001 {
                0.
            } else {
                (1. + value.log10() * 0.42).clamp(0., 1.)
            };
            let next = value.max(channel.get() - 0.035);
            hot |= next > 0.;
            channel.set(next);
        }
    };
    meter(&live.master, s.status.master);
    live.channels.borrow_mut().retain(|&i, ch| {
        let in_mix = s.selection.panel == cadence_core::Panel::Mix && live.bank.contains(i);
        if !in_mix && !arrange.contains(&i) {
            return false;
        }
        if in_mix && let Some(track) = s.project().tracks.get(i) {
            ch.motion.set(track, song_beat);
        }
        meter(
            &ch.meter,
            s.status.tracks.get(i).copied().unwrap_or([0.; 2]),
        );
        true
    });
    s.ui.meter_active = hot;
}

pub fn cursors(s: &Studio) {
    let live = &s.ui.live;
    let beat = s.song_beat();
    if s.ui.modal == Some(super::Modal::Conductor) {
        live.map_cursor.set([
            ((beat / s.timeline().length) as f32 * live.map_width.get()).round(),
            0.,
        ]);
    }
    if let Some(e) = &s.input.editor {
        let t = (beat - e.view[0]) / (e.view[1] - e.view[0]);
        live.audition.set([
            if (0. ..=1.).contains(&t) {
                (t as f32 * live.audition_width.get()).round()
            } else {
                -2000.
            },
            0.,
        ]);
    }
    if let Some(take) = &s.input.take
        && take.audition
        && let Some(sample) = &take.audio
    {
        let seconds = s.status.beat * 60. / s.session.project().bpm;
        let t = (seconds / sample.seconds()).clamp(0., 1.) as f32;
        live.audition
            .set([(t * live.audition_width.get()).round(), 0.]);
    }
    let ratio = ((beat - s.ui.start) / s.ui.beats) as f32;
    live.overview.set([
        ((beat / s.timeline().length) as f32 * live.layout.get().timeline()).round(),
        0.,
    ]);
    live.timeline
        .set([(ratio * live.layout.get().timeline()).round(), 0.]);
    live.motion
        .set([(ratio * live.motion_width.get()).round(), 0.]);
    let piano = if let Some(clip) = s.clip() {
        let origin = clip.start + s.ui.note_start;
        let frac = (beat - origin) / s.ui.note_beats;
        if (0. ..1.).contains(&frac) {
            (frac as f32 * live.roll_width.get()).round()
        } else {
            -20.
        }
    } else {
        -20.
    };
    live.piano.set([piano, 0.]);
    if let Some(clip) = s.clip().filter(|c| c.audio.is_some()) {
        let (left, right) = live.audio_range.get();
        let progress = (s.project().seconds_between(clip.start, beat)
            / s.project().duration(clip.start, clip.length)) as f32;
        let x = if (0. ..1.).contains(&progress) {
            left + (right - left) * progress
        } else {
            -20.
        };
        live.audio.set([x.round(), 0.]);
    }
}

pub fn cursor(h: f32, offset: &Live<[f32; 2]>, head: bool) -> El {
    let mut needle = el()
        .size(1.5, h)
        .absolute(0., 0.)
        .fill(main().alpha(0.92))
        .inert()
        .live_offset(offset);
    if head {
        needle = needle.child(glyph(&icons::HEAD, 13., main()).absolute(-5.8, 0.));
    }
    needle
}

pub fn horizontal(s: &Studio, w: f32, color: Color) -> El {
    let mut bars = el().size(w, 11.).inert();
    for (n, level) in s.ui.live.master.iter().enumerate() {
        let bar = panel(w, 4., c(0x38383e))
            .radius(1.5)
            .clip_rounded(1.5)
            .child(
                panel(w, 4., color)
                    .absolute(0., 0.)
                    .origin(0., 0.)
                    .live_w_frac(level),
            );
        bars = bars.child(bar.absolute(0., n as f32 * 6.));
    }
    bars
}

pub fn vertical(s: &Studio, index: usize, h: f32, color: Color) -> El {
    stereo(s, Some(index), h, 2.5, color)
}

pub fn stereo(s: &Studio, index: Option<usize>, h: f32, w: f32, color: Color) -> El {
    let mut bars = el().size(2. * w + 1.5, h).inert();
    let channel = index.map(|i| channel(s, i));
    let meter = channel.as_ref().map_or(&s.ui.live.master, |c| &c.meter);
    for (n, level) in meter.iter().enumerate() {
        let bar = panel(w, h, c(0x393940)).radius(1.).child(
            panel(w, h, color)
                .pin(Some(0.), None, None, Some(0.))
                .origin(0., 1.)
                .live_h_frac(level),
        );
        bars = bars.child(bar.absolute(n as f32 * (w + 1.5), 0.));
    }
    bars
}
