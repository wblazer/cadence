use super::{icons, layout::Layout, style::*};
use crate::studio::Studio;
use cadence_core::MAX_TRACKS;
use rune::{Color, El, Live, LiveText, el};
use std::cell::Cell;

pub struct Readouts {
    pub layout: Cell<Layout>,
    pub position: LiveText,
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
    pub meters: [[Live<f32>; 2]; MAX_TRACKS + 1],
    pub strips: [super::mixer::Motion; MAX_TRACKS],
    pub last_step: i64,
}

impl Default for Readouts {
    fn default() -> Self {
        Self {
            layout: Cell::new(Layout::default()),
            position: LiveText::new("01.1.1"),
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
            meters: std::array::from_fn(|_| std::array::from_fn(|_| Live::new(0.))),
            strips: std::array::from_fn(|_| super::mixer::Motion::default()),
            last_step: -1,
        }
    }
}

pub fn update(s: &mut Studio) {
    let song_beat = s.song_beat();
    let step = (song_beat * 4.).floor() as i64;
    if step != s.ui.live.last_step {
        s.ui.live.position.set(stamp(song_beat));
        s.ui.live.last_step = step;
    }
    cursors(s);
    if s.selection.panel == cadence_core::Panel::Mix {
        for (track, motion) in s.project().tracks.iter().zip(&s.ui.live.strips) {
            motion.set(track, song_beat);
        }
    }
    let mut hot = false;
    for (i, m) in s.ui.live.meters.iter().enumerate() {
        let peak = if i == MAX_TRACKS {
            s.status.master
        } else {
            s.status.tracks.get(i).copied().unwrap_or([0.; 2])
        };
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
    }
    s.ui.meter_active = hot;
}

pub fn cursors(s: &Studio) {
    let live = &s.ui.live;
    let beat = s.song_beat();
    if let Some(take) = &s.input.take
        && take.audition
        && let Some(sample) = &take.audio
    {
        let seconds = s.status.beat * 60. / s.session.project().bpm;
        let t =
            (seconds * sample.sample_rate as f64 / sample.frames.len() as f64).clamp(0., 1.) as f32;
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
        let progress = ((beat - clip.start) / clip.length) as f32;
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

pub fn horizontal(s: &Studio, index: usize, w: f32, color: Color) -> El {
    let mut bars = el().size(w, 11.).inert();
    for (n, level) in s.ui.live.meters[index].iter().enumerate() {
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
    stereo(s, index, h, 2.5, color)
}

pub fn stereo(s: &Studio, index: usize, h: f32, w: f32, color: Color) -> El {
    let mut bars = el().size(2. * w + 1.5, h).inert();
    for (n, level) in s.ui.live.meters[index].iter().enumerate() {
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
