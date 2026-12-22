use crate::{
    Clip, Edit, Instrument, MAX_BEATS, MAX_CLIPS, MAX_ID, MAX_NOTES, MAX_TRACKS, MIN_BEAT,
    NoteInput, Param, Project, Track,
};
use anyhow::{Context, Result, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod answer;
mod next;
mod start;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdeaKind {
    #[default]
    Start,
    Answer,
    Next,
}

impl IdeaKind {
    pub const ALL: &'static [Self] = &[Self::Start, Self::Answer, Self::Next];

    pub fn name(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Answer => "Answer",
            Self::Next => "Next",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Start => "Write a four-bar hook, chords, bass and drums in an empty song.",
            Self::Answer => "Add a reply to the selected clip on a new track.",
            Self::Next => "Turn the band’s part here into a new section.",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IdeaStyle {
    #[default]
    Pocket,
    Drive,
    Drift,
}

impl IdeaStyle {
    pub const ALL: &'static [Self] = &[Self::Pocket, Self::Drive, Self::Drift];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pocket => "Pocket",
            Self::Drive => "Drive",
            Self::Drift => "Drift",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Pocket => "Loose sixteenths, warm keys and a skipping bass.",
            Self::Drive => "Offbeat stabs and a straight dance pulse.",
            Self::Drift => "Longer notes, space and a half-time sway.",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Idea {
    pub label: String,
    pub summary: String,
    pub start: f64,
    pub beats: f64,
    pub edits: Vec<Edit>,
}

pub fn plan(
    project: &Project,
    next_id: u64,
    kind: IdeaKind,
    style: IdeaStyle,
    seed: u64,
    clip: Option<u64>,
) -> Result<Idea> {
    ensure!(project.master > 0., "Raise the master gain to hear a take.");
    let mut take = Take {
        project,
        next_id: next_id.max(project.next_id()),
        style,
        seed: seed ^ (seed >> 32),
        edits: Vec::new(),
    };
    let (span, description) = match kind {
        IdeaKind::Start => take.start()?,
        IdeaKind::Answer => take.answer(clip.context("Select a clip to answer")?)?,
        IdeaKind::Next => take.next(clip)?,
    };
    take.finish(kind, seed, span, description)
}

struct Take<'a> {
    project: &'a Project,
    next_id: u64,
    style: IdeaStyle,
    seed: u64,
    edits: Vec<Edit>,
}

#[derive(Clone, Copy)]
struct Span {
    start: f64,
    end: f64,
}

impl Span {
    fn clip(clip: &Clip) -> Self {
        Self {
            start: clip.start,
            end: clip.start + clip.length,
        }
    }

    fn beats(self) -> f64 {
        let beats = self.end - self.start;
        let grid = (beats * 4.).round() / 4.;
        if (grid - beats).abs() < 1e-8 {
            grid
        } else {
            beats
        }
    }

    fn label(self) -> String {
        if self.start % 4. == 0. && self.end % 4. == 0. {
            let first = self.start as usize / 4 + 1;
            let last = self.end as usize / 4;
            if first == last {
                format!("Bar {first}")
            } else {
                format!("Bars {first}–{last}")
            }
        } else {
            format!("Beat {:.2} + {:.2} beats", self.start, self.beats())
        }
    }

    fn events(self, track: &Track, only: Option<u64>) -> Vec<NoteInput> {
        let mut notes = Vec::new();
        for clip in &track.clips {
            if clip.muted
                || only.is_some_and(|id| clip.id != id)
                || clip.start >= self.end
                || clip.start + clip.length <= self.start
            {
                continue;
            }
            for note in &clip.notes {
                let at = clip.start + note.start;
                let start = at.max(self.start);
                let end = (at + note.length).min(self.end);
                if note.velocity > 0. && end - start >= MIN_BEAT {
                    notes.push(NoteInput {
                        id: 0,
                        start: start - self.start,
                        length: end - start,
                        pitch: note.pitch,
                        velocity: note.velocity,
                    });
                }
            }
        }
        notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(b.pitch.cmp(&a.pitch)));
        notes
    }

    fn audible(self, project: &Project, track: &Track) -> bool {
        !track.muted
            && (track.solo || !project.tracks.iter().any(|t| t.solo))
            && (track.value_at(Param::Gain, self.start) > 0.
                || track.value_at(Param::Gain, self.end) > 0.
                || track.automation.iter().any(|line| {
                    line.param == Param::Gain
                        && line
                            .points
                            .iter()
                            .any(|p| p.beat > self.start && p.beat < self.end && p.value > 0.)
                }))
    }
}

struct Sound {
    preset: &'static str,
    color: u8,
    gain: f32,
    pan: f32,
    reverb: f32,
    delay: f32,
}

impl Take<'_> {
    fn source(&self, clip: Option<u64>, answer: bool) -> Result<Span> {
        let full = if let Some(id) = clip {
            let (track, selected) = self
                .project
                .clip(id)
                .with_context(|| format!("No clip {id}"))?;
            let span = Span::clip(selected);
            if answer {
                ensure!(
                    selected.audio.is_none(),
                    "Choose a MIDI phrase to answer, not an audio clip"
                );
                ensure!(
                    !selected.muted && span.audible(self.project, track),
                    "Unmute the call and check solo and gain before answering"
                );
            }
            span
        } else {
            Span {
                start: self.project.loop_start,
                end: self.project.loop_end,
            }
        };
        ensure!(
            full.beats() >= 0.25,
            "Choose at least a sixteenth note (¼ beat)"
        );
        if full.beats() <= 32. {
            return Ok(full);
        }
        let (mut first, mut last) = (full.end, full.start);
        for track in &self.project.tracks {
            if full.audible(self.project, track) {
                for note in full.events(track, if answer { clip } else { None }) {
                    first = first.min(full.start + note.start);
                    last = last.max(full.start + note.start + note.length);
                }
            }
        }
        ensure!(last > first, "No audible notes here. Try another phrase.");
        let first_bar = ((first - full.start) / 4.).floor() * 4. + full.start;
        let after_last = ((last - full.start) / 4.).ceil() * 4. + full.start;
        let end = after_last.min(full.end);
        let start = first_bar.min(end - 0.25);
        Ok(if answer {
            Span {
                start,
                end: end.min(start + 32.),
            }
        } else {
            Span {
                start: start.max(end - 32.),
                end,
            }
        })
    }

    fn finish(self, kind: IdeaKind, seed: u64, span: Span, description: String) -> Result<Idea> {
        let (mut clips, mut notes) = (0, 0);
        for edit in &self.edits {
            match edit {
                Edit::AddClip { notes: events, .. } => {
                    clips += 1;
                    notes += events.len();
                }
                Edit::AddNotes { notes: events, .. } => notes += events.len(),
                _ => {}
            }
        }
        ensure!(notes != 0, "No audible notes here. Try another phrase.");
        ensure!(
            self.project.clip_count() + clips <= MAX_CLIPS
                && self.project.note_count() + notes <= MAX_NOTES,
            "Not enough room for {clips} clips and {notes} notes. Try a shorter phrase."
        );
        ensure!(
            self.next_id.saturating_add((clips + notes) as u64 - 1) <= MAX_ID,
            "The song has run out of object IDs"
        );
        let loop_change = self
            .edits
            .iter()
            .any(|edit| matches!(edit, Edit::Loop { .. }));
        let loop_note = if kind != IdeaKind::Start && loop_change {
            " · loop updated"
        } else {
            ""
        };
        Ok(Idea {
            label: format!("{} · {} · {}", kind.name(), self.style.name(), seed),
            summary: format!(
                "{description} · {notes} note{}{loop_note}",
                if notes == 1 { "" } else { "s" }
            ),
            start: span.start,
            beats: span.beats(),
            edits: self.edits,
        })
    }

    fn accent(&self) -> f32 {
        0.89 + ((self.seed % 10_000) * 3_819 % 10_000) as f32 * 0.00001
    }

    fn add_voice(&mut self, existing: Option<u64>, name: &str, sound: Sound) -> Result<u64> {
        let track = if let Some(id) = existing {
            id
        } else {
            let added = self
                .edits
                .iter()
                .filter(|e| matches!(e, Edit::AddTrack { .. }))
                .count();
            ensure!(
                self.project.tracks.len() + added < MAX_TRACKS,
                "This take needs more free tracks (limit {MAX_TRACKS})"
            );
            let id = self.next_id;
            self.next_id = id.saturating_add(1);
            self.edits.push(Edit::AddTrack {
                id: Some(id),
                name: Some(name.into()),
                instrument: None,
                color: Some(sound.color),
            });
            id
        };
        self.edits.push(Edit::Preset {
            track,
            name: sound.preset.into(),
        });
        self.edits.push(Edit::Track {
            track,
            name: existing.map(|_| name.into()),
            color: existing.map(|_| sound.color),
            muted: None,
            solo: self.project.tracks.iter().any(|t| t.solo).then_some(true),
            gain: Some(sound.gain),
            pan: Some(sound.pan),
            reverb: Some(sound.reverb),
            delay: Some(sound.delay),
        });
        Ok(track)
    }

    fn add_clip(&mut self, track: u64, span: Span, name: &str, mut notes: Vec<NoteInput>) {
        let swing_room = f64::from(self.project.swing) * 0.15;
        for note in &mut notes {
            note.start = note.start.min(span.beats() - swing_room - 0.04);
        }
        self.edits.push(Edit::AddClip {
            track,
            id: None,
            name: Some(name.into()),
            start: span.start,
            length: span.beats(),
            notes,
        });
    }

    fn set_loop(&mut self, mut span: Span) {
        if (span.end - self.project.length).abs() <= 1e-8 {
            span.end = self.project.length;
        }
        if self.project.looping
            && self.project.loop_start == span.start
            && self.project.loop_end == span.end
        {
            return;
        }
        self.edits.push(Edit::Loop {
            start: Some(span.start),
            end: Some(span.end),
            enabled: Some(true),
        });
    }
}
