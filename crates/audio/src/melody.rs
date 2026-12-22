use anyhow::{Context, Result, ensure};
use cadence_core::{Edit, MAX_CLIPS, MAX_ID, MAX_NOTES, MIN_BEAT, NoteInput, Project, ideas::Idea};
use serde_json::{Value, json};

mod phrase;
mod pitch;
#[cfg(test)]
mod tests;

const PRESET: &str = "Sugar Reed";
const MAX_SECONDS: f64 = 30.;

#[derive(Debug)]
pub struct Melody {
    pub idea: Idea,
    pub analysis: Value,
}

pub fn plan(project: &Project, next_id: u64, clip: u64, snap: bool) -> Result<Melody> {
    let (source, c) = project.clip(clip).context("Select an audio clip first")?;
    let region = c
        .audio
        .context("Choose an audio clip with one tune, not a note clip")?;
    let sample = project
        .sample(region.source)
        .context("Missing audio source")?;
    let start = c.start;
    let beats = c.length;
    let seconds = project.duration(start, beats);
    ensure!(
        seconds >= 0.1 - 1e-8,
        "Choose a longer phrase (at least 100 ms)"
    );
    ensure!(
        seconds <= MAX_SECONDS + 1e-8,
        "Split or trim this clip to a phrase of {MAX_SECONDS} seconds or less"
    );
    ensure!(
        project.master > 0.,
        "Raise the master gain to hear the melody"
    );
    ensure!(
        project.clip_count() < MAX_CLIPS,
        "Melody needs room for one more clip"
    );

    let signal = pitch::analyze(sample, region, seconds)?;
    let phrase = phrase::trace(signal)?;
    let count = phrase.notes.len();
    let track = next_id.max(project.next_id());
    ensure!(
        track <= MAX_ID - 1 - count as u64,
        "The song has run out of object IDs"
    );
    ensure!(
        project.note_count() + count <= MAX_NOTES,
        "Melody needs room for {count} notes"
    );
    let mut notes = phrase.notes;
    align(&mut notes, start, beats, project, snap)?;

    let pitches: Vec<_> = notes.iter().map(|n| n.pitch).collect();
    let solo = project.tracks.iter().any(|t| t.solo);
    let mut warnings = Vec::new();
    if !phrase.uncertain.is_empty() {
        warnings.push("Check the less certain notes by ear.");
    }
    if phrase.coverage < 0.75 {
        warnings.push("Some of the sound had no clear pitch and was skipped.");
    }
    if c.muted || !project.audible_parts().any(|t| t.id == source.id) {
        warnings.push("The source is silent in A. The new instrument plays in B.");
    }
    if project.swing > 0. {
        warnings.push("Song swing can delay notes; audio plays straight.");
    }
    let analysis = json!({
        "source_clip": clip, "start": start, "beats": beats, "seconds": seconds,
        "notes": count, "pitches": pitches, "confidence": phrase.confidence,
        "uncertain": phrase.uncertain, "voiced_seconds": phrase.voiced_seconds.min(seconds),
        "snap": snap, "preset": PRESET, "swing": project.swing,
        "warning": (!warnings.is_empty()).then(|| warnings.join(" ")),
        "region": region, "sample_rate": sample.sample_rate, "before_track_fx": true
    });
    let edits = vec![
        Edit::Clip {
            clip,
            track: None,
            name: None,
            start: None,
            length: None,
            muted: Some(true),
            audio: None,
        },
        Edit::AddTrack {
            id: Some(track),
            name: Some(format!("Melody · {PRESET}")),
            instrument: None,
            color: Some(8),
        },
        Edit::Preset {
            track,
            name: PRESET.into(),
        },
        Edit::Track {
            track,
            name: None,
            color: None,
            gain: Some(1.04),
            pan: Some(-0.1),
            muted: None,
            solo: solo.then_some(true),
            reverb: Some(0.19),
            delay: Some(0.08),
        },
        Edit::AddClip {
            track,
            id: None,
            name: Some(format!(
                "{} · Melody",
                c.name.chars().take(55).collect::<String>()
            )),
            start,
            length: beats,
            notes,
        },
    ];
    let plural = if count == 1 { "" } else { "s" };
    let mut summary = format!("{count} note{plural} on {PRESET}");
    if !phrase.uncertain.is_empty() {
        summary.push_str(&format!(" · Check {} by ear", phrase.uncertain.len()));
    } else if phrase.coverage < 0.75 {
        summary.push_str(" · Some sound skipped");
    }
    Ok(Melody {
        analysis,
        idea: Idea {
            label: format!("Melody · {PRESET}"),
            summary,
            start,
            beats,
            edits,
        },
    })
}

fn align(
    notes: &mut [NoteInput],
    start: f64,
    beats: f64,
    project: &Project,
    snap: bool,
) -> Result<()> {
    let mut until = beats;
    let mut next_sound = beats;
    for n in notes.iter_mut().rev() {
        let at = project.beat_span(start, n.start);
        let grid = (4. * (start + at)).round() * 0.25 - start;
        let shift = if snap {
            ((grid - at) * 0.55).clamp(
                project.beat_span(start + at, -0.025),
                project.beat_span(start + at, 0.025),
            )
        } else {
            0.
        };
        n.start = (at + shift).max(0.);
        let phase = 4. * (start + n.start);
        let swing = if phase.round() as i64 & 1 == 1 && (phase - phase.round()).abs() < 0.25 {
            f64::from(project.swing) * 0.15
        } else {
            0.
        };
        let sound = n.start + swing;
        n.length = project
            .beat_span(start + n.start, n.length)
            .min(until - n.start)
            .min(next_sound - sound);
        ensure!(
            n.length >= MIN_BEAT.max(project.beat_span(start + n.start, 0.025)),
            "Lower Swing so every note can play in this phrase"
        );
        until = n.start;
        next_sound = sound;
    }
    Ok(())
}
