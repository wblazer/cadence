mod browser;
mod parameters;
pub(crate) use browser::find_files;

use super::{SoundPage, icons::*, style::*};
use crate::Studio;
use anyhow::{Result, ensure};
use cadence_clap::{Approved, Candidate, Parameter};
use cadence_core::*;
use rune::{Color, Cursor, El, Phase, ScrollSpec, col, el, row};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
};

pub(super) const VST_CREDIT: &str =
    "VST is a registered trademark of Steinberg Media Technologies GmbH.";

#[derive(Default)]
pub(crate) struct State {
    slot: usize,
    page: usize,
    browser: bool,
    review: Option<Candidate>,
    forget: Option<Arc<Approved>>,
    files: Option<(bool, Vec<PathBuf>)>,
    pending: Option<mpsc::Receiver<Result<Done>>>,
    health: Option<(u64, bool, bool, u64)>,
    warned: Option<u64>,
    checked: Option<std::time::Instant>,
}

enum Done {
    Files(bool, Vec<PathBuf>),
    Candidate(Candidate),
    Updated(String),
}

impl Studio {
    pub(crate) fn watching_plugins(&self) -> bool {
        self.selection.panel == Panel::Sound
            && self.ui.sound_page == SoundPage::Plugins
            && self.track().is_some_and(|t| !t.plugins.is_empty())
    }

    pub(crate) fn confirming_plugin(&self) -> bool {
        self.selection.panel == Panel::Sound
            && self.ui.sound_page == SoundPage::Plugins
            && (self.plugins.review.is_some() || self.plugins.forget.is_some())
    }

    pub(crate) fn pump_plugins(&mut self) -> bool {
        let mut changed = false;
        if let Some(done) = self.plugins.pending.as_ref().map(|p| p.try_recv()) {
            match done {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    changed = true;
                    self.plugins.pending = None;
                    match result {
                        Ok(Ok(Done::Candidate(file))) => self.plugins.review = Some(file),
                        Ok(Ok(Done::Files(installed, files))) => {
                            self.plugins.files = Some((installed, files))
                        }
                        Ok(Ok(Done::Updated(message))) => {
                            self.plugins.files = None;
                            self.plugins.browser = true;
                            if !self.launcher.active()
                                && let Some(engine) = &mut self.engine
                            {
                                engine.refresh_plugins();
                            }
                            self.message(message);
                        }
                        Ok(Err(e)) => self.error(format!("{e:#}")),
                        Err(_) => self.error("Could not inspect plug-in file"),
                    }
                }
            }
        }
        if self
            .plugins
            .checked
            .is_none_or(|now| now.elapsed().as_millis() >= 250)
        {
            self.plugins.checked = Some(std::time::Instant::now());
            let failed = self.track_failure();
            if let Some((id, name)) = &failed
                && self.plugins.warned != Some(*id)
            {
                self.error(format!("{name} · plug-in offline. Check Sound → Plug-ins"));
                changed = true;
            }
            self.plugins.warned = failed.map(|(id, _)| id);
        }
        if self.watching_plugins() {
            let current = self.track().and_then(|t| {
                let h = self.engine.as_ref()?.plugin_health(t.id)?;
                Some((t.id, h.ready, h.error.is_some(), h.missed))
            });
            changed |= self.plugins.health != current;
            self.plugins.health = current;
        }
        changed
    }

    fn track_failure(&self) -> Option<(u64, String)> {
        let engine = self.engine.as_ref()?;
        self.project().tracks.iter().find_map(|t| {
            if t.plugins.is_empty() {
                return None;
            }
            engine
                .plugin_health(t.id)?
                .error
                .map(|_| (t.id, t.name.clone()))
        })
    }

    fn shelf_job(&mut self, run: impl FnOnce() -> Result<Done> + Send + 'static) {
        if self.plugins.pending.is_some() {
            return;
        }
        let (send, recv) = mpsc::sync_channel(1);
        let wake = self.services.as_ref().map(|s| s.wake.clone());
        match std::thread::Builder::new()
            .name("cadence-plugin-shelf".into())
            .spawn(move || {
                let _ = send.send(run());
                if let Some(w) = wake {
                    w();
                }
            }) {
            Ok(_) => self.plugins.pending = Some(recv),
            Err(e) => self.error(e.to_string()),
        }
    }

    pub(crate) fn review_plugin(&mut self, path: PathBuf) {
        if self.recording.is_some() || self.hand_editing() || self.input.take.is_some() {
            self.error("Finish the take or edit before reviewing a plug-in");
            return;
        }
        if self.track().is_none() {
            self.error("Select a track before adding a plug-in");
            return;
        }
        if self.ui.modal.is_some() {
            self.dismiss();
        }
        self.selection.panel = Panel::Sound;
        self.ui.sound_page = SoundPage::Plugins;
        self.plugins.browser = true;
        self.plugins.forget = None;
        self.plugins.review = None;
        self.shelf_job(move || Ok(Done::Candidate(Candidate::inspect(&path)?)));
    }

    fn rack_edit(&mut self, label: &str, apply: impl FnOnce(&mut Vec<Plugin>)) {
        let Some(track) = self.track() else { return };
        let mut plugins = track.plugins.clone();
        apply(&mut plugins);
        self.edit(
            label,
            vec![Edit::PluginRack {
                track: track.id,
                plugins,
            }],
        );
    }

    fn choose_plugin(&mut self, device: &Approved) {
        let mut chosen = 0;
        self.rack_edit("Insert plug-in", |rack| {
            if device.descriptor.kind == PluginKind::Instrument {
                rack.retain(|p| p.kind == PluginKind::Effect);
                rack.insert(0, device.slot());
            } else {
                chosen = rack.len();
                rack.push(device.slot());
            }
        });
        self.select_slot(chosen);
    }

    fn select_slot(&mut self, index: usize) {
        self.plugins.slot = index;
        self.plugins.page = 0;
        self.plugins.browser = false;
        self.plugins.review = None;
        self.plugins.forget = None;
        self.plugins.files = None;
    }
}

fn color(slot: &Plugin) -> Color {
    if slot.bypass {
        dim()
    } else if slot.kind == PluginKind::Instrument {
        accent()
    } else {
        mint()
    }
}

fn toggle(s: &mut Studio, i: usize) {
    s.rack_edit("Bypass plug-in", |slots| {
        if let Some(slot) = slots.get_mut(i) {
            slot.bypass = !slot.bypass;
        }
    });
}

fn rail(track: &Track, selected: Option<usize>, w: f32, h: f32) -> El {
    let mut list = col()
        .key(format!("plug-rack-{}", track.id))
        .gap(4.)
        .size(w, h - 75.)
        .scroll(ScrollSpec::default());
    for (i, slot) in track.plugins.iter().enumerate() {
        let c = color(slot);
        let active = selected == Some(i);
        let kind = if slot.kind == PluginKind::Instrument {
            "INST"
        } else {
            "FX"
        };
        let text = if slot.bypass { "OFF" } else { kind };
        let item = row()
            .key(format!("plug-item-{i}-{}", slot.id))
            .size(w - 5., 39.)
            .center_y()
            .radius(6.)
            .fill(if active { c.alpha(0.12) } else { base() })
            .child(
                action(format!("plug-power-{i}"), "Enable or bypass", 27., 32.)
                    .child(
                        panel(10., 10., if slot.bypass { clear() } else { c })
                            .radius(6.)
                            .border(1.5, c),
                    )
                    .on_press(move |s: &mut Studio| toggle(s, i)),
            )
            .child(
                action(format!("plug-select-{i}"), &slot.name, w - 34., 38.)
                    .child(
                        col()
                            .w(w - 41.)
                            .gap(1.)
                            .child(txt(text, 9., 720., c))
                            .child(
                                txt(
                                    &slot.name,
                                    12.,
                                    600.,
                                    if slot.bypass { dim() } else { main() },
                                )
                                .max_w(w - 42.),
                            ),
                    )
                    .on_press(move |s: &mut Studio| s.select_slot(i)),
            );
        list = list.child(item);
    }
    if track.plugins.is_empty() {
        list = list.child(txt("No devices yet", 12., 500., dim()).mt(6.));
    }
    let mut rail = col()
        .size(w, h)
        .gap(5.)
        .child(
            titled(
                "plug-add",
                "Add plug-in",
                &PLUS,
                w,
                if selected.is_none() { mint() } else { main() },
                |s| {
                    s.plugins.browser = true;
                    s.plugins.files = None;
                    s.plugins.review = None;
                    s.plugins.forget = None;
                },
            )
            .fill(raised()),
        )
        .child(list);
    if track.plugins.iter().any(|d| !d.bypass) {
        rail = rail.child(
            titled(
                "plug-print",
                "Print audio",
                &EXPORT,
                w,
                mint(),
                Studio::open_print,
            )
            .fill(mint().alpha(0.09))
            .help("Render to an editable audio track and mute this source · one undo"),
        );
    }
    rail
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let Some(t) = s.track() else { return el() };
    if !s.confirming_plugin()
        && s.plugins.pending.is_none()
        && s.project().tracks.iter().any(|source| {
            source.routing.output == Some(t.id)
                || source.routing.sends.iter().any(|send| send.target == t.id)
        })
    {
        return col()
            .size(w, h)
            .gap(8.)
            .center()
            .child(txt("This channel receives other tracks", 15., 650., main()))
            .child(
                label(
                    "Use a plug-in on a source track or the built-in effects here.",
                    12.,
                    sub(),
                )
                .max_w(w - 20.)
                .wrap(),
            )
            .child(
                row()
                    .gap(8.)
                    .child(titled(
                        "plug-effects",
                        "Track effects",
                        &TUNE,
                        136.,
                        mint(),
                        |s| {
                            s.show_effects(s.selection.track);
                        },
                    ))
                    .child(titled(
                        "plug-routes",
                        "Routing",
                        &MIX,
                        110.,
                        sub(),
                        Studio::open_routing,
                    )),
            );
    }
    let height = h.max(178.);
    let rail_w = (w * 0.22).clamp(142., 258.);
    let right = w - rail_w - 23.;
    let index = s.plugins.slot.min(t.plugins.len().saturating_sub(1));
    let browse = t.plugins.is_empty() || s.plugins.browser || s.plugins.pending.is_some();
    let body = if browse {
        browser::view(s, right, height)
    } else {
        parameters::view(s, t, index, right, height)
    };
    col()
        .size(w, h)
        .key("plug-body")
        .scroll(ScrollSpec::default())
        .child(
            row()
                .size(w, height)
                .gap(11.)
                .child(rail(t, (!browse).then_some(index), rail_w, height))
                .child(panel(1., height, line()))
                .child(body),
        )
}
