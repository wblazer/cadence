use crate::{Studio, capture::Phase, storage, ui::Modal};
use anyhow::{Context, Result, ensure};
use cadence_audio::{
    PreparedOutput, Recorder, RecordingStatus,
    devices::{self, Input, Output, Ports, Profile},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{ErrorKind, Read},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

const FILE: &str = "audio-setup.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub output: Output,
    pub input: Input,
}

impl Settings {
    fn load(root: &Path) -> Result<Self> {
        let path = root.join(FILE);
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        ensure!(
            meta.is_file() && meta.len() <= 64 * 1024,
            "Invalid audio setup file"
        );
        let saved: Self = serde_json::from_reader(File::open(path)?.take(64 * 1024))?;
        saved.input.channels.required()?;
        ensure!(
            matches!(saved.output.rate, None | Some(44100 | 48000 | 96000)),
            "Unknown output rate"
        );
        Ok(saved)
    }

    fn save(&self, root: &Path) -> Result<()> {
        storage::directory(root)?;
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.persist(root.join(FILE))?;
        Ok(())
    }
}

pub struct Source {
    pub input: Input,
    pub profile: Profile,
    pub fixture: Option<String>,
}

struct Task<T> {
    rx: Receiver<Result<T>>,
    started: Instant,
}

impl<T: Send + 'static> Task<T> {
    fn start(
        wake: Option<rune::Waker>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("cadence-audio-setup".into())
            .spawn(move || {
                let _ = tx.send(work());
                if let Some(wake) = wake {
                    wake();
                }
            })?;
        Ok(Self {
            rx,
            started: Instant::now(),
        })
    }

    fn poll(&self) -> Option<Result<T>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) if self.started.elapsed() < Duration::from_secs(5) => None,
            Err(TryRecvError::Empty) => Some(Err(anyhow::anyhow!(
                "Device isn't responding. Check the connection and retry."
            ))),
            Err(TryRecvError::Disconnected) => {
                Some(Err(anyhow::anyhow!("Audio setup stopped. Retry.")))
            }
        }
    }
}

struct Opening {
    task: Task<PreparedOutput>,
    settings: Settings,
    save: bool,
}

enum Reading {
    Level(RecordingStatus),
    Finished(Result<()>),
}

struct Check {
    stop: SyncSender<()>,
    readings: Receiver<Reading>,
}

impl Check {
    fn start(settings: Settings) -> Result<Self> {
        let (stop, cancelled) = mpsc::sync_channel(1);
        let (tx, readings) = mpsc::sync_channel(2);
        std::thread::Builder::new()
            .name("cadence-check-input".into())
            .spawn(move || {
                let run = || -> Result<()> {
                    let deadline = Instant::now() + Duration::from_secs(8);
                    let stopped = || !matches!(cancelled.try_recv(), Err(TryRecvError::Empty));
                    if stopped() {
                        return Ok(());
                    }
                    let meter = Recorder::meter(&settings.input, settings.output.profile)?;
                    if stopped() || Instant::now() >= deadline {
                        return Ok(());
                    }
                    meter.begin()?;
                    loop {
                        let level = meter.status();
                        ensure!(
                            !level.failed,
                            "Input stopped responding. Check its connection."
                        );
                        let _ = tx.try_send(Reading::Level(level));
                        if level.full
                            || Instant::now() >= deadline
                            || !matches!(
                                cancelled.recv_timeout(Duration::from_millis(40)),
                                Err(mpsc::RecvTimeoutError::Timeout)
                            )
                        {
                            return Ok(());
                        }
                    }
                };
                let result = run();
                let _ = tx.send(Reading::Finished(result));
            })?;
        Ok(Self { stop, readings })
    }
}

#[derive(Default)]
pub struct AudioSetup {
    pub active: Settings,
    pub draft: Settings,
    pub ports: Ports,
    pub picker: Option<bool>,
    pub input_tab: bool,
    pub failure: Option<String>,
    pub output_problem: Option<String>,
    pub level: Option<RecordingStatus>,
    pub peak: [f32; 2],
    pub released: bool,
    scan: Option<Task<Ports>>,
    opening: Option<Opening>,
    check: Option<Check>,
    saved_profile: Profile,
}

impl AudioSetup {
    pub fn opening(&self) -> bool {
        self.opening.is_some()
    }

    pub fn checking(&self) -> bool {
        self.check.is_some()
    }

    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    pub fn reset_level(&mut self) {
        self.level = None;
        self.peak = [0.; 2];
        self.failure = None;
    }

    pub fn stop_check(&mut self) {
        if let Some(check) = &self.check {
            let _ = check.stop.try_send(());
        }
    }

    fn commit(&mut self, settings: Settings) {
        let mut saved = settings.clone();
        if settings.output.profile == self.active.output.profile {
            saved.output.profile = self.saved_profile;
        }
        self.active = settings;
        self.saved_profile = saved.output.profile;
        self.failure = saved
            .save(&storage::home())
            .err()
            .map(|_| "Applied for now. Cadence couldn't save audio setup for next time.".into());
    }
}

impl Studio {
    pub fn start_output(&mut self) {
        match Settings::load(&storage::home()) {
            Ok(settings) => self.audio.active = settings,
            Err(_) => {
                self.audio.output_problem = Some("Couldn’t read the saved audio setup. Choose a device or use the system default.".into());
                return;
            }
        }
        self.audio.saved_profile = self.audio.active.output.profile;
        if Profile::environment() == Profile::Live {
            self.audio.active.output.profile = Profile::Live;
        }
        self.audio.draft = self.audio.active.clone();
        self.retry_audio();
    }

    pub fn capture_source(&self) -> Source {
        Source {
            input: self.audio.active.input.clone(),
            profile: self.audio.active.output.profile,
            fixture: self.input.fixture.clone(),
        }
    }

    pub fn ensure_audio_ready(&self) -> Result<()> {
        ensure!(
            !self.launcher.active(),
            "Return to the timeline before using the audio device"
        );
        ensure!(
            !self.audio.opening(),
            "Wait for the audio output to connect"
        );
        ensure!(!self.audio.checking(), "Stop checking input levels first");
        Ok(())
    }

    pub fn setup_locked(&self) -> bool {
        self.input.editor.is_some() || self.input_locked()
    }

    pub fn input_locked(&self) -> bool {
        self.silent
            || self.engine.is_none()
            || self
                .input
                .take
                .as_ref()
                .is_some_and(|t| t.phase != Phase::Review || self.input.editor.is_none())
            || self.printing.active()
            || self.recording.is_some()
            || self.launcher.active()
            || self.auditioning_source()
            || self.audio.checking()
            || self.audio.opening()
    }

    pub fn init_audio_panel(&mut self) {
        self.audio.picker = None;
        if !self.audio.opening() {
            self.audio.draft = self.audio.active.clone();
            self.audio.reset_level();
        }
    }

    pub fn scan_audio(&mut self, input: bool) {
        if self.input_locked() || self.audio.scanning() {
            return;
        }
        self.audio.picker = Some(input);
        self.audio.failure = None;
        self.audio.ports = Ports::default();
        match Task::start(
            self.services.as_ref().map(|s| s.wake.clone()),
            devices::scan,
        ) {
            Ok(task) => self.audio.scan = Some(task),
            Err(e) => self.audio.failure = Some(e.to_string()),
        }
    }

    pub fn check_input(&mut self) {
        if self.setup_locked() || self.ui.modal != Some(Modal::AudioSetup) {
            return;
        }
        self.audio.reset_level();
        match Check::start(self.audio.draft.clone()) {
            Ok(check) => self.audio.check = Some(check),
            Err(e) => self.audio.failure = Some(e.to_string()),
        }
    }

    pub fn apply_audio(&mut self) {
        if self.setup_locked() {
            return;
        }
        let settings = self.audio.draft.clone();
        if settings.output != self.audio.active.output {
            self.open_output(settings, true);
        } else {
            self.audio.commit(settings);
        }
    }

    pub fn choose_input(&mut self, input: Input) {
        if !self.input_locked() {
            let mut settings = self.audio.active.clone();
            settings.input = input;
            self.audio.commit(settings);
        }
    }

    pub fn default_output(&mut self) {
        if !self.setup_locked() {
            self.audio.draft.output = Output::default();
            self.audio.reset_level();
            let mut request = self.audio.active.clone();
            request.output = Output::default();
            self.open_output(request, true);
        }
    }

    pub fn retry_audio(&mut self) {
        if !self.setup_locked() {
            self.open_output(self.audio.active.clone(), false);
        }
    }

    pub fn release_output(&mut self) {
        if !self.setup_locked()
            && let Some(engine) = &mut self.engine
        {
            engine.disconnect_output();
            self.status = engine.status();
            self.audio.released = true;
            self.audio.output_problem = None;
            self.audio.failure = None;
            self.audio.picker = None;
        }
    }

    fn open_output(&mut self, settings: Settings, save: bool) {
        self.audio.failure = None;
        let request = settings.output.clone();
        match Task::start(self.services.as_ref().map(|s| s.wake.clone()), move || {
            PreparedOutput::open(&request)
        }) {
            Ok(task) => {
                self.audio.opening = Some(Opening {
                    task,
                    settings,
                    save,
                })
            }
            Err(e) => self.audio.failure = Some(e.to_string()),
        }
    }

    pub fn audio_poll(&self) -> Option<Duration> {
        if self.audio.opening() || self.audio.checking() || self.audio.scanning() {
            Some(Duration::from_millis(16))
        } else if self.ui.modal == Some(Modal::AudioSetup) {
            Some(Duration::from_millis(150))
        } else if self.status.device.is_some() {
            Some(Duration::from_millis(750))
        } else {
            None
        }
    }

    pub fn pump_audio(&mut self) -> bool {
        let mut changed = self.ui.modal == Some(Modal::AudioSetup);
        if let Some(result) = self.audio.scan.as_ref().and_then(Task::poll) {
            self.audio.scan = None;
            match result {
                Ok(ports) => self.audio.ports = ports,
                Err(error) => self.audio.failure = Some(format!("Scan failed · {error:#}")),
            }
        }
        if let Some(result) = self.audio.opening.as_ref().and_then(|o| o.task.poll()) {
            let plan = self.audio.opening.take().unwrap();
            changed = true;
            let result = result.and_then(|ready| {
                ensure!(
                    !self.setup_locked(),
                    "Finish the take before switching outputs"
                );
                let engine = self.engine.as_mut().context("No audio engine")?;
                engine.switch_output(ready)?;
                for (&(track, pitch), key) in &self.held {
                    engine.note_on(track, pitch, key.velocity);
                }
                Ok(())
            });
            match result {
                Ok(()) => {
                    self.audio.output_problem = None;
                    self.audio.released = false;
                    if plan.save {
                        self.audio.commit(plan.settings);
                    }
                }
                Err(error) => {
                    let problem = devices::explain(&error);
                    if self.status.device.is_none() {
                        self.audio.output_problem = Some(problem);
                    } else {
                        self.audio.failure = Some(format!("Kept the current output · {problem}"));
                    }
                }
            }
        }
        if self.ui.modal != Some(Modal::AudioSetup) {
            self.audio.stop_check();
        }
        while let Some(check) = self.audio.check.as_ref() {
            match check.readings.try_recv() {
                Ok(Reading::Level(level)) => {
                    self.audio.level = Some(level);
                    for (peak, current) in self.audio.peak.iter_mut().zip(level.peak) {
                        *peak = peak.max(current);
                    }
                }
                Ok(Reading::Finished(result)) => {
                    self.audio.check = None;
                    if let Err(e) = result {
                        self.audio.failure =
                            Some(format!("Check input · {}", devices::explain(&e)));
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.audio.failure = Some("Input check interrupted".into());
                    self.audio.check = None;
                }
            }
        }
        changed
    }

    pub fn audio_state(&self) -> Value {
        let settings = &self.audio.active;
        let actual = self.engine.as_ref().and_then(|e| e.output_info());
        let take = self.input.take.as_ref();
        let output = if self.silent {
            "silent"
        } else if self.audio.opening() {
            "connecting"
        } else if actual.is_some() {
            "streaming"
        } else if self.audio.released {
            "released"
        } else {
            "unavailable"
        };
        let input = if self.audio.checking() {
            "checking"
        } else if take.is_some_and(|t| t.audio.is_none()) {
            if self.input.fixture.is_some() {
                "fixture"
            } else {
                "capture"
            }
        } else {
            "closed"
        };
        let (source, levels) = if self.audio.checking() {
            (&self.audio.draft, self.audio.level)
        } else {
            (
                settings,
                take.filter(|t| t.audio.is_none()).and_then(|t| t.levels),
            )
        };
        json!({
            "output": {
                "state":output,
                "selected": settings.output.port.as_ref().map(|p| &p.name),
                "profile":settings.output.profile, "requested_frames":settings.output.profile.frames(),
                "requested_hz": settings.output.rate,
                "actual":actual.map(|a| json!({
                    "backend":a.backend,"channels":a.channels,"sample_rate":a.sample_rate,"xruns":a.xruns,
                    "block_frames":a.frames, "block_ms":a.frames as f64 * 1000. / a.sample_rate as f64,
                })),
            },
            "input":{
                "state":input, "monitoring":false,
                "selected":source.input.port.as_ref().map(|p| &p.name),
                "channels":source.input.channels,"requested_frames":source.output.profile.frames(),
                "actual":levels.map(|l|json!({
                    "channels":l.channels,"sample_rate":l.sample_rate,"block_frames":l.block_frames,
                })),
            }
        })
    }
}
