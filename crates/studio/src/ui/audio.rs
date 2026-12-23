use super::{
    Modal,
    controls::{Control, scrub},
    icons::*,
    live,
    style::*,
};
use crate::Studio;
use cadence_core::*;
use rune::{Cursor, Drag, El, Phase, canvas, el, row};

mod wave;
pub use wave::miniature;
pub(super) use wave::take_shape;
pub(crate) use wave::{peak_strip, sample_strip, take_strip};

pub fn edit(clip: u64, audio: AudioUpdate) -> Edit {
    Edit::Clip {
        clip,
        audio: Some(audio),
        start: None,
        length: None,
        track: None,
        name: None,
        muted: None,
    }
}

#[derive(Clone, Copy)]
struct Region {
    id: u64,
    start: f64,
    beats: f64,
    seconds: f64,
    source: AudioRegion,
    duration: f64,
    rate: f64,
    lo: f64,
    hi: f64,
}

impl Region {
    fn new(project: &Project, clip: &Clip) -> Option<Self> {
        let source = clip.audio?;
        let sample = project.sample(source.source)?;
        let duration = sample.seconds();
        let seconds = project.duration(clip.start, clip.length);
        let lo = source.offset / duration;
        let hi = (source.offset + seconds * source.speed) / duration;
        let (lo, hi) = if source.reverse {
            (1. - hi, 1. - lo)
        } else {
            (lo, hi)
        };
        Some(Self {
            id: clip.id,
            start: clip.start,
            beats: clip.length,
            seconds,
            source,
            duration,
            rate: sample.sample_rate as f64,
            lo: lo.max(0.),
            hi: hi.min(1.),
        })
    }

    fn window(self, p: &Project, lo: f64, hi: f64, start: f64) -> Edit {
        let offset = if self.source.reverse { 1. - hi } else { lo };
        Edit::Clip {
            clip: self.id,
            track: None,
            name: None,
            muted: None,
            length: Some(p.beat_span(start.max(0.), (hi - lo) * self.duration / self.source.speed)),
            start: Some(start.max(0.)),
            audio: Some(AudioUpdate {
                offset: Some(offset.max(0.) * self.duration),
                ..Default::default()
            }),
        }
    }

    fn change(self, p: &Project, target: Handle, delta: f64) -> (Edit, String) {
        let min_time = if target == Handle::In {
            -p.duration(self.start + self.beats, -MIN_BEAT)
        } else {
            p.duration(self.start, MIN_BEAT)
        };
        let min = (min_time * 1.0001 * self.source.speed / self.duration)
            .max(1. / (self.duration * self.rate))
            .min(self.hi - self.lo);
        let region = match target {
            Handle::In => {
                let lo = (self.lo + delta).clamp(0., (self.hi - min).max(0.));
                let start = p.beat_after(
                    self.start,
                    (lo - self.lo) * self.duration / self.source.speed,
                );
                self.window(p, lo, self.hi, start)
            }
            Handle::Out => {
                let hi = (self.hi + delta).clamp((self.lo + min).min(1.), 1.);
                self.window(p, self.lo, hi, self.start)
            }
            Handle::Slip => {
                let d = delta.clamp(-self.lo, (1. - self.hi).max(0.));
                self.window(p, self.lo + d, self.hi + d, self.start)
            }
            Handle::FadeIn | Handle::FadeOut => {
                let mut update = AudioUpdate::default();
                let seconds = delta * self.duration / self.source.speed;
                let fade = if target == Handle::FadeIn {
                    let fade = (self.source.fade_in + seconds).clamp(0., self.seconds);
                    update.fade_in = Some(fade);
                    fade
                } else {
                    let fade = (self.source.fade_out - seconds).clamp(0., self.seconds);
                    update.fade_out = Some(fade);
                    fade
                };
                return (
                    edit(self.id, update),
                    format!("{}   {}", target.name(), time(fade)),
                );
            }
            Handle::Seek => unreachable!(),
        };
        let Edit::Clip {
            audio: Some(update),
            length: Some(beats),
            start: Some(at),
            ..
        } = &region
        else {
            unreachable!()
        };
        let start = update.offset.unwrap();
        let length = p.duration(*at, *beats);
        let end = start + length * self.source.speed;
        (
            region,
            format!(
                "{}   {:.3} – {:.3} s   ·   {} long",
                target.name(),
                start,
                end,
                time(length)
            ),
        )
    }

    fn handles(self, width: f32, focus: bool) -> [f32; 4] {
        let (left, right) = if focus {
            (0., width)
        } else {
            (self.lo as f32 * width, self.hi as f32 * width)
        };
        let inset = 9f32.min((right - left) * 0.28);
        let scale = ((right - left) - 2. * inset).max(0.);
        let fade_in = left + inset + scale * (self.source.fade_in / self.seconds) as f32;
        let fade_out = right - inset - scale * (self.source.fade_out / self.seconds) as f32;
        [left, right, fade_in, fade_out]
    }

    fn fit(self, p: &Project) -> Option<(String, f64)> {
        let first = p.measure(self.start);
        let width = first.end - first.start;
        let (target, bars) = if self.beats < 0.75 * width {
            (2f64.powf(self.beats.log2().round()).max(0.25), 0)
        } else {
            let end = p.measure(first.start + self.beats);
            let next = usize::from(first.start + self.beats >= (end.start + end.end) * 0.5);
            let n = (end.index + next).max(first.index + 1);
            (p.bar_start(n) - first.start, n - first.index)
        };
        let speed = self.source.speed * self.seconds / p.duration(self.start, target);
        let label = if bars > 0 {
            format!("Fit {bars} bar{}", if bars == 1 { "" } else { "s" })
        } else if target == 1. {
            "Fit 1 beat".into()
        } else {
            format!("Fit {target} beats")
        };
        (0.25..=4.).contains(&speed).then_some((label, speed))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Seek,
    In,
    Out,
    FadeIn,
    FadeOut,
    Slip,
}

impl Handle {
    fn name(self) -> &'static str {
        match self {
            Self::In => "Trim start",
            Self::Out => "Trim end",
            Self::Slip => "Slip audio",
            Self::FadeIn => "Fade in",
            Self::FadeOut => "Fade out",
            Self::Seek => "Cue audio",
        }
    }

    fn at(d: &Drag, [left, right, fade_in, fade_out]: [f32; 4]) -> Self {
        if d.press_mods.alt {
            return Self::Slip;
        }
        let a = (d.x - fade_in).abs();
        let b = (d.x - fade_out).abs();
        if d.y < 21. && a.min(b) < 13. {
            return if a <= b { Self::FadeIn } else { Self::FadeOut };
        }
        let a = (d.x - left).abs();
        let b = (d.x - right).abs();
        if a.min(b) < 12. {
            return if a <= b { Self::In } else { Self::Out };
        }
        Self::Seek
    }
}

fn drag(s: &mut Studio, id: u64, d: &mut Drag) {
    let p = s.session.project();
    let Some(r) = p.clip(id).and_then(|(_, c)| Region::new(p, c)) else {
        return;
    };
    let focus = s.ui.audio_focus;
    let handles = r.handles(d.w, focus);
    if d.phase == Phase::Down {
        s.selection.clips.clear();
        s.ui.clip_focus = true;
        d.data = Handle::at(d, handles) as u8 as f32;
    }
    let target = [
        Handle::Seek,
        Handle::In,
        Handle::Out,
        Handle::FadeIn,
        Handle::FadeOut,
        Handle::Slip,
    ][d.data as usize];
    if d.phase == Phase::Up {
        if target == Handle::Seek {
            s.ui.value_tip = None;
        } else {
            s.end_trial(target.name(), d);
        }
        return;
    }
    if target == Handle::Seek {
        let progress = ((d.x - handles[0]) / (handles[1] - handles[0]).max(0.01)).clamp(0., 1.);
        s.act(Command::Seek {
            beat: p.beat_after(r.start, r.seconds * progress as f64),
        });
        s.ui.value_tip = Some(format!(
            "Cue   {}   ·   {:.3} s",
            s.project().stamp(s.status.beat),
            progress as f64 * r.seconds
        ));
        return;
    }
    if d.phase == Phase::Down && d.clicks < 2 {
        s.ui.value_tip = Some(format!("{}   ·   Shift for fine control", target.name()));
        return;
    }
    let delta = if d.clicks >= 2 {
        match target {
            Handle::In | Handle::FadeIn => -1.,
            Handle::Out | Handle::FadeOut => 1.,
            _ => 0.,
        }
    } else {
        let scale = if focus { r.hi - r.lo } else { 1. };
        let fine = if d.press_mods.shift { 0.1 } else { 1. };
        d.dx as f64 / d.w as f64 * scale * fine
    };
    let (change, label) = r.change(p, target, delta);
    s.trial(&[change]);
    s.ui.value_tip = Some(label);
}

fn time(seconds: f64) -> String {
    if seconds < 1. {
        format!("{:.0} ms", seconds * 1000.)
    } else {
        format!("{seconds:.2} s")
    }
}

pub fn toolbar(mut t: El, s: &Studio, x: f32, mut end: f32, y: f32) -> El {
    let Some(c) = s.clip() else { return t };
    for (key, label, icon, f) in [
        (
            "options",
            "Audio clip tools",
            &MORE,
            (|s: &mut Studio| s.open(Modal::Clip)) as fn(&mut Studio),
        ),
        (
            "duplicate",
            "Duplicate audio · Ctrl D",
            &DUP,
            Studio::duplicate_clip,
        ),
        ("loop", "Loop this audio clip", &REPEAT, Studio::loop_clip),
        ("split", "Split at the playhead", &CUT, Studio::split_clip),
        ("cue", "Play from the clip start", &PLAY, |s| {
            if let Some(c) = s.clip() {
                s.act(Command::Seek { beat: c.start });
                s.act(Command::Play);
            }
        }),
        ("takes", "Punch & comp takes", &MIC, Studio::open_takes),
    ] {
        let available = end - x;
        if available < 34. {
            break;
        }
        if key == "cue" && available < 68. {
            continue;
        }
        let size = if key == "takes" && available >= 79. {
            77.
        } else if key == "split" && available >= 74. + 34. + 79. {
            72.
        } else {
            32.
        };
        end -= size + 2.;
        let b = if key == "takes" && size > 32. {
            titled("audio-takes", "Takes", icon, size, mint(), f).help(label)
        } else if size > 32. {
            titled("audio-split", "Split", icon, size, main(), f).help(label)
        } else {
            tool(
                format!("audio-{key}"),
                label,
                icon,
                match key {
                    "cue" => accent(),
                    "takes" => mint(),
                    _ => main(),
                },
                f,
            )
        };
        t = t.child(b.absolute(end, y));
    }
    if end - x > 94. {
        let name = format!(
            "{}   ·   {}",
            c.name,
            time(s.project().duration(c.start, c.length))
        );
        let size = (end - x - 8.).min(244.);
        t = t.child(
            action("audio-info", "Name and clip tools", size, 30.)
                .gap(7.)
                .child(panel(7., 7., accent_for(s)).radius(3.5))
                .child(txt(name, 12., 560., main()).max_w(size - 25.))
                .on_press(|s: &mut Studio| s.open(Modal::Clip))
                .absolute(end - size - 5., y + 1.),
        );
    }
    t
}

fn tools(s: &Studio, r: Region, w: f32) -> El {
    let id = r.id;
    let color = accent_for(s);
    let compact = w < 740.;
    let mut tools = row().size(w, 30.).gap(6.).center_y();
    for (control, key, size) in [
        (Control::ClipGain(id), "audio-gain", 117.),
        (Control::Speed(id), "audio-speed", 113.),
    ] {
        let value = control.read(s.project());
        let b = action(
            key,
            control.name(),
            if compact { size - 16. } else { size },
            28.,
        )
        .fill(raised())
        .gap(6.)
        .child(label(control.name(), 11.5, sub()))
        .child(txt(control.format(value), 12., 640., main()));
        tools = tools.child(scrub(b, control, value));
    }
    let rev = r.source.reverse;
    tools = tools.child(
        chip(
            "audio-reverse",
            "Reverse",
            74.,
            if rev { color } else { raised() },
            if rev { ink() } else { main() },
            move |s| {
                s.edit(
                    "Reverse audio",
                    vec![edit(
                        id,
                        AudioUpdate {
                            reverse: Some(!rev),
                            ..Default::default()
                        },
                    )],
                );
            },
        )
        .help("Play the source window backwards"),
    );
    if w >= 612.
        && let Some((name, speed)) = r.fit(s.project())
    {
        tools = tools.child(
            chip(
                "audio-fit",
                "Tape fit",
                if compact { 79. } else { 100. },
                raised(),
                main(),
                move |s| {
                    s.edit(
                        "Fit audio to grid",
                        vec![edit(
                            id,
                            AudioUpdate {
                                speed: Some(speed),
                                ..Default::default()
                            },
                        )],
                    );
                },
            )
            .help(format!(
                "{name} · Varispeed changes pitch as well as length"
            )),
        );
    }
    tools = tools
        .child(
            tool(
                "audio-zoom",
                "Toggle full source / zoom to trim",
                &FIT,
                if s.ui.audio_focus { color } else { sub() },
                |s| {
                    s.ui.audio_focus = !s.ui.audio_focus;
                },
            )
            .h(28.),
        )
        .child(
            tool(
                "audio-reset",
                "Restore the full recording and reset fades, speed, direction and gain",
                &UNDO,
                sub(),
                move |s| {
                    let mut change = r.window(s.project(), 0., 1., r.start);
                    if let Edit::Clip { length, audio, .. } = &mut change {
                        *length = Some(s.project().beat_span(r.start, r.duration));
                        *audio = Some(AudioUpdate {
                            offset: Some(0.),
                            gain: Some(1.),
                            speed: Some(1.),
                            reverse: Some(false),
                            fade_in: Some(0.),
                            fade_out: Some(0.),
                            ..Default::default()
                        });
                    }
                    s.ui.audio_focus = false;
                    s.edit("Restore full recording", vec![change]);
                },
            )
            .h(28.),
        );
    tools = tools.child(el().grow(1.));
    if w >= 865. {
        if w >= 1010. {
            let msg = format!(
                "{:.3} – {:.3} s   ·   {}   ·   {:.1} kHz",
                r.source.offset,
                r.source.offset + r.seconds * r.source.speed,
                time(r.seconds),
                r.rate / 1000.
            );
            tools = tools.child(label(msg, 11.5, sub()).max_w(w - 865.));
        }
        tools = tools.child(
            titled("audio-midi", "Add notes", &KEYS, 116., main(), add_notes)
                .h(28.)
                .help("Layer an editable MIDI phrase over this audio clip"),
        );
    }
    tools = tools.child(
        chip(
            "audio-stretch",
            if compact {
                "Stretch"
            } else {
                "Stretch & pitch"
            },
            if compact { 68. } else { 112. },
            mint().alpha(0.12),
            mint(),
            |s| s.open(Modal::Stretch),
        )
        .help("Fit bars without changing pitch · Transpose without changing length"),
    );
    let melody = if compact {
        chip(
            "audio-melody",
            "Melody",
            70.,
            lilac().alpha(0.13),
            lilac(),
            |s| s.open(Modal::Melody),
        )
    } else {
        titled("audio-melody", "Melody", &NOTES, 99., lilac(), |s| {
            s.open(Modal::Melody)
        })
        .fill(lilac().alpha(0.13))
    };
    tools.child(
        melody
            .h(28.)
            .help("Try a voice, whistle or lead as editable notes · Ctrl M"),
    )
}

pub(super) fn add_notes(s: &mut Studio) {
    if let (Some(track), Some(c)) = (s.selection.track, s.clip()) {
        s.edit(
            "New MIDI phrase",
            vec![Edit::AddClip {
                track,
                id: None,
                name: Some("On keys".into()),
                start: c.start,
                length: c.length.max(1.),
                notes: vec![],
            }],
        );
    }
}

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let (Some(c), p) = (s.clip(), s.project()) else {
        return el();
    };
    let Some(r) = Region::new(p, c) else {
        return el();
    };
    let Some(sample) = p.sample(r.source.source) else {
        return el();
    };
    if sample.missing() {
        return panel(w, h, surface()).center().child(
            row()
                .gap(14.)
                .center_y()
                .child(
                    txt(format!("Missing audio · {}", sample.name), 13., 620., red())
                        .max_w((w - 175.).max(1.)),
                )
                .child(
                    titled("relink-audio", "Relink audio", &OPEN, 130., ink(), |s| {
                        s.open(Modal::Import)
                    })
                    .fill(accent()),
                ),
        );
    }
    let color = accent_for(s);
    let focus = s.ui.audio_focus;
    let id = r.id;
    let pad = if w < 600. { 7. } else { 14. };
    let width = w - 2. * pad;
    let stripe = h >= 172.;
    let height = (h - 48. - if stripe { 24. } else { 0. }).max(52.);
    let [left, right, fade_in, fade_out] = r.handles(width, focus);
    s.ui.live.audio_range.set((left, right));
    let signal = wave::detail(s.project(), sample, c, r, [width, height], color, focus);
    let mut plot = panel(width,height,base()).radius(6.).clip_rounded(6.)
        .key("audio-wave").label("Stereo waveform")
        .child(canvas(signal).size(width,height).absolute(0.,0.).inert())
        .child(panel(left,height,base().alpha(0.72)).absolute(0.,0.).inert())
        .child(panel(width-right,height,base().alpha(0.72)).absolute(right,0.).inert())
        .child(live::cursor(height,&s.ui.live.audio,false))
        .cursor(Cursor::Crosshair)
        .help("Click to cue · Drag edges to trim · Drag top dots to fade · Alt-drag to slip · Shift for fine control")
        .on_drag(move |s:&mut Studio,d,tx| {tx.instant();drag(s,id,d);});
    for (x, handle, dot) in [(left, left, fade_in), (right - 2., right - 9., fade_out)] {
        plot = plot
            .child(panel(2., height, color).absolute(x, 0.).inert())
            .child(
                panel(9., 25., color)
                    .radius(2.)
                    .absolute(handle, height * 0.5 - 12.5)
                    .child(panel(1.5, 13., ink().alpha(0.65)).absolute(3.75, 6.))
                    .cursor(Cursor::ResizeEw),
            )
            .child(
                panel(10., 10., main())
                    .radius(5.)
                    .border(1.5, ink())
                    .absolute(dot - 5., 5.)
                    .cursor(Cursor::ResizeEw),
            );
    }
    let mut body = panel(w, h, surface())
        .clip_rounded(0.)
        .child(tools(s, r, width).absolute(pad, 5.))
        .child(plot.absolute(pad, 40.));
    if stripe {
        let info = format!(
            "Fade in {}   ·   Fade out {}",
            time(r.source.fade_in),
            time(r.source.fade_out)
        );
        let msg = format!(
            "{}   ·   {}   ·   {}",
            if sample.disk.is_some() {
                "Disk · Stereo"
            } else {
                "Stereo"
            },
            sample.name,
            time(sample.seconds())
        );
        body = body.child(
            row()
                .size(width, 22.)
                .center_y()
                .absolute(pad, h - 27.)
                .child(label(msg, 11.5, sub()).max_w(width - 229.))
                .child(el().grow(1.))
                .child(label(info, 11.5, main())),
        );
    }
    body
}
