use crate::{Edit, MAX_CLIPS, MAX_ID, MAX_NOTES, Project, ideas::Idea};
use anyhow::{Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod analysis;
mod play;
#[cfg(test)]
mod tests;

pub const PRESET: &str = "Linen Tines";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Feel {
    #[default]
    Hold,
    Pulse,
    Ripple,
}

impl Feel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hold => "Hold",
            Self::Pulse => "Pulse",
            Self::Ripple => "Ripple",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Chord {
    pub degree: u8,
    pub name: String,
    pub mood: &'static str,
    pub notes: [String; 3],
    pub pitches: [u8; 3],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Clip,
    Song,
    Blank,
}

#[derive(Clone, Debug, Serialize)]
pub struct Palette {
    pub clip: Option<u64>,
    pub start: f64,
    pub beats: f64,
    pub basis: Basis,
    pub suggested_key: Option<String>,
    pub key: String,
    pub root: u8,
    pub minor: bool,
    pub chords: [Chord; 7],
    pub suggested: Vec<u8>,
    pub feels: [Feel; 3],
}

pub fn palette(project: &Project, clip: Option<u64>, key: Option<&str>) -> Result<Palette> {
    let phrase = analysis::Phrase::read(project, clip)?;
    let guess = phrase.guess();
    let key = match key {
        Some(name) => analysis::Key::parse(name)?,
        None => guess.unwrap_or_else(|| analysis::Key::new(0, false)),
    };
    let chords = key.chords();
    Ok(Palette {
        clip,
        start: phrase.start,
        beats: phrase.beats,
        basis: phrase.basis,
        suggested_key: guess.map(|k| k.name()),
        key: key.name(),
        root: key.root,
        minor: key.minor,
        suggested: phrase.suggest(&chords, key.minor),
        chords,
        feels: [Feel::Hold, Feel::Pulse, Feel::Ripple],
    })
}

pub fn key_name(root: u8, minor: bool) -> String {
    analysis::Key::new(root % 12, minor).name()
}

pub fn instrument(project: &Project, next_id: u64) -> Result<(u64, Vec<Edit>)> {
    ensure!(
        project.master > 0.,
        "Raise the master gain to hear the chords"
    );
    keys_track(project, next_id, "Chords")
}

pub fn keys_track(project: &Project, next_id: u64, name: &str) -> Result<(u64, Vec<Edit>)> {
    let track = next_id.max(project.next_id());
    ensure!(track <= MAX_ID, "The song has run out of object IDs");
    let edits = vec![
        Edit::AddTrack {
            id: Some(track),
            name: Some(name.into()),
            instrument: None,
            color: Some(1),
        },
        Edit::Preset {
            track,
            name: PRESET.into(),
        },
        Edit::Track {
            track,
            name: None,
            color: None,
            gain: Some(0.64),
            pan: None,
            muted: None,
            solo: project.tracks.iter().any(|t| t.solo).then_some(true),
            reverb: Some(0.23),
            delay: Some(0.08),
        },
    ];
    Ok((track, edits))
}

pub fn plan(
    project: &Project,
    next_id: u64,
    clip: Option<u64>,
    key: Option<&str>,
    degrees: &[u8],
    feel: Feel,
) -> Result<Idea> {
    let palette = palette(project, clip, key)?;
    let notes = palette.notes(degrees, feel)?;
    let (track, mut edits) = instrument(project, next_id)?;
    let count = notes.len();
    ensure!(
        project.clip_count() < MAX_CLIPS && project.note_count() + count <= MAX_NOTES,
        "Chords needs room for a clip and {count} notes"
    );
    ensure!(
        track + 1 + count as u64 <= MAX_ID,
        "The song has run out of object IDs"
    );
    let names = degrees
        .iter()
        .map(|&d| palette.chords[d as usize - 1].name.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let start = palette.start;
    let beats = palette.beats;
    edits.push(Edit::AddClip {
        track,
        id: None,
        name: Some(names.clone()),
        start,
        length: beats,
        notes,
    });
    Ok(Idea {
        label: format!("Chords · {} · {}", names.replace("dim", "°"), feel.name()),
        summary: format!("{names} · {} · {count} notes on a new track", feel.name()),
        start,
        beats,
        edits,
    })
}
