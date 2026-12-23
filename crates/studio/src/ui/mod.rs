mod arrange;
pub(crate) mod audio;
mod automation;
mod beats;
mod chords;
pub(crate) mod controls;
mod dialogs;
mod dock;
mod effects;
mod form;
mod history;
mod icons;
mod launcher;
mod layout;
mod live;
mod mixer;
mod music_grid;
mod navigation;
mod phrases;
mod piano;
pub(crate) mod plugins;
mod shell;
mod shortcuts;
mod sound;
mod style;

use crate::studio::{Selection, Studio};
use cadence_core::*;
use rune::{App, AppSpec, CloseResponse, Cx, El, Key, KeyEvent, Tx, Waker};
pub(crate) use shortcuts::Copied;
use std::{cell::Cell, collections::HashMap};
pub(crate) use style::voice_name;
use style::*;

const TYPING_KEYS: &str = "awsedftgyhujkolp;";

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum PlayingKey {
    Physical(rune::PhysicalKeyCode),
    Letter(char),
}

impl PlayingKey {
    fn from_event(tx: &Tx, key: &Key) -> Option<Self> {
        if let Some(code) = tx.physical_key() {
            return Some(Self::Physical(code));
        }
        let ch = match key {
            Key::Text(t) if t.len() == 1 => t.chars().next()?,
            Key::Command(c) => *c,
            _ => return None,
        };
        Some(Self::Letter(ch.to_ascii_lowercase()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modal {
    Find,
    Songbook,
    Save,
    Export,
    Agent,
    Help,
    Presets,
    AddTrack,
    Track,
    Print,
    Routing,
    Clip,
    Phrases,
    Ideas,
    Extensions,
    Chords,
    Form,
    Melody,
    Stretch,
    Snap,
    Roll,
    SavePatch,
    Unsaved,
    Replace,
    Import,
    SongSettings,
    Conductor,
    Input,
    AudioSetup,
    Midi,
    Capture,
    Takes,
    Pick(sound::Pick),
}

pub struct Ui {
    pub launch: launcher::View,
    pub live: live::Readouts,
    pub modal: Option<Modal>,
    pub dialog: dialogs::State,
    pub dropped_name: Option<String>,
    pub value_tip: Option<String>,
    pub focus_tip: Option<String>,
    pub split: f32,
    pub note_start: f64,
    pub note_beats: f64,
    roll: piano::Settings,
    pub beat_editor: beats::Editor,
    pub chords: chords::State,
    pub form: form::State,
    pub drum_steps: bool,
    pub wake: Option<Waker>,
    pub start: f64,
    pub beats: f64,
    pub grid: f64,
    pub record_snap: bool,
    pub octave: i8,
    pub param: Param,
    pub auto_drag: Option<automation::Gesture>,
    curves: automation::Settings,
    pub history_pick: Option<u64>,
    pub sound_page: SoundPage,
    pub fx_master: bool,
    pub fx_index: usize,
    pub meter_active: bool,
    keys: HashMap<PlayingKey, u8>,
    pub center_pitch: i32,
    pub track_offset: Cell<usize>,
    pub arrange_drag: Option<phrases::Gesture>,
    phrases: phrases::State,
    pub overview_drag: Option<arrange::Overview>,
    pub follow: bool,
    navigation: navigation::Navigation,
    pub clip_focus: bool,
    pub audio_focus: bool,
    pub piano_drag: Option<piano::Gesture>,
    pub marquee: Option<[f32; 4]>,
}

impl Ui {
    pub(crate) fn editing_dialog(&self) -> bool {
        matches!(
            self.modal,
            Some(
                Modal::Find
                    | Modal::Track
                    | Modal::Print
                    | Modal::Midi
                    | Modal::Roll
                    | Modal::Routing
                    | Modal::AudioSetup
                    | Modal::Clip
                    | Modal::Phrases
                    | Modal::Stretch
                    | Modal::SongSettings
                    | Modal::Conductor
                    | Modal::Takes
                    | Modal::Pick(_)
                    | Modal::Presets
                    | Modal::AddTrack
                    | Modal::Ideas
                    | Modal::Extensions
                    | Modal::Import
                    | Modal::SavePatch
                    | Modal::Save
                    | Modal::Export
                    | Modal::Replace
                    | Modal::Unsaved
            )
        )
    }

    pub fn new(p: &Project) -> Self {
        let mut ui = Self {
            launch: Default::default(),
            live: Default::default(),
            modal: None,
            dialog: Default::default(),
            dropped_name: None,
            value_tip: None,
            focus_tip: None,
            split: 0.57,
            note_start: 0.,
            note_beats: 16.,
            roll: Default::default(),
            beat_editor: Default::default(),
            chords: Default::default(),
            form: Default::default(),
            drum_steps: true,
            wake: None,
            start: 0.,
            beats: p.length.min(if p.note_count() == 0 && p.media.is_empty() {
                16.
            } else {
                64.
            }),
            grid: 0.25,
            record_snap: true,
            octave: 4,
            param: Param::Gain,
            auto_drag: None,
            curves: Default::default(),
            history_pick: None,
            sound_page: SoundPage::Voice,
            fx_master: false,
            fx_index: 0,
            meter_active: false,
            keys: HashMap::new(),
            center_pitch: 64,
            track_offset: Cell::new(0),
            arrange_drag: None,
            phrases: Default::default(),
            overview_drag: None,
            follow: true,
            navigation: Default::default(),
            clip_focus: false,
            audio_focus: false,
            piano_drag: None,
            marquee: None,
        };
        ui.focus_clip(p, &Selection::first(p));
        ui
    }

    pub fn focus_clip(&mut self, p: &Project, s: &Selection) {
        self.audio_focus = false;
        if let Some(i) = p.tracks.iter().position(|t| Some(t.id) == s.track) {
            let visible = self.live.layout.get().visible.max(1);
            if i < self.track_offset.get() {
                self.track_offset.set(i);
            } else if i >= self.track_offset.get() + visible {
                self.track_offset.set(i + 1 - visible);
            }
        }
        if let Some((t, c)) = s.clip.and_then(|id| p.clip(id)) {
            self.roll.reset();
            self.note_start = 0.;
            self.note_beats = c.length.min(16.);
            let mut pitches: Vec<_> = c.notes.iter().map(|n| i32::from(n.pitch)).collect();
            pitches.sort_unstable();
            self.center_pitch = if let (Some(low), Some(high)) = (pitches.first(), pitches.last()) {
                (low + high) / 2
            } else {
                64
            };
            self.octave = if t.patch.instrument == Instrument::Kit {
                2
            } else {
                (self.center_pitch / 12 - 1).clamp(-1, 8) as i8
            };
            if c.start + c.length <= self.start || c.start >= self.start + self.beats {
                self.start = p.measure(c.start).start;
            }
        }
        self.normalize(p, s);
    }

    pub fn normalize(&mut self, p: &Project, s: &Selection) {
        if let Some((_, c)) = s.clip.and_then(|id| p.clip(id)) {
            self.note_beats = self.note_beats.clamp(MIN_BEAT, c.length);
            self.note_start = self.note_start.clamp(0., c.length - self.note_beats);
        }
        self.beats = self.beats.clamp(0.25, p.length);
        self.start = self.start.clamp(0., (p.length - self.beats).max(0.));
        self.track_offset.set(
            self.track_offset
                .get()
                .min(p.tracks.len().saturating_sub(1)),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundPage {
    Voice,
    Motion,
    Effects,
    Plugins,
}

pub fn run(args: &[String]) {
    if let Err(error) = rune::set_app_icon(include_bytes!("../../assets/cadence.png").as_slice()) {
        eprintln!("Cadence icon: {error}");
    }
    let silent = args.iter().any(|s| s == "--silent");
    let blank = args.iter().any(|s| s == "--blank");
    let fixture = args
        .windows(2)
        .find(|parts| parts[0] == "--input-fixture")
        .map(|p| p[1].clone());
    let spec = AppSpec {
        min_size: Some((540., 420.)),
        scenes: &[
            ("grid", |s: &mut Studio| s.selection.panel = Panel::Grid),
            ("sound", |s: &mut Studio| s.selection.panel = Panel::Sound),
            ("modulate", |s: &mut Studio| {
                s.selection.panel = Panel::Sound;
                s.ui.sound_page = SoundPage::Motion;
            }),
            ("effects", |s: &mut Studio| {
                s.show_effects(s.selection.track)
            }),
            ("devices", |s: &mut Studio| {
                s.show_effects(s.selection.track);
                s.open(Modal::Pick(sound::Pick::Insert));
            }),
            ("mix", |s: &mut Studio| s.selection.panel = Panel::Mix),
            ("steps", |s: &mut Studio| {
                let clip = s
                    .project()
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .find(|c| c.name.eq_ignore_ascii_case("Two step"))
                    .map(|c| c.id);
                let _ = s.select(None, clip, None, Some(Panel::Notes));
                s.ui.drum_steps = true;
            }),
            ("automation", |s: &mut Studio| {
                s.selection.panel = Panel::Automation;
                if let Some(curve) = s.track().and_then(|t| t.automation.first()) {
                    s.ui.param = curve.param;
                }
            }),
            ("blank", |s: &mut Studio| {
                s.act(Command::New { name: None });
                s.notice = None;
            }),
            ("agent", |s: &mut Studio| s.open(Modal::Agent)),
            ("find", |s: &mut Studio| s.open(Modal::Find)),
            ("songbook", |s: &mut Studio| s.open(Modal::Songbook)),
            ("patches", |s: &mut Studio| s.open(Modal::Presets)),
            ("add", |s: &mut Studio| s.open(Modal::AddTrack)),
            ("ideas", |s: &mut Studio| s.open(Modal::Ideas)),
            ("chords", |s: &mut Studio| s.open(Modal::Chords)),
            ("form", |s: &mut Studio| s.open(Modal::Form)),
            ("track", |s: &mut Studio| s.open(Modal::Track)),
            ("clip", |s: &mut Studio| s.open(Modal::Clip)),
            ("save", |s: &mut Studio| s.open(Modal::Save)),
            ("export", |s: &mut Studio| s.open(Modal::Export)),
            ("help", |s: &mut Studio| s.open(Modal::Help)),
            ("settings", |s: &mut Studio| s.open(Modal::SongSettings)),
            ("conductor", Studio::open_conductor),
            ("inputs", |s: &mut Studio| s.open(Modal::Input)),
            ("audio-setup", |s: &mut Studio| s.open(Modal::AudioSetup)),
            ("midi", |s: &mut Studio| s.open(Modal::Midi)),
            ("capture", |s: &mut Studio| s.open(Modal::Capture)),
            ("history", |s: &mut Studio| {
                s.act(Command::Idea {
                    kind: ideas::IdeaKind::Answer,
                    style: ideas::IdeaStyle::Pocket,
                    seed: 0,
                    clip: s.selection.clip,
                });
                s.selection.panel = Panel::History
            }),
        ],
        setup: Some(|s: &mut Studio, w| s.ui.wake = Some(w)),
        poll: Some(poll),
        ..AppSpec::new("Cadence", (1280., 800.), Studio::new, view)
    };
    let app = App::new(spec)
        .app_id("dev.cadence.Studio")
        .keyboard_dispatch(rune::KeyboardDispatch::Immediate)
        .pointer_dispatch(rune::PointerDispatch::Immediate)
        .init(move || {
            let mut s = Studio::startup(blank);
            s.input.fixture = fixture.clone();
            s
        });
    let handle = app.handle();
    app.on_ready(move |_| {
        handle.update(move |s, tx| {
            tx.instant();
            if let Some(wake) = s.ui.wake.take()
                && let Err(e) = s.start(silent, wake)
            {
                s.error(format!("Couldn't start: {e:#}"));
            }
        });
    })
    .on_focus(|s, focused, _| {
        if !focused {
            s.cancel_pan();
            s.cancel_arrangement();
            s.ui.navigation.hovered = false;
            s.audio.stop_check();
            chords::stop(s);
            form::stop(s);
            s.release_all();
            s.ui.keys.clear();
        }
    })
    .on_close_request(|s, tx| {
        if s.launcher.active() {
            launcher::back(s);
        } else if s.input.editor.is_some() {
            s.cancel_takes();
            return CloseResponse::Defer;
        }
        if s.input.take.is_some() {
            s.stop_capture();
            return CloseResponse::Defer;
        }
        if !s.session.dirty()
            && s.session.variation().is_none()
            && s.recording.is_none()
            && s.busy == 0
        {
            CloseResponse::Close
        } else {
            s.request_close(tx);
            CloseResponse::Defer
        }
    })
    .on_key_capture(key_down)
    .on_key_up_capture(key_up)
    .run();
}

fn poll(s: &mut Studio, _: f64, tx: &mut Tx) -> bool {
    let mut changed = s.pump();
    if s.launcher.active() {
        return launcher::poll(s, tx) || changed;
    }
    changed |= phrases::poll(s, tx);
    changed |= chords::poll(s);
    changed |= form::poll(s);
    changed |= piano::poll(s, tx);
    if s.ui.follow
        && s.status.playing
        && !s.input.take.as_ref().is_some_and(|t| t.audition)
        && !s.hand_editing()
    {
        changed |= s.follow_playhead();
    }
    s.continue_after_save(tx);
    live::update(s);
    if s.using_steps() {
        changed |= beats::update(s);
    }
    if let Some(delay) = s.next_poll() {
        tx.wake_after(delay);
    }
    changed
}

fn key_down(s: &mut Studio, k: &KeyEvent, tx: &mut Tx) -> bool {
    if s.launcher.active() {
        return launcher::key(s, k, tx);
    }
    if s.input.editor.is_some() {
        return dialogs::takes::key(s, k, tx);
    }
    if tx.key_repeat()
        && matches!(
            s.ui.modal,
            None | Some(
                Modal::Input | Modal::AudioSetup | Modal::Capture | Modal::Chords | Modal::Form
            )
        )
        && matches!(
            k.key,
            Key::Text(_) | Key::Command(_) | Key::Backspace | Key::Delete | Key::Enter | Key::Home
        )
    {
        tx.live_only();
        return true;
    }
    if s.ui.modal == Some(Modal::Form) {
        return form::key(s, k, true);
    }
    if s.ui.modal == Some(Modal::Routing) && !tx.key_repeat() {
        return mixer::routing::key(s, k);
    }
    if s.ui.modal == Some(Modal::Import) && s.source_key(k, tx) {
        return true;
    }
    if s.ui.modal == Some(Modal::Chords) {
        return chords::key(s, k, true);
    }
    if let Some(take) = &s.input.take
        && matches!(&k.key, Key::Text(t) if t==" ")
    {
        match take.phase {
            crate::capture::Phase::Review => s.audition_capture(),
            crate::capture::Phase::Recording => s.stop_capture(),
            _ => (),
        }
        return true;
    }
    if s.ui.modal.is_some() {
        let keyboard = s.ui.modal == Some(Modal::Input)
            && matches!(&k.key, Key::Text(t) if t.len()==1 && !k.mods.ctrl && !k.mods.cmd && !k.mods.alt && (TYPING_KEYS.contains(&t.to_ascii_lowercase()) || "zxr".contains(&t.to_ascii_lowercase())));
        if !keyboard {
            return false;
        }
    }
    if s.ui.modal.is_none() && s.hand_editing() {
        if k.key == Key::Escape || (k.key == Key::Command('z') && !k.mods.shift) {
            tx.cancel_pointer();
            return true;
        }
        let play = matches!(&k.key, Key::Text(t) if t == " " || (t.len() == 1 && !k.mods.shift && TYPING_KEYS.contains(&t.to_ascii_lowercase())));
        if !play {
            return true;
        }
    }
    if navigation::key(s, k) || phrases::key(s, k) || shortcuts::key(s, k) {
        return true;
    }
    match &k.key {
        Key::Text(t) if t == " " => s.toggle_play(),
        Key::Command('z') if k.mods.shift => s.act(Command::Redo),
        Key::Command('z') => s.act(Command::Undo),
        Key::Command('y') => s.act(Command::Redo),
        Key::Command('n') => s.new_blank(),
        Key::Command('s') if k.mods.shift => s.open(Modal::Save),
        Key::Command('s') => s.save(),
        Key::Command('o') => s.open(Modal::Songbook),
        Key::Command('p') => s.open(Modal::Find),
        Key::Command('e') => s.open(Modal::Export),
        Key::Command('g') => s.enter_grid(k.mods.shift),
        Key::Command('i') => s.open(Modal::Input),
        Key::Command('k') => s.open(Modal::Chords),
        Key::Command('f') => s.open(Modal::Form),
        Key::Command('m') if s.audio_clip() => s.open(Modal::Melody),
        Key::Command('a') if k.mods.shift => s.open(Modal::Agent),
        Key::Text(t) if t.eq_ignore_ascii_case("z") && !k.mods.ctrl && !k.mods.cmd => {
            s.set_octave(s.ui.octave - 1)
        }
        Key::Text(t) if t.eq_ignore_ascii_case("x") && !k.mods.ctrl && !k.mods.cmd => {
            s.set_octave(s.ui.octave + 1)
        }
        Key::Command('d') => s.duplicate(),
        Key::Text(t) if t.eq_ignore_ascii_case("q") => s.quantize(),
        Key::Text(t) if t == "?" => s.open(Modal::Help),
        Key::Text(t) if t.eq_ignore_ascii_case("r") => s.act(Command::Record {
            enabled: s.recording.is_none(),
        }),
        Key::Text(t) if t.eq_ignore_ascii_case("l") && k.mods.shift => s.edit(
            "Toggle loop",
            vec![Edit::Loop {
                start: None,
                end: None,
                enabled: Some(!s.project().looping),
            }],
        ),
        Key::Home => s.go_home(),
        Key::Text(t) if !k.mods.cmd && !k.mods.ctrl && !k.mods.alt && t.len() == 1 => {
            let ch = t.to_ascii_lowercase().chars().next().unwrap();
            if let Some(i) = TYPING_KEYS.find(ch) {
                let key = PlayingKey::from_event(tx, &k.key).unwrap();
                if !s.ui.keys.contains_key(&key) {
                    let pitch = (((s.ui.octave as i16 + 1) * 12) as usize + i).min(127) as u8;
                    s.ui.keys.insert(key, pitch);
                    s.key_down(pitch, 0.84);
                } else {
                    tx.live_only();
                }
            } else {
                return false;
            }
        }
        _ => return false,
    }
    true
}

fn key_up(s: &mut Studio, k: &KeyEvent, tx: &mut Tx) -> bool {
    if s.ui.modal == Some(Modal::Form) {
        return form::key(s, k, false);
    }
    if s.ui.modal == Some(Modal::Chords) {
        return chords::key(s, k, false);
    }
    if let Some(key) = PlayingKey::from_event(tx, &k.key)
        && let Some(pitch) = s.ui.keys.remove(&key)
    {
        s.key_up(pitch);
        return true;
    }
    false
}

impl Studio {
    pub fn using_steps(&self) -> bool {
        self.selection.panel == Panel::Notes
            && self.ui.drum_steps
            && self.clip().is_some_and(|c| c.audio.is_none())
            && self
                .track()
                .is_some_and(|t| t.patch.instrument == Instrument::Kit && t.patch.graph.is_none())
    }

    pub fn audio_clip(&self) -> bool {
        self.clip().is_some_and(|c| c.audio.is_some())
    }

    pub fn set_octave(&mut self, octave: i8) {
        self.ui.octave = octave.clamp(-1, 8);
        self.message(format!("Keyboard starts at C{}", self.ui.octave));
    }

    pub fn close_grid(&mut self) {
        self.selection.panel = Panel::Sound;
    }

    pub fn preview_graph(&mut self, graph: Option<cadence_grid::Graph>) {
        if let Some(track) = self.selection.track {
            self.trial(&[Edit::Patch {
                track,
                patch: PatchUpdate {
                    clear_graph: Some(graph.is_none()),
                    graph,
                    ..Default::default()
                },
            }]);
        }
    }

    pub fn set_graph(&mut self, graph: Option<cadence_grid::Graph>, label: &str) {
        self.cancel_preview();
        if let Some(track) = self.selection.track {
            self.edit(
                label,
                vec![Edit::Patch {
                    track,
                    patch: PatchUpdate {
                        clear_graph: Some(graph.is_none()),
                        graph,
                        ..Default::default()
                    },
                }],
            );
        }
    }
}

fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let l = layout::Layout::new(s, cx.window_size());
    if let Some(jam) = &s.launcher.jam {
        return launcher::view(s, jam, l.w, l.h);
    }
    l.reframe_tracks(s);
    s.ui.live.layout.set(l);
    let mut body = panel(l.w, l.h, base())
        .key("studio")
        .clip_rounded(0.)
        .instant_changes()
        .on_drop_files(|s: &mut Studio, paths, _| s.drop_paths(paths))
        .child(shell::header(s, l).absolute(0., 0.));
    if l.take > 0. {
        body = body.child(shell::take(s, l).absolute(0., l.header));
    }
    if s.selection.panel == Panel::Grid {
        body = body.child(
            crate::grid_editor::view(s, [l.w, l.h - l.top() - l.footer]).absolute(0., l.top()),
        );
    } else {
        body = body.child(arrange::view(s, l).absolute(0., l.top()));
        body = body.child(dock::view(s, l).absolute(0., l.dock_y));
    }
    if l.footer > 0. {
        body = body.child(shell::footer(s, l).absolute(0., l.h - l.footer));
    } else if s.ui.modal.is_none()
        && let Some((error, _, true)) = &s.notice
    {
        body = body.child(shell::compact_error(error, l));
    }
    if let Some(modal) = s.ui.modal {
        body = body.child(dialogs::view(s, l, modal).absolute(0., 0.));
    }
    live::cursors(s);
    body
}

#[test]
fn compact_windows_surface_errors_and_keep_output_recovery_available() {
    let mut s = Studio::startup(true);
    assert!(s.silent);
    s.start_engine();
    let mut rt = rune::Runtime::new(s, view, (540., 420.), rune::Env::new(true, 1.));
    rt.frame(0.);
    assert!(rt.find("status-message").is_none());
    rt.update(|s, _| s.error("Copy notes or a clip in Cadence first"));
    rt.frame(0.02);
    assert!(rt.find("compact-error").is_some());
    rt.update(|s, _| {
        s.notice = None;
        s.silent = false;
    });
    rt.frame(0.02);
    assert!(rt.state.missing_output());
    assert!(rt.find("compact-error").is_none());
    let (_, y) = rt.find("status-message").unwrap();
    assert!((396. ..420.).contains(&y));
}
