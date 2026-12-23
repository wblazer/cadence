use crate::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(default)]
    pub if_revision: Option<u64>,
    pub command: Command,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    pub revision: u64,
    pub data: serde_json::Value,
    pub error: Option<String>,
}

impl Response {
    pub fn success(revision: u64, data: serde_json::Value) -> Self {
        Self {
            ok: true,
            revision,
            data,
            error: None,
        }
    }

    pub fn failure(revision: u64, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            revision,
            data: serde_json::Value::Null,
            error: Some(error.into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Panel {
    #[default]
    Notes,
    Sound,
    Mix,
    Automation,
    History,
    Grid,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    A,
    #[default]
    B,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    Wav,
    Flac,
    Midi,
    Stems,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Midi => "mid",
            Self::Stems => "zip",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Status,
    Tracks {
        offset: Option<usize>,
        limit: Option<usize>,
    },
    Project,
    Launcher {
        offset: Option<usize>,
        limit: Option<usize>,
    },
    Launch {
        generation: u64,
        action: LaunchAction,
    },
    Conductor {
        beat: Option<f64>,
        seconds: Option<f64>,
        sample: Option<u64>,
        sample_rate: Option<u32>,
        bar: Option<usize>,
        offset: Option<usize>,
        limit: Option<usize>,
    },
    Track {
        track: u64,
    },
    Clip {
        clip: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    Takes {
        clip: u64,
        offset: Option<usize>,
        limit: Option<usize>,
    },
    Library,
    Plugins {
        id: Option<String>,
        offset: Option<usize>,
        limit: Option<usize>,
    },
    PrintPlugins {
        track: u64,
    },
    PrintTrack {
        track: u64,
    },
    CancelPrint {
        job: u64,
    },
    ReturnToSource {
        track: u64,
        source: u64,
    },
    Extensions {
        #[serde(default)]
        refresh: bool,
    },
    Extension {
        id: String,
    },
    CheckExtension {
        source: String,
        #[serde(default)]
        params: std::collections::BTreeMap<String, f64>,
        #[serde(default)]
        seed: u32,
    },
    RunExtension {
        id: String,
        generation: u64,
        clip: u64,
        notes: Vec<u64>,
        #[serde(default)]
        params: std::collections::BTreeMap<String, f64>,
        #[serde(default)]
        seed: u32,
    },
    Files,
    Listen {
        start: Option<f64>,
        beats: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        side: Option<Side>,
        #[serde(default)]
        audio: bool,
    },
    History,
    Variation {
        #[serde(skip_serializing_if = "Option::is_none")]
        clip: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    Phrases {
        phrase: Option<u64>,
        clip: Option<u64>,
        start: Option<f64>,
        beats: Option<f64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        clips: Vec<u64>,
    },
    Phrase {
        action: phrase::PhraseAction,
    },
    Sketch {
        cells: String,
        start: f64,
        repeats: Option<u8>,
    },
    New {
        name: Option<String>,
    },
    Song {
        name: String,
    },
    Open {
        name: String,
    },
    Recover {
        slot: u8,
    },
    Save {
        name: Option<String>,
        #[serde(default)]
        overwrite: bool,
    },
    SavePatch {
        track: u64,
        name: String,
        #[serde(default)]
        overwrite: bool,
    },
    RecallPatch {
        track: u64,
        name: String,
        #[serde(default)]
        propose: bool,
    },
    Export {
        name: Option<String>,
        #[serde(default)]
        format: Format,
        sample_rate: Option<u32>,
        #[serde(default)]
        range: ExportRange,
        if_side: Option<Side>,
        start: Option<f64>,
        end: Option<f64>,
        tail: Option<ExportTail>,
        max_zip_bytes: Option<u64>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        overwrite: bool,
    },
    Import {
        name: String,
        track: Option<u64>,
        beat: Option<f64>,
        #[serde(default)]
        sampler: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        alongside: Vec<String>,
    },
    Edit {
        label: Option<String>,
        edits: Vec<Edit>,
    },
    Propose {
        label: String,
        edits: Vec<Edit>,
    },
    Idea {
        kind: ideas::IdeaKind,
        #[serde(default)]
        style: ideas::IdeaStyle,
        #[serde(default)]
        seed: u64,
        clip: Option<u64>,
    },
    ChordPalette {
        clip: Option<u64>,
        key: Option<String>,
    },
    FormChart {
        bars: Option<u16>,
    },
    Form {
        order: Vec<form::Block>,
    },
    Chords {
        clip: Option<u64>,
        key: Option<String>,
        degrees: Vec<u8>,
        #[serde(default)]
        feel: harmony::Feel,
    },
    Melody {
        clip: Option<u64>,
        #[serde(default)]
        snap: bool,
    },
    Stretch(crate::StretchRequest),
    CancelStretch {
        job: u64,
    },
    Compare {
        side: Side,
    },
    Cue {
        enabled: bool,
    },
    Keep,
    Discard,
    SelectClips {
        clips: Vec<u64>,
        anchor: Option<u64>,
    },
    Select {
        track: Option<u64>,
        clip: Option<u64>,
        notes: Option<Vec<u64>>,
        panel: Option<Panel>,
        grid_fx: Option<bool>,
    },
    View {
        start: Option<f64>,
        beats: Option<f64>,
        track_offset: Option<usize>,
        follow: Option<bool>,
        grid: Option<f64>,
        record_snap: Option<bool>,
        param: Option<Param>,
        octave: Option<i8>,
    },
    Play,
    Pause,
    Stop,
    Seek {
        beat: f64,
    },
    Preview {
        track: u64,
        pitch: u8,
        velocity: Option<f32>,
        seconds: Option<f32>,
    },
    NoteOn {
        track: u64,
        pitch: u8,
        velocity: Option<f32>,
    },
    NoteOff {
        track: u64,
        pitch: u8,
    },
    Record {
        enabled: bool,
    },
    Panic,
    Undo,
    Redo,
}

impl Command {
    pub fn requires_revision(&self) -> bool {
        matches!(
            self,
            Self::New { .. }
                | Self::Phrase { .. }
                | Self::Sketch { .. }
                | Self::Song { .. }
                | Self::Open { .. }
                | Self::Recover { .. }
                | Self::Import { .. }
                | Self::PrintPlugins { .. }
                | Self::PrintTrack { .. }
                | Self::CancelPrint { .. }
                | Self::ReturnToSource { .. }
                | Self::RecallPatch { .. }
                | Self::SavePatch {
                    overwrite: true,
                    ..
                }
                | Self::Edit { .. }
                | Self::Propose { .. }
                | Self::RunExtension { .. }
                | Self::Launch { .. }
                | Self::Idea { .. }
                | Self::Chords { .. }
                | Self::Form { .. }
                | Self::Melody { .. }
                | Self::Stretch(_)
                | Self::CancelStretch { .. }
                | Self::Cue { .. }
                | Self::Keep
                | Self::Discard
                | Self::Undo
                | Self::Redo
                | Self::Record { .. }
                | Self::Save {
                    overwrite: true,
                    ..
                }
                | Self::Export {
                    overwrite: true,
                    ..
                }
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PatchUpdate {
    pub instrument: Option<Instrument>,
    pub graph: Option<cadence_grid::Graph>,
    pub clear_graph: Option<bool>,
    pub fx_graph: Option<cadence_grid::Graph>,
    pub clear_fx_graph: Option<bool>,
    pub fx_wet: Option<f32>,
    pub layer: Option<Instrument>,
    pub clear_layer: Option<bool>,
    pub layer_mix: Option<f32>,
    pub layer_semitones: Option<i8>,
    pub wave_a: Option<Wave>,
    pub wave_b: Option<Wave>,
    pub detune: Option<f32>,
    pub interval: Option<i8>,
    pub morph: Option<f32>,
    pub fm: Option<f32>,
    pub tone: Option<f32>,
    pub resonance: Option<f32>,
    pub motion: Option<f32>,
    pub width: Option<f32>,
    pub attack: Option<f32>,
    pub decay: Option<f32>,
    pub sustain: Option<f32>,
    pub release: Option<f32>,
    pub lfo_rate: Option<f32>,
    pub mods: Option<Vec<Modulation>>,
    pub sample_source: Option<u64>,
    pub sample_start: Option<f32>,
    pub sample_end: Option<f32>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NoteInput {
    #[serde(default)]
    pub id: u64,
    pub start: f64,
    pub length: f64,
    pub pitch: u8,
    #[serde(default = "normal_velocity")]
    pub velocity: f32,
}

fn normal_velocity() -> f32 {
    0.8
}

impl From<Note> for NoteInput {
    fn from(n: Note) -> Self {
        Self {
            id: n.id,
            start: n.start,
            length: n.length,
            pitch: n.pitch,
            velocity: n.velocity,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioUpdate {
    #[serde(skip)]
    pub print_end: Option<u32>,
    #[serde(skip)]
    pub original: Option<crate::StretchSource>,
    pub source: Option<u64>,
    pub offset: Option<f64>,
    pub speed: Option<f64>,
    pub gain: Option<f32>,
    pub reverse: Option<bool>,
    pub fade_in: Option<f64>,
    pub fade_out: Option<f64>,
    pub fade_in_range: Option<[f64; 2]>,
    pub fade_out_range: Option<[f64; 2]>,
}

impl AudioUpdate {
    pub fn from_region(region: AudioRegion) -> Self {
        Self {
            original: region.original,
            print_end: region.print_end,
            source: Some(region.source),
            offset: Some(region.offset),
            speed: Some(region.speed),
            gain: Some(region.gain),
            reverse: Some(region.reverse),
            fade_in: Some(region.fade_in),
            fade_out: Some(region.fade_out),
            fade_in_range: Some(region.fade_in_range),
            fade_out_range: Some(region.fade_out_range),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Tempo {
        bpm: f64,
    },
    TempoPoint {
        beat: f64,
        bpm: f64,
        ramp: Option<bool>,
        from: Option<f64>,
    },
    RemoveTempo {
        beat: f64,
    },
    Meter {
        beat: f64,
        numerator: u8,
        denominator: u8,
        from: Option<f64>,
    },
    RemoveMeter {
        beat: f64,
    },
    TimeMap {
        bpm: f64,
        map: Conductor,
    },
    Rename {
        name: String,
    },
    Length {
        beats: f64,
    },
    Loop {
        start: Option<f64>,
        end: Option<f64>,
        enabled: Option<bool>,
    },
    Swing {
        amount: f32,
    },
    Metronome {
        enabled: bool,
    },
    Master {
        gain: f32,
    },
    AddTrack {
        id: Option<u64>,
        name: Option<String>,
        instrument: Option<Instrument>,
        color: Option<u8>,
    },
    RemoveTrack {
        track: u64,
    },
    AddBus {
        id: Option<u64>,
        name: Option<String>,
        tracks: Vec<u64>,
        return_fx: Option<EffectKind>,
    },
    Output {
        track: u64,
        target: Option<u64>,
    },
    Send {
        track: u64,
        target: u64,
        db: Option<f32>,
        #[serde(default)]
        pre: bool,
    },
    Duck {
        track: u64,
        sidechain: Option<crate::Ducker>,
    },
    DuplicateTrack {
        track: u64,
        id: Option<u64>,
    },
    MoveTrack {
        track: u64,
        index: usize,
    },
    Track {
        track: u64,
        name: Option<String>,
        color: Option<u8>,
        muted: Option<bool>,
        solo: Option<bool>,
        gain: Option<f32>,
        pan: Option<f32>,
        reverb: Option<f32>,
        delay: Option<f32>,
    },
    Patch {
        track: u64,
        patch: PatchUpdate,
    },
    Preset {
        track: u64,
        name: String,
    },
    Inserts {
        track: Option<u64>,
        effects: Vec<Effect>,
    },
    PluginRack {
        track: u64,
        plugins: Vec<Plugin>,
    },
    Automate {
        track: u64,
        param: Param,
        points: Vec<Point>,
    },
    MidiRoute {
        channel: Option<u8>,
        track: Option<u64>,
        clip: Option<u64>,
    },
    MidiLearn {
        channel: u8,
        cc: u8,
        track: Option<u64>,
        param: Option<Param>,
    },
    Performance {
        clip: u64,
        points: Vec<crate::PerformancePoint>,
    },
    PerformanceRange {
        clip: u64,
        controller: crate::Controller,
        start: f64,
        end: f64,
        points: Vec<Point>,
    },
    AddClip {
        track: u64,
        id: Option<u64>,
        name: Option<String>,
        start: f64,
        length: f64,
        #[serde(default)]
        notes: Vec<NoteInput>,
    },
    Comp {
        clip: u64,
        action: CompAction,
    },
    Arrange {
        clips: Vec<u64>,
        action: ClipAction,
    },
    LaunchTake {
        runs: Vec<LaunchRun>,
        end: f64,
    },
    RemoveClip {
        clip: u64,
    },
    DuplicateClip {
        clip: u64,
        id: Option<u64>,
        start: Option<f64>,
        track: Option<u64>,
    },
    Clip {
        clip: u64,
        track: Option<u64>,
        name: Option<String>,
        start: Option<f64>,
        length: Option<f64>,
        muted: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        audio: Option<AudioUpdate>,
    },
    Split {
        clip: u64,
        beat: f64,
        id: Option<u64>,
    },
    AddNotes {
        clip: u64,
        notes: Vec<NoteInput>,
    },
    ReplaceNotes {
        clip: u64,
        notes: Vec<NoteInput>,
    },
    RemoveNotes {
        clip: u64,
        notes: Vec<u64>,
    },
    Note {
        clip: u64,
        note: u64,
        start: Option<f64>,
        length: Option<f64>,
        pitch: Option<u8>,
        velocity: Option<f32>,
    },
    Transpose {
        clip: u64,
        notes: Option<Vec<u64>>,
        semitones: i16,
    },
    Quantize {
        clip: u64,
        notes: Option<Vec<u64>>,
        grid: f64,
        strength: Option<f64>,
    },
    Humanize {
        clip: u64,
        notes: Option<Vec<u64>>,
        timing: f64,
        velocity: f32,
        seed: Option<u64>,
    },
    Reverse {
        clip: u64,
        notes: Option<Vec<u64>>,
    },
    Velocity {
        clip: u64,
        notes: Option<Vec<u64>>,
        velocity: f32,
    },
}
