mod agent;
mod audio_setup;
mod conductor;
mod export;
mod extensions;
mod find;
mod guide;
mod input;
mod midi;
mod print;
mod song;
mod sound;
mod sources;
mod stretch;
pub(super) mod takes;
mod tools;
pub(super) use input::keybed;

use super::{Modal, controls::Channel, icons::*, layout::Layout, style::*};
use crate::{
    storage::{self, Job},
    studio::{Studio, presets, songs},
};
use cadence_core::{
    ideas::{IdeaKind, IdeaStyle},
    *,
};
use rune::{Color, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text_input};
use std::path::PathBuf;

#[derive(Clone)]
enum Destination {
    New,
    Song(String),
    File(String),
    Recover(u8),
    Drop(PathBuf),
    Close,
}

pub struct State {
    conductor: conductor::Editor,
    export: export::Editor,
    pub(super) routing: super::mixer::routing::State,
    input: TextEdit,
    search: find::Selection,
    position_only: bool,
    next: Option<Destination>,
    waiting: Option<u64>,
    replace: Option<(Modal, String)>,
    format: Format,
    rate: u32,
    family: sound::Family,
    personal: bool,
    style: IdeaStyle,
    kind: IdeaKind,
    seed: u64,
    snap_melody: bool,
    stretch: stretch::Editor,
    task: agent::Task,
    copied: Option<&'static str>,
    midi: midi::State,
    sources: sources::Browser,
}

impl Default for State {
    fn default() -> Self {
        Self {
            conductor: conductor::Editor::default(),
            export: export::Editor::default(),
            routing: Default::default(),
            input: TextEdit::new(""),
            search: Default::default(),
            position_only: false,
            next: None,
            waiting: None,
            replace: None,
            format: Format::Wav,
            rate: 48000,
            family: sound::Family::All,
            personal: false,
            style: IdeaStyle::Pocket,
            kind: IdeaKind::Start,
            seed: 0,
            snap_melody: false,
            stretch: Default::default(),
            task: agent::Task::Answer,
            copied: None,
            midi: Default::default(),
            sources: sources::Browser::default(),
        }
    }
}

impl Studio {
    pub(crate) fn open(&mut self, m: Modal) {
        if self.ui.dialog.waiting.is_some()
            || self.input.take.is_some()
            || self.input.editor.is_some()
        {
            return;
        }
        if m == Modal::AudioSetup && self.recording.is_some() {
            self.error("Finish recording before changing audio setup");
            return;
        }
        if self.ui.modal == Some(Modal::AudioSetup) {
            self.audio.stop_check();
        }
        if m == Modal::AudioSetup {
            self.init_audio_panel();
            self.audio.input_tab = self.ui.modal == Some(Modal::Capture);
        }
        if self.ui.modal == Some(Modal::Import) {
            self.close_sources();
        }
        if m == Modal::Import {
            self.begin_sources();
        }
        self.ui.focus_tip = None;
        self.ui.dialog.copied = None;
        self.release_all();
        self.ui.keys.clear();
        self.notice = None;
        let text = match m {
            Modal::Track => self.track().map(|t| t.name.clone()),
            Modal::Clip => self.clip().map(|t| t.name.clone()),
            Modal::SavePatch => self.track().map(|t| voice_name(t).to_owned()),
            Modal::Save => Some(self.suggested_name().to_owned()),
            Modal::Export => {
                self.ui.dialog.export = export::Editor::default();
                Some(self.suggested_name().to_owned())
            }
            Modal::SongSettings => Some(self.project().name.clone()),
            _ => None,
        }
        .unwrap_or_default();
        let len = text.len();
        self.ui.dialog.input = TextEdit::new(text);
        self.ui.dialog.search = Default::default();
        self.ui.dialog.position_only = false;
        self.ui.dialog.input.set_selection(0, len);
        self.ui.dialog.replace = None;
        self.ui.dialog.family = sound::Family::All;
        self.ui.dialog.personal = false;
        self.ui.dialog.snap_melody = false;
        if m == Modal::Ideas {
            self.ui.dialog.kind = if self.project().tracks.iter().all(|t| {
                t.clips
                    .iter()
                    .all(|c| c.audio.is_none() && c.notes.is_empty())
            }) {
                IdeaKind::Start
            } else if self.clip().is_some_and(|c| !c.notes.is_empty()) {
                IdeaKind::Answer
            } else {
                IdeaKind::Next
            };
        }
        self.ui.modal = Some(m);
        if m == Modal::Stretch {
            stretch::open(self);
        }
        if m == Modal::Chords {
            super::chords::init(self);
        }
        if m == Modal::Form {
            super::form::init(self);
        }
        if matches!(
            m,
            Modal::Songbook
                | Modal::Save
                | Modal::Export
                | Modal::Import
                | Modal::Presets
                | Modal::SavePatch
        ) && self.services.is_some()
        {
            self.act(Command::Files);
        }
    }

    pub(crate) fn dismiss(&mut self) {
        if self.input.editor.is_some() {
            self.cancel_takes();
            return;
        }
        if self.input.take.is_some() {
            self.stop_capture();
            return;
        }
        if self.ui.dialog.waiting.is_some() {
            return;
        }
        if self.ui.modal == Some(Modal::Chords) {
            super::chords::stop(self);
        }
        if self.ui.modal == Some(Modal::Midi) {
            self.midi_input.learn = None;
        }
        if self.ui.modal == Some(Modal::Form) {
            super::form::stop(self);
        }
        if self.ui.modal == Some(Modal::AudioSetup) {
            self.audio.stop_check();
            if self.audio.picker.take().is_some() {
                return;
            }
        }
        if self.ui.modal == Some(Modal::Stretch)
            && let Some((job, _, Author::You)) = self.stretch.progress()
        {
            let _ = self.cancel_stretch(job, Author::You);
        }
        if self.ui.modal == Some(Modal::Print)
            && let Some((job, _, Author::You)) = self.printing.progress()
        {
            let _ = self.cancel_print(job, Author::You);
        }
        if self.ui.modal == Some(Modal::Import) {
            self.close_sources();
        }
        self.ui.focus_tip = None;
        self.ui.modal = None;
        self.ui.dialog.next = None;
        self.ui.dialog.replace = None;
    }

    fn submit_dialog(&mut self) {
        let Some(m) = self.ui.modal else { return };
        let text = self.ui.dialog.input.text.trim().to_string();
        if let Err(e) = check_name(&text) {
            self.error(e.to_string());
            return;
        }
        match m {
            Modal::Save | Modal::Export | Modal::SavePatch => self.write_named(m, &text, false),
            Modal::Track => {
                if let Some(track) = self.selection.track {
                    self.dismiss();
                    self.edit(
                        "Rename track",
                        vec![
                            Channel {
                                name: Some(text),
                                ..Default::default()
                            }
                            .edit(track),
                        ],
                    );
                }
            }
            Modal::Clip => {
                if let Some(clip) = self.selection.clip {
                    self.dismiss();
                    self.edit(
                        "Rename clip",
                        vec![Edit::Clip {
                            clip,
                            name: Some(text),
                            track: None,
                            start: None,
                            length: None,
                            muted: None,
                            audio: None,
                        }],
                    );
                }
            }
            Modal::SongSettings => {
                self.dismiss();
                self.edit("Rename song", vec![Edit::Rename { name: text }]);
            }
            _ => (),
        }
    }
}

pub fn view(s: &Studio, l: Layout, m: Modal) -> El {
    let (title, icon, ideal_w) = match m {
        Modal::Find if s.ui.dialog.position_only => ("Go to position", &HEAD, 468.),
        Modal::Find => ("Find in Cadence", &SEARCH, 576.),
        Modal::Songbook => ("Songbook", &BRAND, 610.),
        Modal::Save => ("Save song", &SAVE, 458.),
        Modal::Export => ("Export", &EXPORT, 568.),
        Modal::Agent => ("Agent", &AGENT, 586.),
        Modal::Help => ("Playing Cadence", &HELP, 548.),
        Modal::Presets => ("Choose a sound", &SOUND, 632.),
        Modal::AddTrack => ("Add a track", &PLUS, 632.),
        Modal::Track => ("Track", &MIX, 468.),
        Modal::Print => (print::title(s), &SOUND, 492.),
        Modal::Routing => ("Mixer routing", &MOTION, 658.),
        Modal::Clip if s.audio_clip() => ("Audio clip", &MIC, 502.),
        Modal::Clip => ("Clip & notes", &NOTES, 502.),
        Modal::Phrases => ("Arrange clips", &FORM, 508.),
        Modal::Ideas => ("Ideas", &MAGIC, 524.),
        Modal::Extensions if s.extensions.draft.is_some() => ("Tool workshop", &EXTENSIONS, 816.),
        Modal::Extensions => ("Extensions", &EXTENSIONS, 752.),
        Modal::Chords => ("Chords", &KEYS, 710.),
        Modal::Form => ("Form", &FORM, 822.),
        Modal::Melody => ("Melody", &NOTES, 504.),
        Modal::Roll => ("Piano roll", &NOTES, 532.),
        Modal::Stretch => ("Stretch & pitch", &FIT, 618.),
        Modal::Snap => ("Snap to grid", &ROLL, 460.),
        Modal::SavePatch => ("Save sound", &SAVE, 458.),
        Modal::Unsaved => ("Before you go", &SAVE, 468.),
        Modal::Replace => ("Replace this file?", &SAVE, 468.),
        Modal::Import if s.project().sources().any(|s| s.missing()) => {
            ("Relink audio", &OPEN, 556.)
        }
        Modal::Import => ("Import", &OPEN, 690.),
        Modal::SongSettings => ("Song settings", &TUNE, 470.),
        Modal::Conductor => ("Tempo & meter", &CLOCK, 680.),
        Modal::Input => ("Play & record", &KEYS, 510.),
        Modal::AudioSetup => ("Audio setup", &SOUND, 552.),
        Modal::Midi => ("MIDI performance", &KEYS, 560.),
        Modal::Capture => ("Record audio", &MIC, 516.),
        Modal::Takes => ("Punch & comp takes", &MIC, 936.),
        Modal::Pick(p) => (p.title(), &TUNE, p.width()),
    };
    let width = (l.w - 28.).min(ideal_w);
    let w = width - 40.;
    let content = match m {
        Modal::Find => find::view(s, w, l.h),
        Modal::Songbook => song::songbook(s, w),
        Modal::Import if s.project().sources().any(|s| s.missing()) => song::imports(s, w),
        Modal::Import => sources::view(s, w, l.h),
        Modal::Export => export::view(s, w, l.h),
        Modal::Save | Modal::SavePatch => song::save_form(s, m, w),
        Modal::Replace => song::replace(s, w),
        Modal::Unsaved => song::unsaved(s, w),
        Modal::Agent => agent::view(s, w),
        Modal::Help => guide::help(s, w),
        Modal::Presets | Modal::AddTrack => sound::browser(s, m, w),
        Modal::Track => tools::track(s, w),
        Modal::Print => print::view(s, w),
        Modal::Routing => super::mixer::routing::view(s, w, l.h - 108.),
        Modal::Clip => tools::clip(s, w),
        Modal::Phrases => super::phrases::menu(s, w),
        Modal::Snap => tools::snap(s, w),
        Modal::Ideas => guide::ideas(s, w),
        Modal::Extensions => extensions::view(s, w, l.h),
        Modal::Chords => super::chords::view(s, w),
        Modal::Form => super::form::view(s, w),
        Modal::Melody => guide::melody(s, w),
        Modal::Roll => super::piano::guides(s, w),
        Modal::Stretch => stretch::view(s, w, l.h < 506.),
        Modal::SongSettings => tools::settings(s, w),
        Modal::Conductor => conductor::view(s, w),
        Modal::Input => input::options(s, w),
        Modal::AudioSetup => audio_setup::view(s, w, l.h),
        Modal::Midi => midi::view(s, w),
        Modal::Capture => input::capture(s, w),
        Modal::Takes => takes::view(s, w, l.h),
        Modal::Pick(p) => super::sound::picker(s, p, w),
    };
    let color = if matches!(
        m,
        Modal::Agent
            | Modal::Ideas
            | Modal::Chords
            | Modal::Melody
            | Modal::Form
            | Modal::Extensions
    ) {
        lilac()
    } else {
        accent_for(s)
    };
    let mut head = row()
        .w(w)
        .h(56.)
        .center_y()
        .gap(10.)
        .child(glyph(icon, 21., color))
        .child(txt(title, 18., 680., main()))
        .child(el().grow(1.));
    if m == Modal::Find && !s.ui.dialog.position_only {
        head = head.child(label("Ctrl P", 12., dim()));
    }
    if m == Modal::Songbook {
        head = head.gap(6.);
        for (key, label, tip, target) in [
            (
                "book-audio",
                "Audio",
                "Audio setup · Inputs, outputs & latency",
                Modal::AudioSetup,
            ),
            (
                "book-midi",
                "MIDI",
                "MIDI devices, routing & Learn",
                Modal::Midi,
            ),
            (
                "book-find",
                "Find",
                "Find a command, track or bar · Ctrl P",
                Modal::Find,
            ),
            (
                "book-help",
                "Help",
                "Pan, zoom and keyboard shortcuts",
                Modal::Help,
            ),
        ] {
            head = head.child(
                chip(
                    key,
                    label,
                    if w < 470. { 52. } else { 65. },
                    raised(),
                    main(),
                    move |s| s.open(target),
                )
                .help(tip),
            );
        }
    } else if m == Modal::Export {
        head = head.child(export::source(s, w));
    }
    let browser = matches!(m, Modal::Presets | Modal::AddTrack);
    if browser {
        head = head.child(sound::search(s, m, (w - 240.).clamp(144., 218.)));
    }
    if m == Modal::Extensions {
        head = head.child(extensions::header(s, w));
    }
    if m == Modal::Midi {
        head = head.child(
            chip("midi-panic", "Panic", 78., red().alpha(0.12), red(), |s| {
                s.act(Command::Panic)
            })
            .help("Release keys, stop effects and silence the connected output channel"),
        );
    }
    if m == Modal::Import && !s.project().sources().any(|s| s.missing()) {
        head = head.child(sources::search(s, (w - 194.).min(300.)));
    }
    let head = head.child(tool(
        "dialog-close",
        "Close · Esc",
        &CLOSE,
        sub(),
        Studio::dismiss,
    ));
    let max_h = (l.h - 108.).max(144.);
    let max_h = if browser { max_h.min(802.) } else { max_h };
    let mut scroll = col()
        .key(format!("dialog-scroll-{m:?}"))
        .w(w + 12.)
        .max_h(max_h)
        .scroll(ScrollSpec::default())
        .gap(10.)
        .child(content);
    if let Some((error, _, true)) = &s.notice {
        scroll = scroll.child(txt(error, 12., 580., red()).w(w).wrap_anywhere());
    }
    let card = col()
        .key(format!("dialog-{m:?}"))
        .w(width)
        .px(20.)
        .pb(18.)
        .role("dialog")
        .label(title)
        .radius(15.)
        .fill(c(0x24242a))
        .border(1., main().alpha(0.12))
        .shadow(10., 50., c(0x000000).alpha(0.58))
        .modal(true, Studio::dismiss)
        .child(head)
        .child(scroll);
    let veil = panel(l.w, l.h, c(0x07070b).alpha(0.65)).key("veil");
    if m == Modal::Find {
        veil.child(card.absolute((l.w - width) * 0.5, ((l.h - 307.) * 0.16).clamp(8., 116.)))
    } else if browser {
        veil.child(card.absolute((l.w - width) * 0.5, (l.h - max_h - 74.) * 0.5))
    } else {
        veil.center().child(card)
    }
}

fn body(w: f32) -> El {
    col().w(w).gap(12.)
}
fn line_of(w: f32) -> El {
    row().w(w).center_y().gap(7.)
}
fn heading(name: impl Into<String>) -> El {
    txt(name, 12., 650., sub())
}
fn info(label: impl Into<String>, w: f32) -> El {
    txt(label, 12.5, 490., sub()).w(w).wrap()
}
fn clock(tenths: u64) -> String {
    format!(
        "{:02}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
}
fn divider(w: f32) -> El {
    panel(w, 1., line())
}

fn entry(s: &Studio, w: f32, label: &str) -> El {
    text_input(&s.ui.dialog.input, TextStyle::new(15., 550.))
        .key("dialog-input")
        .label(label)
        .single_line()
        .autofocus()
        .color(main())
        .fill(base())
        .border(1., line())
        .radius(7.)
        .focus_ring(1.5, 0., accent_for(s))
        .padding(11.)
        .size(w, 41.)
        .on_edit(|s: &mut Studio| &mut s.ui.dialog.input)
        .on_submit(|s: &mut Studio, _| s.submit_dialog())
}

fn primary(key: &str, title: &str, w: f32, f: impl Fn(&mut Studio) + 'static) -> El {
    action(key, title, w, 34.)
        .fill(accent())
        .hover_brightness(1.08)
        .child(txt(title, 13., 650., ink()))
        .on_press(f)
}

fn option(
    key: impl Into<String>,
    title: &str,
    width: f32,
    selected: bool,
    color: Color,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    chip(
        key,
        title,
        width,
        if selected {
            color.alpha(0.17)
        } else {
            raised()
        },
        if selected { color } else { main() },
        f,
    )
}

fn copy_path(key: &str, path: PathBuf, w: f32) -> El {
    let name = path.display().to_string();
    action(key, "Copy folder path", w, 34.)
        .fill(base())
        .px(10.)
        .gap(9.)
        .justify_between()
        .child(label(&name, 11.5, sub()).max_w(w - 41.))
        .child(glyph(&DUP, 15., sub()))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.copy(name.clone());
            s.message("Folder path copied");
        })
}

fn root(s: &Studio) -> PathBuf {
    if s.catalog.root.as_os_str().is_empty() {
        storage::home()
    } else {
        s.catalog.root.clone()
    }
}

fn command_row(
    key: impl Into<String>,
    title: &str,
    icon: &'static Icon,
    fg: Color,
    w: f32,
    f: impl Fn(&mut Studio) + 'static,
) -> El {
    action(key, title, w, 34.)
        .gap(9.)
        .px(9.)
        .child(glyph(icon, 16., fg))
        .child(txt(title, 13., 560., fg).max_w(w - 48.))
        .child(el().grow(1.))
        .on_press(f)
}
