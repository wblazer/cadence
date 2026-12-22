mod arrange;
mod controls;
mod dialogs;
mod dock;
mod icons;
mod layout;
mod live;
mod piano;
mod shell;
mod style;

use crate::studio::{Selection, Studio};
use cadence_core::*;
use rune::{App, AppSpec, CloseResponse, Cx, El, Key, KeyEvent, Tx, Waker};
use std::collections::HashMap;
use style::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modal {
    Songbook,
    Save,
    Export,
    Agent,
    Help,
    Presets,
    AddTrack,
    Track,
    Clip,
    Ideas,
    Snap,
    SavePatch,
    Unsaved,
    Replace,
    Import,
    SongSettings,
}

pub struct Ui {
    pub live: live::Readouts,
    pub modal: Option<Modal>,
    pub dialog: dialogs::State,
    pub value_tip: Option<String>,
    pub split: f32,
    pub note_start: f64,
    pub note_beats: f64,
    pub wake: Option<Waker>,
    pub start: f64,
    pub beats: f64,
    pub grid: f64,
    pub octave: i8,
    pub param: Param,
    pub meter_active: bool,
    pub keys: HashMap<char, u8>,
    pub center_pitch: i32,
    pub track_offset: usize,
    pub arrange_drag: Option<arrange::Gesture>,
    pub row_scroll: f32,
    pub clip_focus: bool,
    pub piano_drag: Option<piano::Gesture>,
    pub marquee: Option<[f32; 4]>,
}

impl Ui {
    pub fn new(p: &Project) -> Self {
        let mut ui = Self {
            live: Default::default(),
            modal: None,
            dialog: Default::default(),
            value_tip: None,
            split: 0.57,
            note_start: 0.,
            note_beats: 16.,
            wake: None,
            start: 0.,
            beats: p.length.min(64.),
            grid: 0.25,
            octave: 4,
            param: Param::Gain,
            meter_active: false,
            keys: HashMap::new(),
            center_pitch: 64,
            track_offset: 0,
            arrange_drag: None,
            row_scroll: 0.,
            clip_focus: false,
            piano_drag: None,
            marquee: None,
        };
        ui.focus_clip(p, &Selection::first(p));
        ui
    }

    pub fn focus_clip(&mut self, p: &Project, s: &Selection) {
        if let Some(i) = p.tracks.iter().position(|t| Some(t.id) == s.track) {
            let visible = self.live.layout.get().visible.max(1);
            if i < self.track_offset {
                self.track_offset = i;
            } else if i >= self.track_offset + visible {
                self.track_offset = i + 1 - visible;
            }
        }
        if let Some((t, c)) = s.clip.and_then(|id| p.clip(id)) {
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
                self.start = (c.start / 4.).floor() * 4.;
            }
        }
        self.normalize(p, s);
    }

    pub fn normalize(&mut self, p: &Project, _: &Selection) {
        self.beats = self.beats.clamp(0.25, p.length);
        self.start = self.start.clamp(0., (p.length - self.beats).max(0.));
        self.track_offset = self.track_offset.min(p.tracks.len().saturating_sub(1));
    }
}

pub fn run(args: &[String]) {
    let silent = args.iter().any(|s| s == "--silent");
    let blank = args.iter().any(|s| s == "--blank");
    let spec = AppSpec {
        min_size: Some((540., 420.)),
        scenes: &[
            ("grid", |s: &mut Studio| s.selection.panel = Panel::Grid),
            ("sound", |s: &mut Studio| s.selection.panel = Panel::Sound),
            ("mix", |s: &mut Studio| s.selection.panel = Panel::Mix),
            ("automation", |s: &mut Studio| {
                s.selection.panel = Panel::Automation
            }),
            ("blank", |s: &mut Studio| {
                s.act(Command::New { name: None });
                s.notice = None;
            }),
            ("agent", |s: &mut Studio| s.open(Modal::Agent)),
            ("songbook", |s: &mut Studio| s.open(Modal::Songbook)),
            ("patches", |s: &mut Studio| s.open(Modal::Presets)),
            ("add", |s: &mut Studio| s.open(Modal::AddTrack)),
            ("ideas", |s: &mut Studio| s.open(Modal::Ideas)),
            ("track", |s: &mut Studio| s.open(Modal::Track)),
            ("clip", |s: &mut Studio| s.open(Modal::Clip)),
            ("save", |s: &mut Studio| s.open(Modal::Save)),
            ("export", |s: &mut Studio| s.open(Modal::Export)),
            ("help", |s: &mut Studio| s.open(Modal::Help)),
            ("settings", |s: &mut Studio| s.open(Modal::SongSettings)),
            ("history", |s: &mut Studio| {
                s.selection.panel = Panel::History
            }),
        ],
        setup: Some(|s: &mut Studio, w| s.ui.wake = Some(w)),
        poll: Some(poll),
        ..AppSpec::new("Cadence", (1280., 800.), Studio::new, view)
    };
    let app = App::new(spec).init(move || {
        let mut s = Studio::new();
        if blank {
            s.act(Command::New { name: None });
        }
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
            s.release_all();
            s.ui.keys.clear();
        }
    })
    .on_close_request(|s, tx| {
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
    let changed = s.pump();
    s.continue_after_save(tx);
    live::update(s);
    if let Some(delay) = s.next_poll() {
        tx.wake_after(delay);
    }
    changed
}

fn key_down(s: &mut Studio, k: &KeyEvent, tx: &mut Tx) -> bool {
    if s.ui.modal.is_some() {
        return false;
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
        Key::Command('e') => s.open(Modal::Export),
        Key::Command('g') => s.selection.panel = Panel::Grid,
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
        Key::Home => s.act(Command::Seek { beat: 0. }),
        Key::Text(t) if !k.mods.cmd && !k.mods.ctrl && !k.mods.alt && t.len() == 1 => {
            let ch = t.to_ascii_lowercase().chars().next().unwrap();
            if let Some(i) = "awsedftgyhujkolp".find(ch) {
                if !s.ui.keys.contains_key(&ch) {
                    let pitch = (((s.ui.octave as i16 + 1) * 12) as usize + i).min(127) as u8;
                    s.ui.keys.insert(ch, pitch);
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

fn key_up(s: &mut Studio, k: &KeyEvent, _: &mut Tx) -> bool {
    if let Key::Text(t) = &k.key
        && let Some(ch) = t.to_ascii_lowercase().chars().next()
        && let Some(pitch) = s.ui.keys.remove(&ch)
    {
        s.key_up(pitch);
        return true;
    }
    false
}

impl Studio {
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
    s.ui.live.layout.set(l);
    let mut body = panel(l.w, l.h, base())
        .key("studio")
        .clip_rounded(0.)
        .instant_changes()
        .on_drop_files(|s: &mut Studio, paths, _| {
            if let Some(path) = paths.first() {
                s.drop_file(path.clone());
            }
        })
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
    }
    if let Some(modal) = s.ui.modal {
        body = body.child(dialogs::view(s, l, modal).absolute(0., 0.));
    }
    live::cursors(s);
    body
}
