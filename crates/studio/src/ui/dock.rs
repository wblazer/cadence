use super::{
    Modal,
    controls::{Control, knob},
    icons::*,
    layout::Layout,
    mixer, piano,
    style::*,
};
use crate::Studio;
use cadence_core::*;
use rune::{Color, Cursor, El, Icon, Phase, Shape, canvas, el};

pub fn view(s: &Studio, l: Layout) -> El {
    let h = l.dock_body();
    let mut dock = panel(l.w, l.dock_h, surface())
        .key("dock")
        .child(toolbar(s, l).absolute(0., 0.));
    let w = if s.selection.panel == Panel::Notes && !s.audio_clip() {
        l.rack_w()
    } else {
        0.
    };
    let body = match s.selection.panel {
        Panel::Notes if s.audio_clip() => super::audio::view(s, l.w, h),
        Panel::Notes if s.using_steps() => super::beats::view(s, l.w - w, h),
        Panel::Notes => piano::view(s, l.w - w, h),
        Panel::Sound => super::sound::view(s, l.w, h),
        Panel::Mix => mixer::view(s, l.w, h),
        Panel::Automation => super::automation::view(s, l),
        Panel::History => super::history::view(s, l.w, h),
        Panel::Grid => unreachable!(),
    };
    if w > 0. {
        dock = dock.child(rack(s, w, h).absolute(0., l.tabs));
    }
    let grip = el()
        .key("split")
        .size(l.w, 6.)
        .cursor(Cursor::ResizeNs)
        .child(panel(l.w, 1., line()).absolute(0., 2.))
        .child(
            panel(40., 3., c(0x63626b))
                .radius(2.)
                .absolute((l.w - 40.) / 2., 1.),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = s.ui.split;
            }
            s.ui.split = if d.cancelled() {
                d.data
            } else if d.clicks >= 2 {
                0.57
            } else {
                (d.data + d.dy / (l.h - l.top() - l.footer)).clamp(0.24, 0.78)
            };
        });
    dock.child(body.absolute(w, l.tabs))
        .child(grip.absolute(0., -2.))
}

fn tab(panel: Panel) -> (&'static Icon, &'static str, f32) {
    match panel {
        Panel::Notes => (&NOTES, "Piano roll", 101.),
        Panel::Sound => (&SOUND, "Sound", 83.),
        Panel::Mix => (&MIX, "Mixer", 78.),
        Panel::Automation => (&MOTION, "Automation", 118.),
        Panel::History => (&HISTORY, "History", 88.),
        Panel::Grid => (&GRID, "Grid", 74.),
    }
}

impl Studio {
    pub(in crate::ui) fn show_panel(&mut self, p: Panel) {
        self.selection.panel = p;
        if p == Panel::History {
            self.ui.history_pick = None;
        }
        if p == Panel::Automation
            && let Some(t) = self.track()
            && !t.automation.iter().any(|a| a.param == self.ui.param)
            && let Some(line) = t.automation.first()
        {
            self.ui.param = line.param;
        }
        self.ui.clip_focus = false;
    }
}

fn toolbar(s: &Studio, l: Layout) -> El {
    let h = l.tabs;
    let mut t = panel(l.w, h, c(0x202025))
        .key("dock-tools")
        .child(rule(0., h - 1., l.w, 1.));
    let mut x = 10.;
    for p in [
        Panel::Notes,
        Panel::Sound,
        Panel::Mix,
        Panel::Automation,
        Panel::History,
    ] {
        let (g, name, width) = if p == Panel::Notes && s.audio_clip() {
            (&MIC, "Audio", 82.)
        } else if p == Panel::Notes
            && s.ui.drum_steps
            && s.track()
                .is_some_and(|t| t.patch.instrument == Instrument::Kit && t.patch.graph.is_none())
        {
            (&ARP, "Steps", 81.)
        } else {
            tab(p)
        };
        let icon_only = (l.w < 905. && matches!(p, Panel::Automation | Panel::History))
            || (l.tiny && s.selection.panel != p);
        let active = s.selection.panel == p;
        let color = if active { main() } else { sub() };
        let width = if icon_only { 34. } else { width };
        let mut tab = action(format!("panel-{p:?}"), name, width, 30.)
            .gap(7.)
            .child(glyph(g, 16., if active { accent() } else { color }))
            .on_press(move |s: &mut Studio| s.show_panel(p));
        if !icon_only {
            tab = tab.child(txt(name, 12.5, if active { 640. } else { 510. }, color));
        }
        t = t.child(tab.absolute(x, (h - 30.) * 0.5));
        if active {
            t = t.child(panel(width - 16., 2., accent()).absolute(x + 8., h - 2.));
        }
        x += width + 2.;
    }
    let y = (h - 32.) * 0.5;
    if s.multiple_clips() {
        return super::phrases::toolbar(s, t, x, l.w - 10., y);
    }
    let mut end = l.w - 11.;
    let ideas_w = if l.tiny { 32. } else { 82. };
    end -= ideas_w;
    let ideas = if l.tiny {
        tool("ideas", "Make a variation", &MAGIC, lilac(), |s| {
            s.open(Modal::Ideas)
        })
    } else {
        titled("ideas", "Ideas", &MAGIC, ideas_w, lilac(), |s| {
            s.open(Modal::Ideas)
        })
    };
    t = t.child(ideas.fill(lilac().alpha(0.105)).absolute(end, y));
    end -= 9.;
    if s.selection.panel == Panel::Notes && !s.audio_clip() && end - x > 470. {
        end -= 97.;
        t = t.child(
            titled("chords", "Chords", &KEYS, 92., lilac(), |s| {
                s.open(Modal::Chords)
            })
            .help("Play and arrange chords · Ctrl K")
            .absolute(end, y),
        );
    }
    match s.selection.panel {
        Panel::Notes if s.audio_clip() => {
            t = super::audio::toolbar(t, s, x, end, y);
        }
        Panel::Notes => {
            if s.track()
                .is_some_and(|t| t.patch.instrument == Instrument::Kit && t.patch.graph.is_none())
            {
                let show = s.ui.drum_steps;
                let name = if show { "Piano roll" } else { "Steps" };
                let width = if show { 92. } else { 75. };
                end -= width + 5.;
                t = t.child(
                    titled(
                        "beat-mode",
                        name,
                        if show { &KEYS } else { &ARP },
                        width,
                        main(),
                        move |s| {
                            s.ui.drum_steps = !show;
                        },
                    )
                    .fill(raised())
                    .absolute(end, y),
                );
            }
            if end - x > 36. {
                end -= 32.;
                t = t.child(
                    tool("note-options", "Clip and note tools", &MORE, main(), |s| {
                        s.open(Modal::Clip)
                    })
                    .absolute(end, y),
                );
            }
            let guides = !s.using_steps() && s.clip().is_some();
            if end - x > if guides { 146. } else { 79. } {
                end -= 76.;
                t = t.child(
                    action("grid-resolution", "Snap to grid", 73., 28.)
                        .fill(raised())
                        .gap(5.)
                        .child(glyph(&ROLL, 13., sub()))
                        .child(txt(grid_name(s.ui.grid), 12., 600., main()))
                        .child(glyph(&DOWN, 12., sub()))
                        .on_press(|s: &mut Studio| s.open(Modal::Snap))
                        .absolute(end, y + 2.),
                );
            }
            if guides && end - x > 68. {
                let width = (end - x - 4.).min(91.);
                end -= width + 4.;
                t = t.child(piano::guide_button(s, width).absolute(end, y + 2.));
            }
            if end - x > 40. {
                end -= 36.;
                t = t.child(
                    tool(
                        "quantize",
                        "Quantize notes · Q",
                        &SCAN,
                        sub(),
                        Studio::quantize,
                    )
                    .absolute(end, y),
                );
            }
            if end - x > 77. {
                end -= 72.;
                t = t
                    .child(
                        tool(
                            "loop-clip",
                            "Loop this clip",
                            &REPEAT,
                            sub(),
                            Studio::loop_clip,
                        )
                        .absolute(end, y),
                    )
                    .child(
                        tool(
                            "duplicate",
                            "Duplicate · Ctrl D",
                            &DUP,
                            sub(),
                            Studio::duplicate,
                        )
                        .absolute(end + 32., y),
                    );
            }
            if let Some(clip) = s.clip()
                && end - x > 93.
            {
                let take = s.recording.as_ref().filter(|take| take.clip == clip.id);
                let name = if let Some(take) = take {
                    format!("Take · {}", note_count(take.notes.len()))
                } else if guides && !s.ui.clip_focus && !s.selection.notes.is_empty() {
                    format!("{} selected  ·  {}", s.selection.notes.len(), clip.name)
                } else if end - x > 188. {
                    format!("{}  ·  {}", clip.name, note_count(clip.notes.len()))
                } else {
                    clip.name.clone()
                };
                let tw = (end - x - 12.).min(195.);
                t = t.child(
                    action("clip-info", "Edit clip", tw, 30.)
                        .gap(7.)
                        .child(
                            panel(7., 7., if take.is_some() { red() } else { accent_for(s) })
                                .radius(3.5),
                        )
                        .child(txt(name, 12., 560., main()).max_w(tw - 28.))
                        .on_press(|s: &mut Studio| s.open(Modal::Clip))
                        .absolute(end - tw - 6., y + 1.),
                );
            }
        }
        Panel::Mix => {
            if end - x > 88. {
                t = t.child(
                    titled("open-grid", "Grid", &GRID, 74., main(), |s| {
                        s.enter_grid(false)
                    })
                    .fill(raised())
                    .absolute(end - 78., y),
                );
            }
            if end - x > 197. {
                t = t.child(
                    titled("all-presets", "Presets", &TUNE, 91., main(), |s| {
                        s.open(Modal::Presets)
                    })
                    .absolute(end - 177., y),
                );
            }
        }
        Panel::Sound => {
            if end - x > 200. {
                let sending = s.track().map_or(0, |t| {
                    t.inserts.len()
                        + t.plugins
                            .iter()
                            .filter(|p| p.kind == PluginKind::Effect)
                            .count()
                });
                let text = format!(
                    "{}  ·  {sending} FX",
                    s.track().map_or("Master", |t| t.name.as_str())
                );
                t = t.child(
                    action("channel-settings", "Track menu", 185., 30.)
                        .gap(7.)
                        .child(panel(7., 7., accent_for(s)).radius(4.))
                        .child(txt(text, 12., 600., main()).max_w(144.))
                        .child(glyph(&CHEVRON, 13., sub()))
                        .on_press(|s: &mut Studio| s.open(Modal::Track))
                        .absolute(end - 190., y + 1.),
                );
            }
        }
        Panel::Automation => {
            if end - x > 76. {
                t = t.child(
                    chip(
                        "auto-snap",
                        &grid_name(s.ui.grid),
                        68.,
                        raised(),
                        main(),
                        |s| s.open(Modal::Snap),
                    )
                    .absolute(end - 70., y + 2.),
                );
            }
            if end - x > 181. {
                t = t.child(
                    titled("clear-line", "Clear line", &TRASH, 102., sub(), |s| {
                        if let Some(track) = s.selection.track {
                            s.edit(
                                "Clear automation",
                                vec![Edit::Automate {
                                    track,
                                    param: s.ui.param,
                                    points: vec![],
                                }],
                            );
                        }
                    })
                    .absolute(end - 178., y),
                );
            }
        }
        Panel::History => {
            if end - x > 104. {
                t = t.child(
                    titled("history-undo", "Undo", &UNDO, 87., sub(), |s| {
                        s.ui.history_pick = None;
                        s.act(Command::Undo);
                    })
                    .absolute(end - 90., y),
                );
            }
            if end - x > 190. {
                t = t.child(
                    titled("history-redo", "Redo", &REDO, 87., sub(), |s| {
                        s.ui.history_pick = None;
                        s.act(Command::Redo);
                    })
                    .absolute(end - 183., y),
                );
            }
        }
        Panel::Grid => (),
    }
    t
}

pub fn rack(s: &Studio, w: f32, h: f32) -> El {
    let Some(t) = s.track() else {
        return panel(w, h, surface());
    };
    let color = lane(t.color);
    let key = t.id;
    let mut rack = panel(w, h, c(0x212126))
        .key("instrument")
        .clip_rounded(0.)
        .child(rule(w - 1., 0., 1., h));
    let name = action("preset", "Change sound", w - 20., 34.)
        .justify_between()
        .px(4.)
        .child(txt(voice_name(t), 16., 670., main()).max_w(w - 56.))
        .child(glyph(&CHEVRON, 14., sub()))
        .on_press(|s: &mut Studio| s.open(Modal::Presets));
    rack = rack.child(name.absolute(10., 7.));
    let icon_h = if h > 226. { 36. } else { 0. };
    let pad_h = (h - 122. - icon_h).clamp(31., 150.);
    let pad_w = w - 26.;
    let graph = panel(pad_w, pad_h, base().mix(color, 0.022))
        .key("sound-pad")
        .radius(7.)
        .clip_rounded(7.)
        .cursor(Cursor::Pointer)
        .help("Play a note · Click the sound name for more presets")
        .child(
            canvas(
                if t.patch.instrument == Instrument::Sampler
                    && let Some(sample) = s.project().sampler(t)
                {
                    super::arrange::waveform(
                        sample,
                        pad_w,
                        pad_h,
                        color,
                        t.patch.sample_start,
                        t.patch.sample_end,
                    )
                } else {
                    contours(&t.patch, color, pad_w, pad_h)
                },
            )
            .size(pad_w, pad_h)
            .absolute(0., 0.)
            .inert(),
        )
        .on_drag(|s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = s.ui.center_pitch.clamp(12, 115) as f32;
                s.key_down(d.data as u8, 0.85);
            } else if d.phase == Phase::Up {
                s.key_up(d.data as u8);
            }
        });
    rack = rack.child(graph.absolute(12., 42.));
    let knob_w = (w - 16.) / 3.;
    let d = if h < 228. { 36. } else { 41. };
    for (i, param) in [Param::Tone, Param::Motion, Param::Reverb]
        .into_iter()
        .enumerate()
    {
        let dial = knob(
            s,
            &format!("quick-{param:?}"),
            Control::Track(key, param),
            color,
            d,
            knob_w,
            false,
        );
        rack = rack.child(dial.absolute(8. + i as f32 * knob_w, 53. + pad_h));
    }
    if icon_h > 0. {
        let more = titled("sound-edit", "Edit sound", &TUNE, w - 88., main(), |s| {
            s.selection.panel = Panel::Sound
        })
        .fill(raised())
        .h(29.);
        let grid = titled("grid", "Grid", &GRID, 59., sub(), |s| s.enter_grid(false)).h(29.);
        rack = rack
            .child(more.absolute(12., h - 37.))
            .child(grid.absolute(w - 70., h - 37.));
    }
    rack
}

pub fn contours(p: &Patch, color: Color, w: f32, h: f32) -> Shape {
    if let Some(sample) = &p.sample
        && p.instrument == Instrument::Sampler
    {
        return super::arrange::waveform(sample, w, h, color, p.sample_start, p.sample_end);
    }
    let mut shape = Shape::new();
    let n = ((h / 3.4) as usize).clamp(9, 32);
    let steps = (w / 2.3).ceil().clamp(44., 170.) as usize;
    for i in 0..n {
        let depth = i as f32 / (n - 1) as f32;
        let z = 1. - depth;
        let mut path = Vec::with_capacity(steps + 1);
        let shift = (depth - 0.5) * (0.6 + p.motion);
        let a = (1. + p.tone * 1.8) * std::f32::consts::TAU;
        for j in 0..=steps {
            let x = j as f32 / steps as f32;
            let rel = x - 0.5;
            let window = (std::f32::consts::PI * x).sin().powi(2);
            let lobe = (1. - (rel * 2.3 + shift).abs()).max(0.);
            let ripple = (a * (x + shift * 0.24) + p.fm * 3.).sin() * 0.65
                + (a * 1.8 * (x - shift * 0.09)).sin() * 0.35;
            let vertical = 0.41 + depth * 0.50
                - window * (lobe * 0.35 + ripple * 0.19) * (0.75 + p.width * 0.45);
            path.push([x * w, vertical.clamp(0.015, 0.97) * h]);
        }
        shape = shape.stroke(path, 0.95, color.alpha(0.28 + z * 0.63));
    }
    shape
}

impl Studio {
    pub fn target_notes(&self) -> Option<Vec<u64>> {
        if self.selection.notes.is_empty() {
            None
        } else {
            Some(self.selection.notes.clone())
        }
    }

    pub fn quantize(&mut self) {
        if let Some(clip) = self.selection.clip {
            self.edit(
                "Quantize notes",
                vec![Edit::Quantize {
                    clip,
                    notes: self.target_notes(),
                    grid: self.ui.grid,
                    strength: None,
                }],
            );
        }
    }

    pub fn duplicate(&mut self) {
        if self.ui.clip_focus || self.selection.notes.is_empty() {
            self.duplicate_clip();
            return;
        }
        let Some(c) = self.clip() else { return };
        let selected: std::collections::HashSet<_> = self.selection.notes.iter().copied().collect();
        let mut notes: Vec<_> = c
            .notes
            .iter()
            .filter(|n| selected.contains(&n.id))
            .copied()
            .collect();
        if notes.is_empty() {
            return;
        }
        let lo = notes.iter().map(|n| n.start).fold(f64::MAX, f64::min);
        let end = notes
            .iter()
            .map(|n| n.start + n.length)
            .fold(0f64, f64::max);
        let shift = ((end - lo) / self.ui.grid - 1e-9).ceil().max(1.) * self.ui.grid;
        for n in &mut notes {
            n.id = 0;
            n.start += shift;
        }
        self.add_note_group(
            "Duplicate notes",
            notes.into_iter().map(Into::into).collect(),
        );
    }
}
