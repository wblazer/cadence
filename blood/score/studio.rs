//! What a studio does with a linked score. Everything here runs on the control thread.
use super::{Link, Prefer};
use crate::studio::Studio;
use anyhow::{Context, Result, ensure};
use cadence_core::Author;
use std::{path::Path, time::Duration};

/// How often a linked score wants a look.
pub(crate) const POLL: Duration = Duration::from_millis(100);

impl Studio {
    fn score_ready(&self) -> Result<()> {
        ensure!(
            !self.launcher.active() && self.recording.is_none() && self.input.take.is_none(),
            "Finish the take or return to the timeline first"
        );
        ensure!(
            self.session.variation().is_none(),
            "Keep or discard the current take first"
        );
        Ok(())
    }

    pub(crate) fn open_score(&mut self, path: &Path) -> Result<()> {
        self.score_ready()?;
        let (link, song) = Link::open(path)?;
        self.replace(song, "Open score", Author::You, None)?;
        self.message(link.status().to_owned());
        self.score = Some(link);
        Ok(())
    }

    /// Writes the open song to a new score and follows it from here on.
    pub(crate) fn link_score(&mut self, path: &Path) -> Result<()> {
        self.score_ready()?;
        let song = self.session.original().clone();
        let link = Link::export(path, &song)?;
        self.session.mark_saved(song);
        self.message(link.status().to_owned());
        self.score = Some(link);
        Ok(())
    }

    pub(crate) fn resolve_score(&mut self, prefer: Prefer) -> Result<()> {
        self.score_ready()?;
        let mut link = self.score.take().context("No score is linked")?;
        let before = self.session.revision();
        let result = link.resolve(&mut self.session, prefer);
        self.score = Some(link);
        if self.session.revision() != before {
            self.changed();
        }
        self.message(result?);
        Ok(())
    }

    pub(crate) fn pump_score(&mut self) -> bool {
        let Some(mut link) = self.score.take() else {
            return false;
        };
        let busy = self.recording.is_some()
            || self.input.take.is_some()
            || self.launcher.active()
            || self.hand_editing();
        let before = self.session.revision();
        let note = link.poll(&mut self.session, busy);
        let changed = self.session.revision() != before;
        if changed {
            self.changed();
        }
        let told = note.is_some();
        if let Some(note) = note {
            if link.trouble() {
                self.error(note);
            } else {
                self.message(note);
            }
        }
        if !link.detached() {
            self.score = Some(link);
        }
        changed || told
    }
}
