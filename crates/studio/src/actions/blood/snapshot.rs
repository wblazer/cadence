use super::{MAX_FRAME, Studio, notice};
use cadence_core::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::{io, path::PathBuf, sync::Arc};

struct Packet(Vec<u8>);

impl io::Write for Packet {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > MAX_FRAME - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn encode(value: &impl Serialize) -> serde_json::Result<Vec<u8>> {
    let mut packet = Packet(Vec::new());
    serde_json::to_writer(&mut packet, value)?;
    Ok(packet.0)
}

#[derive(PartialEq)]
struct Score {
    path: PathBuf,
    status: String,
    trouble: bool,
    conflict: bool,
}

#[derive(PartialEq)]
pub(super) struct Stamp {
    generation: u64,
    dirty: bool,
    path: PathBuf,
    score: Option<Score>,
    side: Option<Side>,
}

impl Stamp {
    pub fn new(studio: &Studio) -> Self {
        Self {
            generation: studio.session.revision(),
            dirty: studio.dirty(),
            path: studio
                .saved
                .as_ref()
                .map(|file| file.path.clone())
                .unwrap_or_default(),
            score: studio.score.as_ref().map(|link| Score {
                path: link.path().into(),
                status: link.status().into(),
                trouble: link.trouble(),
                conflict: link.conflict(),
            }),
            side: studio.session.variation().map(|v| v.side),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Full,
    Quiet,
    Selected,
}

pub(super) struct Snapshot {
    p: Arc<Project>,
    stamp: Stamp,
    socket: String,
    engine: String,
    projects: String,
    clip: Option<u64>,
    next_id: u64,
    proposal: String,
    undo: String,
    redo: String,
}

#[derive(Serialize)]
struct Song<'a> {
    kind: &'static str,
    generation: u64,
    next_id: u64,
    name: &'a str,
    path: &'a str,
    socket: &'a str,
    engine: &'a str,
    projects: &'a str,
    partial: &'static str,
    score_path: &'a str,
    score_status: &'a str,
    score_trouble: bool,
    score_conflict: bool,
    side: &'a str,
    proposal: &'a str,
    undo: &'a str,
    redo: &'a str,
    dirty: bool,
    bpm: f64,
    length: f64,
    loop_start: f64,
    loop_end: f64,
    looping: bool,
    metronome: bool,
    swing: f32,
    master: f32,
    inserts: &'a [Effect],
    tempos: &'a [TempoPoint],
    meters: &'a [MeterPoint],
    track_count: usize,
    tracks: Vec<Row<'a>>,
}

#[derive(Serialize)]
struct Row<'a> {
    id: u64,
    name: &'a str,
    voice: &'a str,
    color: u8,
    instrument: Instrument,
    muted: bool,
    solo: bool,
    gain: f32,
    pan: f32,
    reverb: f32,
    delay: f32,
    patch: Patch,
    sample: Option<Source>,
    routing: &'a Routing,
    automation: &'a [Automation],
    inserts: &'a [Effect],
    plugins: &'a [Plugin],
    print_source: Option<u64>,
    clips: Vec<Part<'a>>,
}

#[derive(Serialize)]
struct Source {
    name: String,
    seconds: f64,
    peaks: Vec<f32>,
}

#[derive(Serialize)]
struct Part<'a> {
    id: u64,
    name: &'a str,
    start: f64,
    length: f64,
    muted: bool,
    audio: bool,
    region: Option<AudioRegion>,
    peaks: Vec<f32>,
    note_count: usize,
    performance: &'a [PerformancePoint],
    notes: &'a [Note],
}

impl Snapshot {
    pub fn new(studio: &Studio) -> Self {
        let session = &studio.session;
        let label = |entry: &Entry| entry.label.clone();
        Self {
            p: session.project().clone(),
            stamp: Stamp::new(studio),
            clip: studio.selection.clip,
            engine: std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            projects: crate::storage::home()
                .join("projects")
                .to_string_lossy()
                .into_owned(),
            next_id: session.next_id(),
            proposal: session
                .variation()
                .map(|v| label(&v.entry))
                .unwrap_or_default(),
            undo: session.undoable().map(label).unwrap_or_default(),
            redo: session.redoable().map(label).unwrap_or_default(),
            socket: studio
                .services
                .as_ref()
                .and_then(|s| s.server.as_ref())
                .and_then(|s| s.address())
                .and_then(|path| path.to_str())
                .unwrap_or("")
                .to_owned(),
        }
    }

    fn row<'a>(&'a self, track: &'a Track, detail: Detail) -> Row<'a> {
        let clips = track
            .clips
            .iter()
            .map(|clip| Part {
                id: clip.id,
                name: &clip.name,
                start: clip.start,
                length: clip.length,
                muted: clip.muted,
                audio: clip.audio.is_some(),
                region: clip.audio,
                peaks: if detail == Detail::Full {
                    crate::ui::audio::peak_strip(&self.p, clip, 128)
                } else {
                    vec![]
                },
                note_count: clip.notes.len(),
                performance: if detail != Detail::Selected || Some(clip.id) == self.clip {
                    &clip.performance
                } else {
                    &[]
                },
                notes: if detail != Detail::Selected || Some(clip.id) == self.clip {
                    &clip.notes
                } else {
                    &[]
                },
            })
            .collect();
        Row {
            id: track.id,
            name: &track.name,
            voice: crate::ui::voice_name(track),
            color: track.color,
            instrument: track.patch.instrument,
            muted: track.muted,
            solo: track.solo,
            gain: track.gain,
            pan: track.pan,
            reverb: track.reverb,
            delay: track.delay,
            patch: Patch {
                sample: None,
                ..track.patch.clone()
            },
            sample: self
                .p
                .sampler(track)
                .filter(|_| track.plays_samples())
                .map(|sample| Source {
                    name: sample.name.clone(),
                    seconds: sample.seconds(),
                    peaks: if detail == Detail::Full {
                        crate::ui::audio::sample_strip(sample, 128)
                    } else {
                        vec![]
                    },
                }),
            routing: &track.routing,
            automation: &track.automation,
            inserts: &track.inserts,
            plugins: &track.plugins,
            print_source: track.print_source,
            clips,
        }
    }

    fn song(&self, detail: Detail) -> serde_json::Result<Vec<u8>> {
        let p = &self.p;
        let stamp = self.stamp.generation;
        let score = self.stamp.score.as_ref();
        let song = Song {
            kind: "snapshot",
            generation: stamp,
            next_id: self.next_id.max(p.next_id()),
            name: &p.name,
            path: self.stamp.path.to_str().unwrap_or(""),
            socket: &self.socket,
            engine: &self.engine,
            projects: &self.projects,
            partial: match detail {
                Detail::Full => "",
                Detail::Quiet => "peaks",
                Detail::Selected => "notes",
            },
            score_path: score.and_then(|s| s.path.to_str()).unwrap_or(""),
            score_status: score.map_or("", |s| &s.status),
            score_trouble: score.is_some_and(|s| s.trouble),
            score_conflict: score.is_some_and(|s| s.conflict),
            side: match self.stamp.side {
                Some(Side::A) => "a",
                Some(Side::B) => "b",
                None => "",
            },
            proposal: &self.proposal,
            undo: &self.undo,
            redo: &self.redo,
            dirty: self.stamp.dirty,
            bpm: p.bpm,
            length: p.length,
            loop_start: p.loop_start,
            loop_end: p.loop_end,
            looping: p.looping,
            metronome: p.metronome,
            swing: p.swing,
            master: p.master,
            inserts: &p.inserts,
            tempos: p.conductor.tempos(),
            meters: p.conductor.meters(),
            track_count: p.tracks.len(),
            tracks: p.tracks.iter().map(|t| self.row(t, detail)).collect(),
        };
        encode(&song)
    }

    pub fn encode(self) -> (Vec<u8>, bool) {
        for detail in [Detail::Full, Detail::Quiet, Detail::Selected] {
            if let Ok(bytes) = self.song(detail) {
                return (bytes, detail == Detail::Selected);
            }
        }
        let text = "This song is too large to show here · It still plays and saves";
        let error = notice(0, self.stamp.generation, false, text);
        (serde_json::to_vec(&error).unwrap(), true)
    }
}

pub(super) fn pulse(studio: &Studio) -> Value {
    let s = &studio.status;
    let beat = studio.song_beat();
    let p = studio.timeline();
    let peaks: Vec<_> = s.tracks.iter().map(|v| v[0].max(v[1])).collect();
    let stereo: Vec<_> = s.tracks.iter().flatten().collect();
    let duck = studio.selection.track.and_then(|id| {
        let index = p.tracks.iter().position(|t| t.id == id)?;
        p.tracks[index].routing.duck?;
        Some(studio.engine.as_ref()?.duck_reduction_db(index))
    });
    let revision = studio.session.revision();
    let stretch = studio.stretch.status(revision);
    let (task, state) = if studio.printing.active() {
        ("print", studio.printing.status(revision))
    } else if studio.stretch.active() {
        ("stretch", &stretch)
    } else {
        ("", &Value::Null)
    };
    let take = studio
        .input
        .take
        .as_ref()
        .filter(|_| studio.input.editor.is_none())
        .map(|take| {
            json!({
                "phase":take.phase,"beat":take.beat,"peak":take.peak,"hearing":take.audition,
                "seconds":take.audio.as_ref().map_or_else(
                    || take.levels.map_or(0., |l| l.seconds), |s| s.seconds()),
                "peaks":take.audio.as_ref().filter(|_| take.phase == crate::capture::Phase::Review)
                    .map(|s| crate::ui::audio::sample_strip(s, 96)),
            })
        });
    let notes = studio
        .recording
        .as_ref()
        .map_or(&[][..], |r| &r.notes[r.notes.len().saturating_sub(256)..]);
    json!({
        "task":task,"task_id":state["job"].as_u64().unwrap_or(0),
        "percent":state["percent"].as_f64().unwrap_or(0.),
        "take":take,"comp":super::comp::pulse(studio),"note_clip":studio.recording.as_ref().map_or(0, |r| r.clip),"note_take":notes,
        "panel":studio.selection.panel,"view_serial":studio.directed,
        "view":(studio.directed != 0).then(|| studio.view_state()),
        "duck":duck.unwrap_or(0.),"preview":studio.preview.is_some(),
        "kind":"pulse","generation":studio.session.revision(),"beat":beat,"playing":s.playing,
        "recording":studio.recording.is_some(),"bpm":p.bpm_at(beat),"seconds":p.seconds_at(beat),
        "position":p.stamp(beat),"track":studio.selection.track.unwrap_or(0),"clip":studio.selection.clip.unwrap_or(0),
        "notes":&studio.selection.notes[..studio.selection.notes.len().min(4096)],
        "left":s.master[0],"right":s.master[1],"peaks":peaks,"stereo":stereo,
        "output":studio.audio_state()["output"]["state"],
        "problem":studio.audio.output_problem.as_deref().filter(|_| studio.missing_output()).unwrap_or(""),
        "device":s.device.as_deref().unwrap_or(""),"silent":studio.silent,"sample_rate":s.sample_rate,
        "xruns":studio.engine.as_ref().map_or(0, |e|e.xruns()),"busy":studio.busy,
    })
}
