use super::Studio;
use anyhow::{Result, ensure};
use cadence_core::{Author, Session, phrase::PhraseAction, review};
use serde_json::{Value, json};

pub fn read(
    session: &Session,
    phrase: Option<u64>,
    clip: Option<u64>,
    start: Option<f64>,
    beats: Option<f64>,
    clips: &[u64],
) -> Result<Value> {
    if let Some(clip) = clip {
        ensure!(
            phrase.is_none(),
            "Choose a linked phrase or a clip, not both"
        );
        return Ok(json!({"found":session.find_phrase(clip, start, beats, clips)?}));
    }
    ensure!(
        start.is_none() && beats.is_none() && clips.is_empty(),
        "Pass a clip to look for repeats"
    );
    let view = session.phrases(phrase);
    ensure!(
        phrase.is_none_or(|id| view.phrases.iter().any(|p| p.phrase == id)),
        "No linked phrase {}",
        phrase.unwrap_or_default()
    );
    Ok(json!(view))
}

impl Studio {
    pub(super) fn phrase(&mut self, action: PhraseAction, author: Author) -> Result<Value> {
        let who = if author == Author::Agent {
            "Agent · "
        } else {
            ""
        };
        let changed = match action {
            PhraseAction::Link {
                clip,
                start,
                beats,
                clips,
                name,
            } => {
                let id = self
                    .session
                    .link_phrase(clip, start, beats, &clips, name, author)?;
                let data = read(&self.session, Some(id), None, None, None, &[])?;
                let count = data["phrases"][0]["repeats"].as_array().map_or(0, Vec::len);
                self.message(format!("{who}Linked {count} repeats"));
                return Ok(data);
            }
            PhraseAction::Unlink { phrase } => {
                self.session.unlink_phrase(phrase, author)?;
                self.message(format!("{who}Unlinked · The notes stay as they are"));
                return Ok(json!({"unlinked":phrase}));
            }
            PhraseAction::Copy {
                clip,
                start,
                beats,
                copies,
                name,
            } => self
                .session
                .copy_phrase(clip, start, beats, copies, name, author)?,
            PhraseAction::Carry {
                phrase,
                repeat,
                only,
            } => self
                .session
                .carry_phrase(phrase, repeat, only.as_deref(), author)?,
            PhraseAction::Pitch {
                phrase,
                note,
                pitch,
            } => self.session.pitch_phrase(phrase, note, pitch, author)?,
        };
        let Some(take) = self.session.variation() else {
            self.message(format!("{who}Every repeat already matches"));
            return Ok(json!({"staged":false,"repeats":0}));
        };
        let created = take.change.created.clone();
        let label = take.entry.label.clone();
        self.prepare_comparison(None);
        self.normalize_selection();
        self.update_engine();
        let pending = self.session.phrases(None).pending;
        let review = self
            .session
            .review(Default::default())?
            .map(review::Review::brief);
        Ok(json!({
            "staged":true,"label":label,"side":"b","repeats":changed,"created":created,
            "kept":pending.as_ref().map(|p| &p.kept),"lines":pending.as_ref().map(|p| &p.lines),
            "cue":self.cue.as_ref().map(|c| c.state()),"review":review,
        }))
    }
}
