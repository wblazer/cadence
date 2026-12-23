use super::{
    Job, Outcome, Studio,
    extensions::{Task, shelf::Shelf},
    presets,
};
use crate::capture::Phase;
use anyhow::{Context, Result, bail, ensure};
use cadence_bridge::Call;
use cadence_core::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

mod comp;
mod devices;
mod shelf;
mod snapshot;
mod wave;
use snapshot::{Snapshot, Stamp};

const MAX_COMMAND: u64 = 256 * 1024;
const MAX_FRAME: usize = 4 * 1024 * 1024;
const STARTUP: Duration = Duration::from_secs(8);
const PULSE: Duration = Duration::from_millis(30);
const QUEUE: usize = 32;
const HAND: Duration = Duration::from_secs(20);
const IDLE: Duration = Duration::from_millis(200);
const QUIET: f32 = 0.0004;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Snapshot,
    Play,
    Pause,
    Stop,
    Seek {
        beat: f64,
    },
    Select {
        track: Option<u64>,
        clip: Option<u64>,
        notes: Option<Vec<u64>>,
        panel: Option<Panel>,
    },
    Audition {
        track: u64,
        pitch: u8,
        velocity: f32,
    },
    Record {
        enabled: Option<bool>,
    },
    Edit {
        label: Option<String>,
        edits: Vec<Edit>,
    },
    ShiftNotes {
        label: String,
        clip: u64,
        mask: String,
        start: f64,
        length: f64,
        pitch: i8,
    },
    Gesture {
        active: bool,
    },
    Preview {
        edits: Vec<Edit>,
    },
    PreviewEnd,
    Device(devices::Device),
    Plugin(shelf::Shelf),
    Comp(comp::Comp),
    Wave(wave::Wave),
    Tool(Shelf),
    Take {
        step: devices::Take,
    },
    Undo,
    Redo,
    New {
        name: Option<String>,
    },
    Open {
        path: PathBuf,
    },
    LinkScore {
        path: PathBuf,
    },
    ResolveScore {
        keep: crate::score::Prefer,
    },
    UnlinkScore,
    Save,
    SaveAs {
        path: PathBuf,
        #[serde(default)]
        overwrite: bool,
    },
    Export {
        path: PathBuf,
        sample_rate: Option<u32>,
        #[serde(default)]
        range: ExportRange,
        start: Option<f64>,
        end: Option<f64>,
        tail: Option<ExportTail>,
        #[serde(default)]
        overwrite: bool,
        max_zip_bytes: Option<u64>,
    },
    Import {
        path: PathBuf,
        beat: Option<f64>,
        track: Option<u64>,
        #[serde(default)]
        sampler: bool,
    },
    Hear {
        side: Option<Side>,
    },
    Keep,
    Discard,
    Command {
        command: Command,
    },
}

struct Pending {
    id: u64,
    result: bool,
    response: mpsc::Receiver<Response>,
}

#[derive(Default)]
struct Link {
    pending: Vec<Pending>,
    replies: VecDeque<Value>,
    sent: Option<Stamp>,
    sent_clip: Option<u64>,
    pulse: bool,
    notice: Option<Instant>,
    devices: Option<Value>,
    checked: Option<Instant>,
    sheet: Option<Arc<comp::Sheet>>,
    phrases: Option<PhraseStamp>,
}

type PhraseStamp = Option<(u64, Option<Side>)>;

fn absolute(path: &std::path::Path) -> Result<()> {
    ensure!(
        path.is_absolute() && path.file_name().is_some(),
        "Choose an absolute file path"
    );
    Ok(())
}

fn native(path: &std::path::Path) -> Result<()> {
    absolute(path)?;
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cadence")),
        "Choose a .cadence project"
    );
    Ok(())
}

impl Link {
    fn check(studio: &Studio, generation: Option<u64>) -> Result<()> {
        let now = studio.session.revision();
        ensure!(
            generation == Some(now),
            "The song changed before that arrived · Nothing was overwritten, try it again"
        );
        Ok(())
    }

    fn call(&mut self, id: u64, request: Request, result: bool) -> Call {
        let (call, response) = Call::local(request);
        self.pending.push(Pending {
            id,
            response,
            result,
        });
        call
    }

    fn file(
        &mut self,
        studio: &mut Studio,
        id: u64,
        generation: Option<u64>,
        job: Job,
    ) -> Result<()> {
        ensure!(
            !studio.launcher.active() && studio.recording.is_none() && studio.input.take.is_none(),
            "Finish the take or return to the timeline first"
        );
        if !matches!(job, Job::ExportPath { .. }) {
            studio.no_pending()?;
        }
        let call = self.call(
            id,
            Request {
                if_revision: generation,
                command: Command::Status,
            },
            false,
        );
        studio.schedule(job, Author::You, Some(call));
        Ok(())
    }

    fn background(
        &mut self,
        studio: &Studio,
        id: u64,
        name: &str,
        job: impl FnOnce() -> Result<Value> + Send + 'static,
    ) -> Result<()> {
        let wake = studio
            .services
            .as_ref()
            .context("Studio is still starting")?
            .wake
            .clone();
        let revision = studio.session.revision();
        let request = Request {
            if_revision: None,
            command: Command::Status,
        };
        let call = self.call(id, request, true);
        thread::Builder::new().name(name.into()).spawn(move || {
            call.respond(match job() {
                Ok(data) => Response::success(revision, data),
                Err(error) => Response::failure(revision, format!("{error:#}")),
            });
            wake();
        })?;
        Ok(())
    }

    fn dispatch(
        &mut self,
        studio: &mut Studio,
        action: Action,
        id: u64,
        generation: Option<u64>,
    ) -> Result<()> {
        let result = matches!(action, Action::Command { .. });
        ensure!(
            studio.input.editor.is_none()
                || matches!(
                    action,
                    Action::Snapshot
                        | Action::Play
                        | Action::Pause
                        | Action::Stop
                        | Action::PreviewEnd
                        | Action::Gesture { active: false }
                        | Action::Device(
                            devices::Device::List
                                | devices::Device::Scan
                                | devices::Device::MidiPanel { open: false }
                                | devices::Device::Input { .. }
                        )
                        | Action::Comp(_)
                        | Action::Wave(_)
                ),
            "Keep or close the open takes first"
        );
        let command = match action {
            Action::Snapshot => {
                self.sent = None;
                self.phrases = self.phrases.map(|_| None);
                return Ok(());
            }
            Action::Gesture { active } => {
                studio.hand = active.then(|| Instant::now() + HAND);
                if !active {
                    studio.cancel_preview();
                }
                return Ok(());
            }
            Action::Preview { edits } => {
                return preview(studio, generation, &edits).inspect_err(|_| drop_preview(studio));
            }
            Action::Device(device) => {
                self.devices.get_or_insert(Value::Null);
                self.checked = None;
                return device.run(studio, generation);
            }
            Action::Take { step } => return step.run(studio),
            Action::Comp(step) => return step.run(studio),
            Action::Play if studio.input.editor.is_some() => {
                return comp::Comp::Hear { lane: None }.run(studio);
            }
            Action::Pause | Action::Stop if studio.input.editor.is_some() => {
                let step = if capturing(studio) {
                    comp::Comp::Stop
                } else {
                    comp::Comp::Quiet
                };
                return step.run(studio);
            }
            Action::Tool(shelf) => {
                shelf.check()?;
                ensure!(!studio.extensions.busy, "A tool is already working");
                let request = Request {
                    if_revision: None,
                    command: Command::Status,
                };
                let call = self.call(id, request, true);
                studio.schedule(Job::Extension(Task::Shelf(shelf)), Author::You, Some(call));
                return Ok(());
            }
            Action::Wave(query) => {
                let plan = query.plan(studio)?;
                return self.background(studio, id, "blood-wave", move || Ok(plan.run()));
            }
            Action::Plugin(job) => {
                return self.background(studio, id, "blood-plugin-shelf", move || job.run());
            }
            Action::PreviewEnd => {
                drop_preview(studio);
                return Ok(());
            }
            Action::Play => Command::Play,
            Action::Pause => Command::Pause,
            Action::Stop => Command::Stop,
            Action::Seek { beat } => Command::Seek { beat },
            Action::Record { enabled } => Command::Record {
                enabled: enabled.unwrap_or(studio.recording.is_none()),
            },
            Action::Select {
                track,
                clip,
                notes,
                panel,
            } => Command::Select {
                track: track.filter(|&id| id != 0),
                clip: clip.filter(|&id| id != 0),
                notes,
                panel,
                grid_fx: None,
            },
            Action::Audition {
                track,
                pitch,
                velocity,
            } => {
                if velocity == 0. {
                    Command::NoteOff { track, pitch }
                } else {
                    Command::NoteOn {
                        track,
                        pitch,
                        velocity: Some(velocity),
                    }
                }
            }
            Action::Edit { label, edits } => {
                if generation != Some(studio.session.revision()) {
                    drop_preview(studio);
                }
                studio.hand = None;
                Command::Edit { label, edits }
            }
            Action::ShiftNotes {
                label,
                clip,
                mask,
                start,
                length,
                pitch,
            } => {
                Self::check(studio, generation)?;
                let (_, part) = studio
                    .session
                    .project()
                    .clip(clip)
                    .context("No such clip")?;
                let edit = shift_notes(part, &mask, start, length, pitch)?;
                studio.hand = None;
                Command::Edit {
                    label: Some(label),
                    edits: vec![edit],
                }
            }
            Action::Undo => Command::Undo,
            Action::Redo => Command::Redo,
            Action::New { name } => Command::New { name },
            Action::Hear { side } => {
                let v = studio
                    .session
                    .variation()
                    .context("No proposal to compare")?;
                Command::Compare {
                    side: side.unwrap_or(if v.side == Side::A { Side::B } else { Side::A }),
                }
            }
            Action::Keep => Command::Keep,
            Action::Discard => Command::Discard,
            Action::Open { path } if path.extension().is_some_and(|ext| ext == "score") => {
                Self::check(studio, generation)?;
                studio.open_score(&path)?;
                studio.native_clean = Default::default();
                return Ok(());
            }
            Action::LinkScore { path } => {
                Self::check(studio, generation)?;
                studio.link_score(&path)?;
                return Ok(());
            }
            Action::ResolveScore { keep } => {
                Self::check(studio, generation)?;
                studio.resolve_score(keep)?;
                return Ok(());
            }
            Action::UnlinkScore => {
                studio.score = None;
                return Ok(());
            }
            Action::Open { path } => {
                native(&path)?;
                Self::check(studio, generation)?;
                return self.file(studio, id, generation, Job::OpenPath(path));
            }
            Action::Save => {
                if let Some(saved) = &studio.saved {
                    return self.file(
                        studio,
                        id,
                        generation,
                        Job::SavePath {
                            path: saved.path.clone(),
                            overwrite: true,
                            expected: Some(saved.clone()),
                        },
                    );
                }
                if let Some(score) = &studio.score {
                    ensure!(!score.trouble(), "Not saved: {}", score.status());
                    let name = score.path().file_name().unwrap_or_default();
                    studio.message(format!("{} saves by itself", name.to_string_lossy()));
                    return Ok(());
                }
                Command::Save {
                    name: None,
                    overwrite: false,
                }
            }
            Action::SaveAs { path, overwrite } => {
                native(&path)?;
                return self.file(
                    studio,
                    id,
                    generation,
                    Job::SavePath {
                        path,
                        overwrite,
                        expected: None,
                    },
                );
            }
            Action::Import {
                path,
                beat,
                track,
                sampler,
            } => {
                absolute(&path)?;
                Self::check(studio, generation)?;
                let beat = beat.unwrap_or(studio.song_beat());
                ensure!(
                    (0. ..MAX_BEATS).contains(&beat),
                    "Choose a beat inside the song"
                );
                return self.file(
                    studio,
                    id,
                    generation,
                    Job::Import {
                        source: crate::storage::Source::Chosen(path),
                        sampler,
                        track: track.filter(|&id| id != 0),
                        beat,
                        next_id: studio.session.next_id(),
                    },
                );
            }
            Action::Export {
                path,
                sample_rate,
                range,
                start,
                end,
                tail,
                overwrite,
                max_zip_bytes,
            } => {
                absolute(&path)?;
                Self::check(studio, generation)?;
                let format = match path.extension().and_then(|s| s.to_str()) {
                    Some("wav") => Format::Wav,
                    Some("flac") => Format::Flac,
                    Some("mid") => Format::Midi,
                    Some("zip") => Format::Stems,
                    _ => bail!("Export to .wav, .flac, .mid or .zip"),
                };
                let command = Command::Export {
                    name: None,
                    format,
                    sample_rate,
                    range,
                    if_side: None,
                    start,
                    end,
                    tail,
                    max_zip_bytes,
                    preview: false,
                    overwrite: false,
                };
                let Outcome::Later(Job::Export { plan, .. }) =
                    studio.run_command(command, Author::You)?
                else {
                    bail!("Unable to plan export");
                };
                return self.file(
                    studio,
                    id,
                    generation,
                    Job::ExportPath {
                        path,
                        plan,
                        overwrite,
                    },
                );
            }
            Action::Command { command } => {
                ensure!(
                    !matches!(command, Command::Listen { audio: true, .. }),
                    "Use a file export for audio"
                );
                if matches!(command, Command::Phrases { .. }) {
                    self.phrases.get_or_insert(None);
                }
                command
            }
        };
        if matches!(command, Command::Select { .. } | Command::Record { .. }) {
            studio.midi_input.learn = None;
        }
        let edits = matches!(command, Command::Edit { .. });
        let ends_take = matches!(command, Command::Record { enabled: false });
        let guarded = command.requires_revision() && !ends_take
            || matches!(command, Command::Compare { .. } | Command::Export { .. });
        if guarded {
            Self::check(studio, generation)?;
        }
        let request = Request {
            if_revision: Some(studio.session.revision()),
            command,
        };
        let command = request.command.clone();
        let call = self.call(id, request, result);
        studio.execute(command, Author::You, Some(call));
        if edits {
            studio.cancel_preview();
        }
        Ok(())
    }

    fn request(&mut self, studio: &mut Studio, input: Result<Value>) {
        self.pulse = true;
        let mut id = 0;
        let mut stale = false;
        let run = || -> Result<()> {
            let mut input = input?;
            let fields = input.as_object_mut().context("Expected a JSON object")?;
            if let Some(value) = fields.remove("id") {
                id = serde_json::from_value(value)?;
            }
            let generation = fields
                .remove("generation")
                .map(serde_json::from_value)
                .transpose()?;
            stale = generation.is_some_and(|g: u64| g != studio.session.revision());
            let action = serde_json::from_value(input)?;
            let waiting = self.pending.len();
            self.dispatch(studio, action, id, generation)?;
            if id != 0 && self.pending.len() == waiting {
                let now = studio.session.revision();
                self.replies.push_back(notice(id, now, true, ""));
            }
            Ok(())
        };
        if let Err(error) = run() {
            if stale {
                self.sent = None;
            }
            let mut reply = notice(id, studio.session.revision(), false, &format!("{error:#}"));
            reply["stale"] = stale.into();
            self.replies.push_back(reply);
        }
    }

    fn watch(&mut self, studio: &Studio) {
        let interval = if studio.ui.modal == Some(crate::ui::Modal::Midi) {
            PULSE
        } else {
            IDLE
        };
        let due = self.checked.is_none_or(|at| at.elapsed() >= interval);
        if let Some(previous) = self.devices.as_mut().filter(|_| due) {
            self.checked = Some(Instant::now());
            let state = devices::state(studio);
            if *previous != state && self.replies.len() < QUEUE {
                self.replies.push_back(state.clone());
                *previous = state;
            }
        }
    }

    /// A window that has asked about linked phrases once hears every change to them.
    fn follow_phrases(&mut self, studio: &Studio) {
        let Some(sent) = &mut self.phrases else {
            return;
        };
        let session = &studio.session;
        let side = session.variation().map(|v| v.side);
        let now = Some((session.revision(), side));
        if *sent != now && self.replies.len() < QUEUE {
            let view = session.phrases(Some(0));
            self.replies.push_back(json!({"kind":"phrases","generation":session.revision(),"phrases":view.phrases,"pending":view.pending}));
            *sent = now;
        }
    }

    fn collect(&mut self, studio: &Studio) {
        self.pending.retain(|pending| {
            let response = match pending.response.try_recv() {
                Ok(response) => response,
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => Response::failure(studio.session.revision(), "No reply from studio"),
            };
            let id = pending.id;
            let generation = response.revision;
            if let Some(error) = response.error {
                self.replies.push_back(notice(id, generation, false, &error));
            } else if pending.result {
                self.replies.push_back(json!({"kind":"result","ok":true,"generation":generation,"id":id,"data":response.data}));
            } else if id != 0 {
                self.replies.push_back(notice(id, generation, true, ""));
            }
            false
        });
        if let Some((text, instant, error)) = &studio.notice
            && self.notice != Some(*instant)
            && self.replies.len() < QUEUE
        {
            self.replies
                .push_back(notice(0, studio.session.revision(), !error, text));
            self.notice = Some(*instant);
        }
    }
}

fn shift_notes(part: &Clip, mask: &str, start: f64, length: f64, pitch: i8) -> Result<Edit> {
    ensure!(
        mask.len() == part.notes.len()
            && mask.contains('1')
            && mask.bytes().all(|b| matches!(b, b'0' | b'1')),
        "Invalid note selection"
    );
    let tolerance = f64::from(f32::EPSILON) * part.length.max(1.) * 2.;
    let mut notes = Vec::with_capacity(part.notes.len());
    for (mut note, selected) in part.notes.iter().copied().zip(mask.bytes()) {
        if selected == b'1' {
            note.start += start;
            note.length += length;
            note.pitch = note
                .pitch
                .checked_add_signed(pitch)
                .context("Pitch outside MIDI range")?;
            ensure!(
                note.start >= -tolerance
                    && note.length >= MIN_BEAT - tolerance
                    && note.start + note.length <= part.length + tolerance,
                "Notes must stay inside the clip"
            );
            if length != 0. {
                note.length = note.length.min(part.length - note.start).max(MIN_BEAT);
            }
            if start != 0. {
                note.start = note.start.min(part.length - note.length).max(0.);
            }
        }
        notes.push(note.into());
    }
    Ok(Edit::ReplaceNotes {
        clip: part.id,
        notes,
    })
}

fn settle(studio: &mut Studio, step: impl FnOnce(&mut Studio)) -> Result<()> {
    let before = studio.notice.take();
    step(studio);
    match studio.notice.take() {
        Some((text, _, true)) => bail!(text),
        Some(note) => studio.notice = Some(note),
        None => studio.notice = before,
    }
    Ok(())
}

fn preview(studio: &mut Studio, generation: Option<u64>, edits: &[Edit]) -> Result<()> {
    Link::check(studio, generation)?;
    ensure!(
        studio.recording.is_none() && studio.input.take.is_none() && !studio.launcher.active(),
        "Finish the take or return to the timeline first"
    );
    ensure!(
        edits.iter().all(|edit| matches!(
            edit,
            Edit::Track { .. }
                | Edit::Patch { .. }
                | Edit::Preset { .. }
                | Edit::Inserts { .. }
                | Edit::PluginRack { .. }
                | Edit::Send { .. }
                | Edit::Duck { .. }
                | Edit::Master { .. }
                | Edit::Swing { .. }
                | Edit::Clip { .. }
                | Edit::Automate { .. }
                | Edit::Performance { .. }
                | Edit::PerformanceRange { .. }
        )),
        "Preview supports mixer, sound, clip and automation changes"
    );
    studio.check_plugin_edits(edits, Author::You)?;
    let project = studio.session.stage(edits, presets())?.project;
    studio.install_preview(project);
    studio.hand = Some(Instant::now() + HAND);
    Ok(())
}

fn drop_preview(studio: &mut Studio) {
    studio.hand = None;
    studio.cancel_preview();
}

fn notice(id: u64, generation: u64, ok: bool, text: &str) -> Value {
    json!({"kind":"notice","ok":ok,"text":text,"id":id,"generation":generation})
}

enum Frame {
    Snapshot(Box<Snapshot>),
    Selection(Box<Snapshot>),
    Message(Value),
    Sheet(Arc<comp::Sheet>),
}

fn message(value: &Value) -> Vec<u8> {
    snapshot::encode(value).unwrap_or_else(|_| {
        serde_json::to_vec(&notice(
            value["id"].as_u64().unwrap_or(0),
            value["generation"].as_u64().unwrap_or(0),
            false,
            "Reply exceeds 4 MiB · request a smaller page",
        ))
        .unwrap()
    })
}

fn writer(queue: mpsc::Receiver<Frame>, wake: thread::Thread) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let mut partial = false;
    for frame in queue {
        wake.unpark();
        let bytes = match frame {
            Frame::Selection(_) if !partial => continue,
            Frame::Snapshot(snapshot) | Frame::Selection(snapshot) => {
                let (bytes, selected_only) = snapshot.encode();
                partial = selected_only;
                bytes
            }
            Frame::Sheet(sheet) => message(&sheet.encode()),
            Frame::Message(value) => message(&value),
        };
        out.write_all(&bytes)?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

fn reader(queue: mpsc::SyncSender<Result<Value>>, wake: thread::Thread) {
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        let Ok(n) = input
            .by_ref()
            .take(MAX_COMMAND + 1)
            .read_until(b'\n', &mut line)
        else {
            break;
        };
        if n == 0 {
            break;
        }
        let result = if line.last() == Some(&b'\n') {
            serde_json::from_slice(&line).context("Invalid studio request")
        } else if n as u64 > MAX_COMMAND {
            if input.skip_until(b'\n').is_err() {
                break;
            }
            Err(anyhow::anyhow!("Studio command exceeds 256 KiB"))
        } else {
            Err(anyhow::anyhow!("Incomplete studio request"))
        };
        if queue.send(result).is_err() {
            break;
        }
        wake.unpark();
    }
    drop(queue);
    wake.unpark();
}

fn capturing(studio: &Studio) -> bool {
    studio
        .input
        .take
        .as_ref()
        .is_some_and(|take| take.phase != Phase::Review)
}

fn leave(studio: &mut Studio) {
    if let Err(error) = studio.finish_recording() {
        eprintln!("Cadence recording: {error:#}");
    }
    if capturing(studio) {
        studio.stop_capture();
    } else if studio.input.editor.as_ref().is_some_and(|e| e.changed()) {
        studio.keep_takes();
    }
    studio.stop(false);
    if studio.autosave.take().is_some() {
        studio.schedule(Job::Backup, Author::You, None);
    }
}

pub(crate) fn serve(args: &[String]) -> Result<()> {
    let mut studio = Studio::startup(args.iter().any(|arg| arg == "--blank"));
    studio.headless = true;
    let silent = args.iter().any(|arg| arg == "--silent")
        || std::env::var_os("CADENCE_BLOOD_SILENT").is_some_and(|value| value == "1");
    studio.input.fixture = args
        .iter()
        .position(|arg| arg == "--input-fixture")
        .and_then(|i| args.get(i + 1))
        .filter(|_| silent)
        .cloned();
    let owner = thread::current();
    studio.start(silent, Arc::new(move || owner.unpark()))?;
    if let Some(error) = &studio.bridge_error {
        studio.error(format!("MCP unavailable · {error}"));
    }
    let (input, requests) = mpsc::sync_channel(QUEUE);
    let (out, frames) = mpsc::sync_channel(2);
    let wake = thread::current();
    thread::Builder::new()
        .name("blood-requests".into())
        .spawn(move || reader(input, wake))?;
    let wake = thread::current();
    let output = thread::Builder::new()
        .name("blood-feed".into())
        .spawn(move || {
            let result = writer(frames, wake.clone());
            wake.unpark();
            result
        })?;
    let mut link = Link::default();
    if let Some(path) = std::env::var_os("CADENCE_BLOOD_PROJECT").filter(|s| !s.is_empty()) {
        let generation = studio.session.revision();
        let open = json!({"action":"open","path":path.to_string_lossy(),"generation":generation});
        link.request(&mut studio, Ok(open));
    }
    let started = (!link.pending.is_empty()).then(Instant::now);
    let mut closing = false;
    let mut was_lively = false;
    let mut shelf = cadence_clap::generation();
    let mut next = Instant::now();
    loop {
        link.pulse |= studio.pump();
        for i in 0..8 {
            if link.replies.len() + link.pending.len() >= QUEUE {
                break;
            }
            match requests.try_recv() {
                Ok(request) => link.request(&mut studio, request),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if !closing {
                        closing = true;
                        leave(&mut studio);
                    }
                    break;
                }
            }
            if i == 7 {
                thread::current().unpark();
            }
        }
        if studio.hand.is_some_and(|until| until <= Instant::now()) {
            drop_preview(&mut studio);
        }
        let trusted = cadence_clap::generation();
        if trusted != shelf && !studio.launcher.active() {
            shelf = trusted;
            if let Some(engine) = &mut studio.engine {
                engine.refresh_plugins();
            }
        }
        link.collect(&studio);
        link.watch(&studio);
        link.follow_phrases(&studio);
        let stamp = Stamp::new(&studio);
        let opening = link.sent.is_none()
            && started.is_some_and(|t| t.elapsed() < STARTUP)
            && !link.pending.is_empty();
        let changed = link.sent.as_ref() != Some(&stamp);
        if !opening && (changed || link.sent_clip != studio.selection.clip) {
            let snapshot = Box::new(Snapshot::new(&studio));
            let frame = if changed {
                Frame::Snapshot(snapshot)
            } else {
                Frame::Selection(snapshot)
            };
            if out.try_send(frame).is_ok() {
                link.sent = Some(stamp);
                link.sent_clip = studio.selection.clip;
                link.pulse = true;
            }
        }
        let sheet = studio.input.editor.as_ref().map(comp::Sheet::new);
        if sheet.as_ref() != link.sheet.as_deref() {
            let sheet = sheet.map(Arc::new);
            let frame = sheet.clone().map_or_else(
                || Frame::Message(json!({"kind":"comp","open":false})),
                Frame::Sheet,
            );
            if out.try_send(frame).is_ok() {
                link.sheet = sheet;
                link.pulse = true;
            }
        }
        let sounding = studio
            .status
            .master
            .iter()
            .chain(studio.status.tracks.iter().flatten())
            .any(|v| *v > QUIET);
        let lively =
            studio.status.playing || sounding || !studio.held.is_empty() || studio.busy != 0;
        link.pulse |= lively || was_lively;
        if link.pulse
            && !opening
            && Instant::now() >= next
            && out
                .try_send(Frame::Message(snapshot::pulse(&studio)))
                .is_ok()
        {
            link.pulse = false;
            was_lively = lively;
            next = Instant::now() + PULSE;
        }
        while let Some(reply) = link.replies.pop_front() {
            if let Err(e) = out.try_send(Frame::Message(reply)) {
                if let mpsc::TrySendError::Full(Frame::Message(data)) = e {
                    link.replies.push_front(data);
                }
                break;
            }
        }
        let gone = output.is_finished();
        if gone && !closing {
            closing = true;
            leave(&mut studio);
        }
        let delivered = link.pending.is_empty() && link.replies.is_empty() && !link.pulse;
        if closing && studio.busy == 0 && !capturing(&studio) && (gone || delivered) {
            break;
        }
        let idle = if link.pulse || lively { PULSE } else { IDLE };
        thread::park_timeout(studio.next_poll().unwrap_or(idle).min(idle));
    }
    drop(out);
    output
        .join()
        .map_err(|_| anyhow::anyhow!("Blood feed stopped"))?
        .or_else(|error| match error.kind() {
            io::ErrorKind::BrokenPipe => Ok(()),
            _ => Err(error.into()),
        })
}
