use crate::*;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    You,
    Agent,
}

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub label: String,
    pub author: Author,
    pub tracks: Vec<u64>,
    pub notes_delta: i64,
    pub clips_delta: i64,
    pub revision: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub switches_song: bool,
}

impl Entry {
    fn new(
        old: &Project,
        new: &Project,
        label: &str,
        author: Author,
        revision: u64,
    ) -> Result<Self> {
        check_name(label)?;
        let mut unmatched: HashMap<_, _> = old.tracks.iter().map(|t| (t.id, t)).collect();
        let mut tracks: Vec<_> = new
            .tracks
            .iter()
            .filter(|t| unmatched.remove(&t.id) != Some(*t))
            .map(|t| t.id)
            .collect();
        tracks.extend(
            old.tracks
                .iter()
                .filter(|t| unmatched.contains_key(&t.id))
                .map(|t| t.id),
        );
        Ok(Self {
            label: label.into(),
            author,
            tracks,
            revision,
            switches_song: false,
            notes_delta: new.note_count() as i64 - old.note_count() as i64,
            clips_delta: new.clip_count() as i64 - old.clip_count() as i64,
        })
    }
}

struct Checkpoint {
    document: Arc<Project>,
    entry: Entry,
    score_bytes: usize,
}

pub struct Variation {
    pub entry: Entry,
    pub side: Side,
    pub edits: Vec<Edit>,
    pub change: Change,
    pub(crate) phrase: Option<phrase::Step>,
}

pub struct Session {
    document: Arc<Project>,
    clean: Arc<Project>,
    past: VecDeque<Checkpoint>,
    future: Vec<Checkpoint>,
    pending: Option<Variation>,
    revision: u64,
    next_id: u64,
    pub(crate) phrases: phrase::Phrases,
}

impl Session {
    pub fn new(project: Project) -> Result<Self> {
        project.validate()?;
        let revision = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_micros() as u64;
        let next_id = project.next_id();
        let document = Arc::new(project);
        Ok(Self {
            document: document.clone(),
            clean: document,
            past: VecDeque::new(),
            future: vec![],
            pending: None,
            revision,
            next_id,
            phrases: Default::default(),
        })
    }

    pub fn project(&self) -> &Arc<Project> {
        match &self.pending {
            Some(v) if v.side == Side::B => &v.change.project,
            _ => &self.document,
        }
    }

    pub fn original(&self) -> &Arc<Project> {
        &self.document
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn next_id(&self) -> u64 {
        self.next_id
    }
    pub fn dirty(&self) -> bool {
        !Arc::ptr_eq(&self.document, &self.clean)
    }
    pub fn mark_saved(&mut self, document: Arc<Project>) {
        self.clean = document;
    }
    pub fn variation(&self) -> Option<&Variation> {
        self.pending.as_ref()
    }
    pub fn undoable(&self) -> Option<&Entry> {
        self.past.back().map(|c| &c.entry)
    }
    pub fn redoable(&self) -> Option<&Entry> {
        self.future.last().map(|c| &c.entry)
    }
    pub fn history(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.past.iter().rev().map(|c| &c.entry)
    }

    pub fn comparison(&self, revision: u64) -> Option<(&Project, &Project)> {
        if let Some(v) = &self.pending
            && v.entry.revision == revision
        {
            return Some((&self.document, &v.change.project));
        }
        let i = self
            .past
            .iter()
            .position(|c| c.entry.revision == revision)?;
        let before = &self.past[i].document;
        let after = self.past.get(i + 1).map_or(&self.document, |c| &c.document);
        Some((before, after))
    }

    pub fn check_revision(&self, request: &Request) -> Result<()> {
        if let Some(revision) = request.if_revision {
            ensure!(
                revision == self.revision,
                "Stale revision {revision}; now {}. Inspect status and rebuild the change.",
                self.revision
            );
        } else {
            ensure!(
                !request.command.requires_revision(),
                "Provide if_revision from status (currently {})",
                self.revision
            );
        }
        Ok(())
    }

    pub fn stage(&self, edits: &[Edit], presets: &[(String, Patch)]) -> Result<Change> {
        ensure!(
            self.pending.is_none()
                || !edits
                    .iter()
                    .any(|e| matches!(e, Edit::Arrange { .. } | Edit::Comp { .. })),
            "Keep or discard the take before arranging"
        );
        ensure!(
            self.pending.is_none()
                || !edits
                    .iter()
                    .any(|e| matches!(e, Edit::PerformanceRange { .. })),
            "Keep or discard the take before editing a controller range"
        );
        ensure!(
            !self.pending.as_ref().is_some_and(|v| v.side == Side::B),
            "Keep or discard take B before editing"
        );
        self.document.apply(edits, self.next_id, presets)
    }

    pub fn propose(
        &mut self,
        label: &str,
        author: Author,
        edits: Vec<Edit>,
        presets: &[(String, Patch)],
    ) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "Keep or discard the current take first"
        );
        let change = self.stage(&edits, presets)?;
        self.install_take(label, author, edits, change)
    }

    pub(crate) fn install_take(
        &mut self,
        label: &str,
        author: Author,
        edits: Vec<Edit>,
        change: Change,
    ) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "Keep or discard the current take first"
        );
        ensure!(change.project != self.document, "Take B is identical to A");
        let entry = Entry::new(
            &self.document,
            &change.project,
            label,
            author,
            self.revision + 1,
        )?;
        self.pending = Some(Variation {
            entry,
            side: Side::B,
            edits,
            change,
            phrase: None,
        });
        self.revision += 1;
        Ok(())
    }

    pub(crate) fn attach(&mut self, step: phrase::Step) {
        if let Some(take) = &mut self.pending {
            take.phrase = Some(step);
        }
    }

    pub(crate) fn redo_revisions(&self) -> impl Iterator<Item = u64> {
        self.future.iter().map(|c| c.entry.revision)
    }

    pub(crate) fn links_changed(&mut self) {
        self.revision += 1;
    }

    pub fn compare(&mut self, side: Side) -> Result<()> {
        self.pending
            .as_mut()
            .context("No variation to compare")?
            .side = side;
        Ok(())
    }

    pub fn discard(&mut self) -> Result<()> {
        self.pending.take().context("No take to discard")?;
        self.revision += 1;
        Ok(())
    }

    pub fn keep(&mut self) -> Result<()> {
        let take = self.pending.take().context("No take to keep")?;
        self.commit(&take.entry.label, take.entry.author, take.change.project)?;
        if let Some(step) = take.phrase {
            self.phrases.advance(step, self.revision);
        }
        Ok(())
    }

    pub fn commit(&mut self, label: &str, author: Author, document: Arc<Project>) -> Result<bool> {
        self.push(label, author, document, false)
    }

    pub fn move_controller(&mut self, edits: &[Edit], previous: Option<u64>) -> Result<bool> {
        ensure!(self.pending.is_none(), "Keep or discard the take first");
        ensure!(
            edits
                .iter()
                .all(|e| matches!(e, Edit::Track { .. } | Edit::Patch { .. })),
            "Expected a mixer or sound control"
        );
        let project = self.stage(edits, &[])?.project;
        let label = "MIDI controls";
        if previous == Some(self.revision)
            && self.dirty()
            && let Some(last) = self.past.back_mut()
            && last.entry.revision == self.revision
            && last.entry.author == Author::You
            && last.entry.label == label
        {
            if project == self.document {
                return Ok(false);
            }
            last.entry = Entry::new(
                &last.document,
                &project,
                label,
                Author::You,
                self.revision + 1,
            )?;
            self.document = project;
            self.revision += 1;
            return Ok(true);
        }
        self.commit(label, Author::You, project)
    }

    pub fn open_document(&mut self, label: &str, author: Author, project: Project) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "Keep or discard the current take first"
        );
        self.push(label, author, Arc::new(project), true)?;
        self.clean = self.document.clone();
        Ok(())
    }

    fn push(
        &mut self,
        label: &str,
        author: Author,
        document: Arc<Project>,
        switches_song: bool,
    ) -> Result<bool> {
        ensure!(
            author != Author::Agent || self.pending.as_ref().is_none_or(|v| v.phrase.is_none()),
            "Keep or discard the phrase take first"
        );
        ensure!(
            !self.pending.as_ref().is_some_and(|v| v.side == Side::B),
            "Keep or discard take B before editing"
        );
        document.validate()?;
        if !switches_song && document == self.document {
            return Ok(false);
        }
        let mut entry = Entry::new(&self.document, &document, label, author, self.revision + 1)?;
        entry.switches_song = switches_song;
        self.pending = None;
        self.phrases
            .forget(self.future.iter().map(|c| c.entry.revision));
        if switches_song {
            self.phrases.clear();
        } else {
            self.phrases
                .detach_reused(&self.document, &document, self.revision + 1);
        }
        self.future.clear();
        self.next_id = self.next_id.max(document.next_id());
        self.revision += 1;
        self.past.push_back(Checkpoint {
            score_bytes: self.document.resources().score,
            document: std::mem::replace(&mut self.document, document),
            entry,
        });
        self.trim();
        Ok(true)
    }

    fn trim(&mut self) {
        let mut units = 0;
        let mut score_bytes = 0;
        let mut frames = 0;
        let mut samples = std::collections::HashSet::new();
        for (i, item) in self.past.iter().rev().enumerate() {
            let p = &item.document;
            score_bytes += item.score_bytes;
            units += p.note_count() + p.clip_count() * 3;
            for media in &p.media {
                if samples.insert(Arc::as_ptr(&media.sample)) {
                    frames += media.sample.frames.len();
                }
            }
            for track in &p.tracks {
                units += track
                    .clips
                    .iter()
                    .map(|c| c.performance.len())
                    .sum::<usize>();
                units += track
                    .automation
                    .iter()
                    .map(|a| a.points.len())
                    .sum::<usize>();
                if let Some(sample) = &track.patch.sample
                    && samples.insert(Arc::as_ptr(sample))
                {
                    frames += sample.frames.len();
                }
            }
            if i > 0
                && (i >= 128
                    || units > 1_000_000
                    || frames > MAX_SAMPLE_FRAMES * 2
                    || score_bytes > 128 * 1024 * 1024)
            {
                self.past.drain(..self.past.len() - i);
                break;
            }
        }
    }

    pub fn undo(&mut self) -> Result<String> {
        ensure!(
            self.pending.is_none(),
            "Keep or discard the take before undo"
        );
        let mut item = self.past.pop_back().context("Nothing to undo")?;
        let label = item.entry.label.clone();
        std::mem::swap(&mut self.document, &mut item.document);
        if item.entry.switches_song {
            self.phrases.clear();
        }
        self.future.push(item);
        self.revision += 1;
        Ok(label)
    }

    pub fn redo(&mut self) -> Result<String> {
        ensure!(
            self.pending.is_none(),
            "Keep or discard the take before redo"
        );
        let mut item = self.future.pop().context("Nothing to redo")?;
        let label = item.entry.label.clone();
        std::mem::swap(&mut self.document, &mut item.document);
        if item.entry.switches_song {
            self.phrases.clear();
        }
        self.past.push_back(item);
        self.revision += 1;
        Ok(label)
    }
}
