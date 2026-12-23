use crate::{
    storage::{self, Catalog},
    ui,
};
use anyhow::{Context, Result, ensure};
use cadence_audio::{Engine, Status};
use cadence_bridge::{Call, Server};
use cadence_core::*;
use rune::Waker;
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock, Weak, mpsc},
    time::{Duration, Instant},
};

pub(crate) fn songs() -> &'static [Project] {
    static SONGS: OnceLock<Vec<Project>> = OnceLock::new();
    SONGS.get_or_init(|| {
        let mut book = library::songs();
        book.push(library::kite_string());
        book
    })
}

pub(crate) fn presets() -> &'static [(String, Patch)] {
    static PRESETS: OnceLock<Vec<(String, Patch)>> = OnceLock::new();
    PRESETS.get_or_init(library::presets)
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Selection {
    pub track: Option<u64>,
    pub clip: Option<u64>,
    #[serde(skip)]
    pub clips: std::collections::BTreeSet<u64>,
    pub notes: Vec<u64>,
    pub panel: Panel,
}

impl Selection {
    pub fn first(project: &Project) -> Self {
        let t = project.tracks.first();
        Self {
            track: t.map(|t| t.id),
            clip: t.and_then(|t| t.clips.first()).map(|c| c.id),
            ..Default::default()
        }
    }
}

pub(crate) struct Held {
    pub start_beat: f64,
    pub down: Instant,
    pub velocity: f32,
    pub release: Option<Instant>,
}

pub(crate) struct Recording {
    pub author: Author,
    pub track: u64,
    pub clip: u64,
    pub notes: Vec<NoteInput>,
    pub performance: Vec<PerformancePoint>,
    pub new_expression: bool,
    pub monitored: Option<Arc<Project>>,
    pub started: Instant,
    pub backing: Arc<Project>,
    pub grid: Option<f64>,
    pub capacity: usize,
    pub published: usize,
    pub last_beat: f64,
}

pub(crate) struct Work {
    pub job: storage::Job,
    pub revision: u64,
    pub snapshot: Arc<Project>,
    pub author: Author,
    pub call: Option<Call>,
}

pub(crate) struct Completion {
    pub done: Result<storage::Done>,
    pub revision: u64,
    pub snapshot: Arc<Project>,
    pub author: Author,
    pub call: Option<Call>,
}

pub(crate) struct Services {
    pub server: Option<Server>,
    pub submit: mpsc::SyncSender<Work>,
    pub complete: mpsc::Receiver<Completion>,
    pub wake: Waker,
}

pub(crate) struct Studio {
    pub launcher: crate::launcher::State,
    pub session: Session,
    pub selection: Selection,
    pub clipboard: Option<ui::Copied>,
    pub compare_selection: Option<Selection>,
    pub cue: Option<crate::cue::Cue>,
    pub ui: ui::Ui,
    pub plugins: ui::plugins::State,
    pub grid: crate::grid_editor::Editor,
    pub midi_input: crate::midi_input::MidiInput,
    pub input: crate::capture::Input,
    pub audio: crate::audio_setup::AudioSetup,
    pub preview: Option<Arc<Project>>,
    pub status: Status,
    media_issues: (u64, u64),
    pub engine: Option<Engine>,
    pub services: Option<Services>,
    pub held: HashMap<(u64, u8), Held>,
    pub recording: Option<Recording>,
    pub catalog: Catalog,
    pub extensions: crate::actions::extensions::State,
    pub saved: Option<storage::Saved>,
    pub native_clean: Weak<Project>,
    pub opened_at: u64,
    pub score: Option<crate::score::Link>,
    pub autosave: Option<Instant>,
    pub busy: usize,
    pub melody_busy: bool,
    pub stretch: crate::stretch::State,
    pub printing: crate::printing::State,
    pub notice: Option<(String, Instant, bool)>,
    pub silent: bool,
    pub hand: Option<Instant>,
    pub headless: bool,
    pub directed: u64,
    pub bridge_error: Option<String>,
}

impl Studio {
    pub fn dirty(&self) -> bool {
        if self.score.is_some() && self.saved.is_none() {
            self.session.dirty()
        } else {
            !self
                .native_clean
                .ptr_eq(&Arc::downgrade(self.session.original()))
        }
    }

    pub fn new() -> Self {
        Self::startup(false)
    }

    pub fn startup(blank: bool) -> Self {
        let song = if blank {
            Project::blank("Untitled")
        } else {
            library::opening_song()
        };
        let selection = Selection::first(&song);
        let ui = ui::Ui::new(&song);
        let session = Session::new(song).expect("Factory project must be valid");
        Self {
            launcher: Default::default(),
            native_clean: Arc::downgrade(session.original()),
            session,
            selection,
            clipboard: None,
            ui,
            plugins: Default::default(),
            grid: Default::default(),
            midi_input: Default::default(),
            input: Default::default(),
            audio: Default::default(),
            compare_selection: None,
            cue: None,
            preview: None,
            media_issues: (0, 0),
            status: Status {
                playing: false,
                beat: 0.,
                device: None,
                sample_rate: 48000,
                master: [0.; 2],
                tracks: vec![],
            },
            services: None,
            engine: None,
            held: HashMap::new(),
            recording: None,
            catalog: Catalog::default(),
            extensions: Default::default(),
            autosave: None,
            busy: 0,
            melody_busy: false,
            stretch: Default::default(),
            printing: Default::default(),
            saved: None,
            opened_at: 0,
            score: None,
            notice: None,
            silent: true,
            hand: None,
            headless: false,
            directed: 0,
            bridge_error: None,
        }
    }

    pub fn start(&mut self, silent: bool, wake: Waker) -> Result<()> {
        if self.services.is_some() {
            return Ok(());
        }
        self.silent = silent;
        if let Err(e) = cadence_clap::configure(&storage::home()) {
            self.error(format!("Plug-in shelf disabled · {e}"));
        }
        let (submit, work) = mpsc::sync_channel::<Work>(8);
        let (results, complete) = mpsc::channel();
        let waker = wake.clone();
        std::thread::Builder::new()
            .name("cadence-files".into())
            .spawn(move || {
                let root = storage::home();
                let mut recovery = storage::Recovery::default();
                for work in work {
                    let done = storage::run(&root, &mut recovery, work.job, &work.snapshot);
                    let item = Completion {
                        done,
                        revision: work.revision,
                        snapshot: work.snapshot,
                        author: work.author,
                        call: work.call,
                    };
                    if results.send(item).is_err() {
                        break;
                    }
                    waker();
                }
            })?;
        let bridge_wake = wake.clone();
        let server = match cadence_bridge::listen(move || bridge_wake()) {
            Ok(server) => Some(server),
            Err(e) => {
                self.bridge_error = Some(format!("{e:#}"));
                None
            }
        };
        self.services = Some(Services {
            server,
            submit,
            complete,
            wake,
        });
        self.start_engine();
        self.schedule(storage::Job::Files, Author::You, None);
        Ok(())
    }

    pub fn start_engine(&mut self) {
        let project = self.session.project().clone();
        let mut engine = if self.silent {
            Engine::new(project, true)
        } else {
            Engine::waiting(project)
        };
        engine.seek(self.status.beat);
        if self.status.playing {
            engine.play();
        }
        self.status = engine.status();
        self.engine = Some(engine);
        if !self.silent {
            self.start_output();
        }
    }

    pub fn missing_output(&self) -> bool {
        self.engine.is_some()
            && !self.silent
            && !self.audio.opening()
            && self.status.device.is_none()
    }

    pub fn serve(blank: bool) -> Result<()> {
        let mut studio = Self::startup(blank);
        let current = std::thread::current();
        studio.start(true, Arc::new(move || current.unpark()))?;
        if let Some(error) = &studio.bridge_error {
            anyhow::bail!("{error}");
        }
        loop {
            studio.pump();
            if let Some(delay) = studio.next_poll() {
                std::thread::park_timeout(delay);
            } else {
                std::thread::park();
            }
        }
    }

    pub fn project(&self) -> &Project {
        if self.preview.is_none() && self.cue.as_ref().is_some_and(|cue| !cue.active()) {
            return self.session.project();
        }
        self.timeline()
    }

    pub fn timeline(&self) -> &Project {
        self.preview
            .as_deref()
            .unwrap_or_else(|| self.playback_document())
    }

    pub fn track(&self) -> Option<&Track> {
        self.project().track(self.selection.track?)
    }

    pub fn clip(&self) -> Option<&Clip> {
        self.project().clip(self.selection.clip?).map(|(_, c)| c)
    }

    pub fn message(&mut self, text: impl Into<String>) {
        self.notice = Some((
            text.into(),
            Instant::now() + Duration::from_millis(3000),
            false,
        ));
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now() + Duration::from_secs(6), true));
    }

    pub fn install_preview(&mut self, project: Arc<Project>) {
        if self.launcher.active() {
            self.error("Return to the timeline before previewing an edit.");
            return;
        }
        if let Some(engine) = &mut self.engine {
            engine.update(project.clone());
        }
        self.preview = Some(project);
    }

    pub fn cancel_preview(&mut self) {
        if self.preview.take().is_some() {
            self.update_engine();
        }
    }

    pub fn update_engine(&mut self) {
        if self.launcher.active() {
            return;
        }
        self.preview = None;
        self.grid.cancel_wire();
        let resume = self.sync_cue();
        let document = self.playback_document().clone();
        if let Some(engine) = &mut self.engine {
            engine.update(document.clone());
            self.status.tracks = engine.status().tracks;
        }
        if self.status.beat > document.length {
            self.seek(0.);
        }
        if let Some(point) = resume {
            self.restore_cue(point);
        }
    }

    pub fn showing(&self, modal: ui::Modal) -> bool {
        self.headless || self.ui.modal == Some(modal)
    }

    pub fn hand_editing(&self) -> bool {
        self.hand.is_some_and(|until| Instant::now() < until)
            || self.input.editor.is_some()
            || self.preview.is_some()
            || self.panning()
            || self.confirming_plugin()
            || self.grid.editing()
            || self.ui.value_tip.is_some()
            || self.ui.arrange_drag.is_some()
            || self.ui.overview_drag.is_some()
            || self.ui.piano_drag.is_some()
            || self.ui.auto_drag.is_some()
            || self.ui.beat_editor.editing()
    }

    pub fn normalize_selection(&mut self) {
        let p = self.session.project();
        let p = self
            .cue
            .as_ref()
            .filter(|_| self.session.variation().is_some())
            .map_or(p, |c| c.aligned(p));
        let s = &mut self.selection;
        let before = s.clip;
        let before_track = s.track;
        if self.ui.clip_focus && !s.clips.is_empty() {
            let live: std::collections::HashSet<_> = p
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .map(|c| c.id)
                .collect();
            s.clips.retain(|id| live.contains(id));
            if let Some((track, _)) = s.clip.and_then(|id| p.clip(id)) {
                s.track = Some(track.id);
            }
        } else {
            s.clips.clear();
        }
        if s.track.and_then(|id| p.track(id)).is_none() {
            s.track = p.tracks.first().map(|t| t.id);
        }
        if let Some(t) = s.track.and_then(|id| p.track(id)) {
            if !t.clips.iter().any(|c| Some(c.id) == s.clip) {
                s.clip = t.clips.first().map(|c| c.id);
            }
        } else {
            s.clip = None;
        }
        if s.clip != before || s.track != before_track {
            if s.clip != before || s.clips.is_empty() {
                s.clips.clear();
                self.ui.clip_focus = false;
            }
            self.ui.focus_clip(p, s);
        }
        if !s.notes.is_empty() {
            if let Some((_, c)) = s.clip.and_then(|id| p.clip(id)) {
                let live: std::collections::HashSet<_> = c.notes.iter().map(|n| n.id).collect();
                s.notes.retain(|id| live.contains(id));
            } else {
                s.notes.clear();
            }
        }
        self.ui.normalize(p, s);
    }

    pub fn changed(&mut self) {
        self.compare_selection = None;
        self.normalize_selection();
        self.update_engine();
        self.autosave = Some(Instant::now() + Duration::from_millis(950));
    }

    pub fn select(
        &mut self,
        track: Option<u64>,
        clip: Option<u64>,
        notes: Option<Vec<u64>>,
        panel: Option<Panel>,
    ) -> Result<()> {
        let p = self.session.project();
        let mut s = self.selection.clone();
        if track.is_some() || clip.is_some() || notes.is_some() {
            s.clips.clear();
        }
        if let Some(id) = track {
            let t = p.track(id).with_context(|| format!("No track {id}"))?;
            if s.track != track {
                s.track = track;
                s.clip = t.clips.first().map(|c| c.id);
                s.notes.clear();
            }
        }
        if let Some(id) = clip {
            let (t, _) = p.clip(id).with_context(|| format!("No clip {id}"))?;
            ensure!(
                track.is_none_or(|want| want == t.id),
                "Clip belongs to another track"
            );
            s.track = Some(t.id);
            if s.clip != clip {
                s.notes.clear();
            }
            s.clip = clip;
        }
        if let Some(notes) = notes {
            let (_, c) = s
                .clip
                .and_then(|id| p.clip(id))
                .context("Select a clip first")?;
            if !notes.is_empty() {
                let all: std::collections::HashSet<_> = c.notes.iter().map(|n| n.id).collect();
                ensure!(
                    notes.iter().all(|n| all.contains(n)),
                    "Some notes are not in this clip"
                );
            }
            s.notes = notes;
            s.notes.sort_unstable();
            s.notes.dedup();
            if !s.notes.is_empty() {
                self.ui.clip_focus = false;
            }
        }
        if let Some(panel) = panel {
            s.panel = panel;
        }
        if s.clip != self.selection.clip || s.track != self.selection.track {
            self.ui.clip_focus = false;
            self.ui.focus_clip(p, &s);
        }
        if s.track != self.selection.track || s.panel != self.selection.panel {
            self.grid.cancel_wire();
        }
        self.selection = s;
        self.stretch
            .selected(self.selection.track, self.selection.clip);
        self.printing
            .selected(self.selection.track, self.selection.clip);
        self.normalize_selection();
        Ok(())
    }

    pub fn next_poll(&self) -> Option<Duration> {
        if self.launcher.waiting()
            || self.status.playing
            || self.source_active()
            || !self.held.is_empty()
            || self.recording.is_some()
            || self.midi_input.controls_pending()
            || self.ui.meter_active
        {
            return Some(Duration::from_millis(16));
        }
        let instant = Instant::now();
        [
            self.autosave,
            self.notice.as_ref().map(|(_, until, _)| *until),
            self.audio_poll().map(|delay| instant + delay),
            self.score.is_some().then(|| instant + crate::score::POLL),
            (self.stretch.active() || self.printing.active())
                .then(|| instant + Duration::from_millis(60)),
            self.watching_plugins()
                .then(|| instant + Duration::from_millis(180)),
        ]
        .into_iter()
        .flatten()
        .min()
        .map(|deadline| deadline.saturating_duration_since(instant))
    }

    pub fn pump(&mut self) -> bool {
        let mut changed = self.pump_audio();
        if let Some(engine) = &self.engine {
            let mut status = engine.status();
            let issues = engine.media_status();
            let warning = engine.voice_warning();
            changed |= self.pump_sources(&mut status);
            changed |= status.playing != self.status.playing || status.device != self.status.device;
            self.status = status;
            if let Some(warning) = warning
                && !self.ui.live.voice_warning
            {
                self.error(warning);
                changed = true;
            }
            self.ui.live.voice_warning = warning.is_some();
            let previous = std::mem::replace(&mut self.media_issues, issues);
            if issues.1 > previous.1 {
                self.error(
                    "Audio file changed or unreadable · Reopen and relink the original audio",
                );
                changed = true;
            } else if issues.0 > previous.0 {
                self.error("Disk too slow · Some streamed audio arrived late");
                changed = true;
            }
        }
        changed |= self.pump_launcher();
        changed |= self.pump_capture();
        changed |= self.pump_plugins();
        changed |= self.pump_midi();
        changed |= self.pump_output();
        changed |= self.pump_stretch();
        changed |= self.pump_print();
        changed |= self.pump_score();
        let now = Instant::now();
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, until, _)| *until <= now)
        {
            self.notice = None;
            changed = true;
        }
        if self.autosave.is_some_and(|due| due <= now) {
            self.autosave = None;
            if self.services.is_some() {
                self.schedule(storage::Job::Backup, Author::You, None);
                changed = true;
            }
        }
        let release: Vec<_> = self
            .held
            .iter()
            .filter(|(_, key)| {
                key.release.is_some_and(|deadline| deadline <= now)
                    || now.duration_since(key.down).as_secs() > 60
            })
            .map(|(key, _)| *key)
            .collect();
        for (t, p) in release {
            self.release(t, p);
            changed = true;
        }
        if !self.status.playing && self.recording.is_some() {
            if let Err(e) = self.finish_recording() {
                self.error(format!("{e:#}"));
            }
            changed = true;
        } else if self.recording.is_some() {
            changed |= self.monitor_recording();
        }
        while let Some(completion) = self
            .services
            .as_ref()
            .and_then(|s| s.complete.try_recv().ok())
        {
            self.finish(completion);
            changed = true;
        }
        for i in 0..24 {
            let Some(call) = self
                .services
                .as_ref()
                .and_then(|s| s.server.as_ref())
                .and_then(|s| s.try_recv())
            else {
                break;
            };
            changed |= self.remote(call);
            if i == 23
                && let Some(s) = &self.services
            {
                (s.wake)();
            }
        }
        changed
    }
}
