mod motion;
mod voice;

use super::{
    Modal, SoundPage,
    controls::{Control, Field, knob, scrub},
    dock, effects,
    icons::*,
    style::*,
};
use crate::Studio;
use cadence_core::*;
use rune::{Color, Cursor, El, Phase, ScrollSpec, Shape, canvas, col, el, row};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Primary,
    Layer,
    WaveA,
    WaveB,
    Source(usize),
    Target(usize),
    Insert,
}

impl Pick {
    pub fn title(self) -> &'static str {
        match self {
            Self::Primary => "Sound source",
            Self::Layer => "Layer a second voice",
            Self::WaveA => "Oscillator A",
            Self::WaveB => "Oscillator B",
            Self::Source(_) => "Modulate with",
            Self::Target(_) => "Send modulation to",
            Self::Insert => "Insert effect",
        }
    }
    pub fn width(self) -> f32 {
        match self {
            Self::Insert => 608.,
            Self::Primary | Self::Layer => 480.,
            _ => 328.,
        }
    }
}

impl Studio {
    pub fn enter_grid(&mut self, fx: bool) {
        self.selection.panel = Panel::Grid;
        self.grid.show_effect(fx);
    }

    fn patch(&mut self, label: &str, patch: PatchUpdate) {
        if let Some(track) = self.selection.track {
            self.edit(label, vec![Edit::Patch { track, patch }]);
        }
    }

    fn route_change(&mut self, index: usize, change: impl FnOnce(&mut Modulation)) {
        let Some(t) = self.track() else {
            return;
        };
        let mut mods = t.patch.mods.clone();
        if let Some(route) = mods.get_mut(index) {
            change(route);
            self.patch(
                "Change modulation",
                PatchUpdate {
                    mods: Some(mods),
                    ..Default::default()
                },
            );
        }
    }
}

fn source_name(s: Source) -> &'static str {
    if s == Source::Lfo { "LFO" } else { s.name() }
}

fn pick_item(
    key: impl Into<String>,
    name: &str,
    active: bool,
    w: f32,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    action(key, name, w, 35.)
        .px(9.)
        .gap(7.)
        .fill(if active {
            accent().alpha(0.1)
        } else {
            raised()
        })
        .child(txt(name, 13., 580., if active { accent() } else { main() }))
        .child(el().grow(1.))
        .child(glyph(&CHECK, 15., if active { accent() } else { clear() }))
        .on_press(move |s: &mut Studio| {
            s.ui.modal = None;
            f(s);
        })
}

pub fn picker(s: &Studio, pick: Pick, w: f32) -> El {
    if pick == Pick::Insert {
        return effects::library(w);
    }
    let Some(track) = s.track() else {
        return label("Choose a track first", 13., sub());
    };
    let p = &track.patch;
    let mut list = col().gap(5.).w(w);
    match pick {
        Pick::Primary | Pick::Layer => {
            let layer = pick == Pick::Layer;
            let mut grid = row().gap(6.).w(w).flex_wrap();
            let width = (w - 6.) / 2.;
            if layer {
                grid = grid.child(pick_item(
                    "remove-layer",
                    "Off",
                    p.layer.is_none(),
                    width,
                    |s| {
                        s.patch(
                            "Remove layer",
                            PatchUpdate {
                                clear_layer: Some(true),
                                ..Default::default()
                            },
                        )
                    },
                ));
            }
            for &kind in Instrument::ALL {
                if kind == Instrument::Sampler && s.project().sampler(track).is_none() {
                    continue;
                }
                let active = if layer {
                    p.layer == Some(kind)
                } else {
                    p.graph.is_none() && p.instrument == kind
                };
                let name = kind.name();
                let item = pick_item(format!("source-{kind:?}"), name, active, width, move |s| {
                    let patch = if layer {
                        PatchUpdate {
                            layer: Some(kind),
                            ..Default::default()
                        }
                    } else {
                        PatchUpdate {
                            instrument: Some(kind),
                            clear_graph: Some(true),
                            ..Default::default()
                        }
                    };
                    s.patch(
                        if layer {
                            "Layer voice"
                        } else {
                            "Change source"
                        },
                        patch,
                    );
                    if !s.status.playing {
                        s.audition(if kind == Instrument::Kit { 36 } else { 60 });
                    }
                });
                grid = grid.child(item);
            }
            list = list.child(grid);
            if !layer {
                list = list.child(titled(
                    "build-graph",
                    "Design in Grid",
                    &GRID,
                    w,
                    lilac(),
                    |s| {
                        s.ui.modal = None;
                        s.enter_grid(false);
                    },
                ));
            }
        }
        Pick::WaveA | Pick::WaveB => {
            let a = pick == Pick::WaveA;
            for &wave in Wave::ALL {
                let active = if a {
                    p.wave_a == wave
                } else {
                    p.wave_b == wave
                };
                let mut item =
                    pick_item(format!("wave-{wave:?}"), wave.name(), active, w, move |s| {
                        s.patch(
                            "Oscillator shape",
                            PatchUpdate {
                                wave_a: a.then_some(wave),
                                wave_b: (!a).then_some(wave),
                                ..Default::default()
                            },
                        );
                    });
                item = item.child(
                    canvas(voice::wave(wave, 72., 20., accent_for(s)))
                        .size(72., 20.)
                        .absolute(w - 117., 8.),
                );
                list = list.child(item);
            }
        }
        Pick::Source(i) => {
            for &source in Source::ALL {
                list = list.child(pick_item(
                    format!("source-{source:?}"),
                    source_name(source),
                    p.mods.get(i).is_some_and(|m| m.source == source),
                    w,
                    move |s| s.route_change(i, |m| m.source = source),
                ));
            }
        }
        Pick::Target(i) => {
            for &target in Target::ALL {
                list = list.child(pick_item(
                    format!("target-{target:?}"),
                    target.name(),
                    p.mods.get(i).is_some_and(|m| m.target == target),
                    w,
                    move |s| s.route_change(i, |m| m.target = target),
                ));
            }
        }
        Pick::Insert => unreachable!(),
    }
    list
}

fn selector(key: impl Into<String>, name: &str, w: f32, pick: Pick, fg: Color) -> El {
    action(key, pick.title(), w, 27.)
        .fill(raised())
        .gap(5.)
        .px(8.)
        .justify_between()
        .child(txt(name, 12., 620., fg).max_w(w - 29.))
        .child(glyph(&CHEVRON, 12., sub()))
        .on_press(move |s: &mut Studio| s.open(Modal::Pick(pick)))
}

fn value_bar(s: &Studio, key: &str, control: Control, color: Color, w: f32) -> El {
    let (v, color, automated) = control.display(s, color);
    let pos = control.position(v);
    let (left, width) = if control.bounds().0 < 0. {
        (pos.min(0.5), (pos - 0.5).abs())
    } else {
        (0., pos)
    };
    let bar = row()
        .key(key.to_string())
        .size(w, 29.)
        .fill(base())
        .radius(5.)
        .clip_rounded(5.)
        .center_y()
        .px(8.)
        .gap(6.)
        .child(panel(w * width, 29., color.alpha(0.15)).absolute(w * left, 0.))
        .child(panel(2., 29., color.alpha(0.72)).absolute((w * pos - 1.).clamp(0., w - 2.), 0.))
        .child(label(control.name(), 11.5, sub()))
        .child(el().grow(1.));
    if automated {
        return control.automation_link(bar.child(txt("Auto", 11.5, 630., color)));
    }
    scrub(
        bar.child(txt(control.format(v), 11.5, 630., main())),
        control,
        v,
    )
}

fn dial_row(s: &Studio, w: f32, controls: &[Control], prefix: &str, d: f32) -> El {
    let width = w / controls.len() as f32;
    let mut strip = row().w(w).items_start();
    for (i, &control) in controls.iter().enumerate() {
        strip = strip.child(knob(
            s,
            &format!("{prefix}-{i}"),
            control,
            accent_for(s),
            d.min(width - 4.),
            width,
            true,
        ));
    }
    strip
}

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let page = s.ui.sound_page;
    let effects = page == SoundPage::Effects;
    if s.track().is_none() && !effects {
        return panel(w, h, surface()).center().child(
            titled("sound-add", "Add a track", &PLUS, 138., main(), |s| {
                s.open(Modal::AddTrack)
            })
            .fill(raised()),
        );
    }
    let mut rail = row()
        .key("sound-nav")
        .w(w)
        .h(42.)
        .center_y()
        .gap(4.)
        .px(13.);
    let compact = w < 750.;
    let color = if effects && s.ui.fx_master {
        mint()
    } else {
        accent_for(s)
    };
    if let Some(track) = s.track() {
        let bw = if compact {
            (w - 470.).clamp(80., 176.)
        } else {
            195.
        };
        let button = action("sound-name", "Choose a preset", bw, 31.)
            .gap(6.)
            .px(3.)
            .child(glyph(instrument(track.patch.instrument), 17., color))
            .child(
                txt(
                    voice_name(track),
                    if compact { 13. } else { 15. },
                    660.,
                    main(),
                )
                .max_w(bw - 50.),
            )
            .child(el().grow(1.))
            .child(glyph(&CHEVRON, 13., sub()))
            .on_press(|s: &mut Studio| s.open(Modal::Presets));
        rail = rail.child(button).child(el().w(5.));
    }
    for (page_id, name, width) in [
        (SoundPage::Voice, "Voice", 62.),
        (SoundPage::Motion, "Modulation", 98.),
        (SoundPage::Effects, "Effects", 73.),
        (SoundPage::Plugins, "Plug-ins", 80.),
    ] {
        let active = page == page_id;
        rail = rail.child(chip(
            format!("sound-{page_id:?}"),
            name,
            width,
            if active { color.alpha(0.12) } else { clear() },
            if active { color } else { sub() },
            move |s| {
                s.ui.sound_page = page_id;
                if page_id != SoundPage::Effects {
                    s.ui.fx_master = false;
                }
            },
        ));
    }
    rail = rail.child(el().grow(1.));
    if page == SoundPage::Plugins {
        if w >= 660. {
            rail =
                rail.child(label("CLAP  /  VST® 3", 11., dim()).help(super::plugins::VST_CREDIT));
        }
        if w >= 820. {
            rail = rail.child(titled("plug-save", "Save sound", &SAVE, 122., sub(), |s| {
                s.open(Modal::SavePatch)
            }));
        }
    } else if effects && s.track().is_some() && !s.ui.fx_master {
        rail = rail.child(
            titled("fx-grid", "FX Grid", &GRID, 88., lilac(), |s| {
                s.enter_grid(true)
            })
            .fill(raised()),
        );
    } else if s.track().is_some() && w >= 600. {
        if w >= 820. {
            rail = rail.child(titled(
                "sound-save",
                "Save sound",
                &SAVE,
                122.,
                sub(),
                |s| s.open(Modal::SavePatch),
            ));
        }
        rail = rail.child(
            titled("voice-grid", "Grid", &GRID, 74., lilac(), |s| {
                s.enter_grid(false)
            })
            .fill(raised()),
        );
    }
    let child_h = (h - 50.).max(60.);
    let inner_w = w - 28.;
    let inner = match page {
        SoundPage::Voice => voice::view(s, inner_w, child_h),
        SoundPage::Motion => motion::view(s, inner_w, child_h),
        SoundPage::Effects => effects::view(s, inner_w, child_h),
        SoundPage::Plugins => super::plugins::view(s, inner_w, child_h),
    };
    panel(w, h, surface())
        .clip_rounded(0.)
        .key("sound-editor")
        .child(rail.absolute(0., 0.))
        .child(inner.absolute(14., 43.))
}
