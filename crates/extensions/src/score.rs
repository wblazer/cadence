use crate::Target;
use anyhow::{Context, Result, ensure};
use cadence_core::{
    Clip, Edit, MAX_NOTES, MAX_POINTS, MIN_BEAT, Note, NoteInput, Param, PatchUpdate, Point,
    Project, Track,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Default, Debug, Serialize)]
pub struct Summary {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub points: usize,
    pub lanes: Vec<Param>,
    pub mix: Vec<Param>,
}

#[derive(Debug)]
pub struct Plan {
    pub summary: Summary,
    pub edits: Vec<Edit>,
}

pub(super) struct Score<'a> {
    project: &'a Project,
    pub(super) clip: &'a Clip,
    pub(super) track: &'a Track,
    pub(super) notes: Vec<&'a Note>,
    pub(super) selected: usize,
    changed: HashMap<u64, Option<NoteInput>>,
    added: Vec<NoteInput>,
    curves: HashMap<Param, Vec<Point>>,
    mix: HashMap<Param, f32>,
}

pub(super) fn index(n: f64, len: usize) -> Result<usize> {
    ensure!(
        n.fract() == 0. && n >= 0. && n < len as f64,
        "Expected a whole index below {len}, got {n}"
    );
    Ok(n as usize)
}

pub(super) fn lane(n: f64) -> Result<Param> {
    Ok(Param::ALL[index(n, Param::ALL.len()).context("Unknown lane")?])
}

fn checked(p: Param, v: f64) -> Result<f32> {
    let (lo, hi) = p.range();
    ensure!(
        (lo as f64..=hi as f64).contains(&v),
        "{} must be {lo}..{hi}, got {v}",
        p.name()
    );
    Ok(v as f32)
}

impl<'a> Score<'a> {
    pub(super) fn new(
        project: &'a Project,
        id: u64,
        selection: &[u64],
        target: Target,
    ) -> Result<Self> {
        let (track, clip) = project.clip(id).context("Select a clip first")?;
        ensure!(
            target == Target::Clip || clip.audio.is_none(),
            "Choose a MIDI clip, not audio"
        );
        ensure!(
            selection.len() <= clip.notes.len(),
            "Selection no longer belongs to this clip"
        );
        let ids: HashSet<_> = selection.iter().copied().collect();
        let mut notes: Vec<_> = clip
            .notes
            .iter()
            .filter(|n| ids.is_empty() || ids.contains(&n.id))
            .collect();
        ensure!(
            selection.is_empty() || notes.len() == selection.len(),
            "Stale or duplicate note selection"
        );
        ensure!(
            target != Target::Notes || !notes.is_empty(),
            "Select a clip with notes"
        );
        notes.sort_by(|a, b| {
            a.start
                .total_cmp(&b.start)
                .then(a.pitch.cmp(&b.pitch))
                .then(a.id.cmp(&b.id))
        });
        Ok(Self {
            project,
            clip,
            track,
            notes,
            selected: selection.len(),
            changed: HashMap::new(),
            added: Vec::new(),
            curves: HashMap::new(),
            mix: HashMap::new(),
        })
    }

    pub(super) fn tempo(&self) -> f64 {
        self.project.bpm_at(self.clip.start)
    }

    pub(super) fn note(&self, i: f64) -> Result<&Note> {
        Ok(self.notes[index(i, self.notes.len()).context("Note index")?])
    }

    pub(super) fn put(&mut self, which: Option<f64>, t: f64, d: f64, p: f64, v: f64) -> Result<()> {
        ensure!(self.clip.audio.is_none(), "Cannot add notes to audio");
        ensure!(
            t >= 0. && d >= MIN_BEAT && t + d <= self.clip.length + 1e-8,
            "Note at {t} for {d} beats must fit 0..{}; minimum length is tick",
            self.clip.length
        );
        ensure!(
            p.fract() == 0. && (0.0..=127.).contains(&p),
            "Pitch must be an integer 0..127, got {p}"
        );
        ensure!((0.0..=1.).contains(&v), "Velocity must be 0..1, got {v}");
        let mut n = NoteInput {
            id: 0,
            start: t,
            length: d,
            pitch: p as u8,
            velocity: v as f32,
        };
        if let Some(i) = which {
            n.id = self.note(i)?.id;
            self.changed.insert(n.id, Some(n));
        } else {
            ensure!(
                self.added.len() < MAX_NOTES,
                "Generated more than {MAX_NOTES} notes"
            );
            self.added.push(n);
        }
        Ok(())
    }

    pub(super) fn remove(&mut self, i: f64) -> Result<()> {
        self.changed.insert(self.note(i)?.id, None);
        Ok(())
    }

    pub(super) fn point(&mut self, p: Param, t: f64, v: f64) -> Result<()> {
        ensure!(
            (0.0..=self.clip.length).contains(&t),
            "{} time {t} outside the clip",
            p.name()
        );
        let line = self.curves.entry(p).or_default();
        ensure!(
            line.len() < MAX_POINTS,
            "Too many {} points (max {MAX_POINTS} per lane)",
            p.name()
        );
        line.push(Point {
            beat: (self.clip.start + t).min(self.project.length),
            value: checked(p, v)?,
        });
        Ok(())
    }

    pub(super) fn mix(&mut self, p: Param, v: f64) -> Result<()> {
        self.mix.insert(p, checked(p, v)?);
        Ok(())
    }

    fn notes_edit(&self, summary: &mut Summary) -> Result<Option<Edit>> {
        let clip = self.clip.id;
        summary.added = self.added.len();
        if self.changed.is_empty() {
            return Ok((!self.added.is_empty()).then(|| Edit::AddNotes {
                clip,
                notes: self.added.clone(),
            }));
        }
        let mut notes = Vec::with_capacity(self.clip.notes.len() + self.added.len());
        for &old in &self.clip.notes {
            match self.changed.get(&old.id) {
                Some(None) => summary.removed += 1,
                Some(Some(n)) => {
                    if *n != old.into() {
                        summary.changed += 1;
                    }
                    notes.push(*n);
                }
                None => notes.push(old.into()),
            }
        }
        notes.extend_from_slice(&self.added);
        ensure!(notes.len() <= MAX_NOTES, "Output exceeds {MAX_NOTES} notes");
        Ok((summary.changed + summary.removed + summary.added > 0)
            .then_some(Edit::ReplaceNotes { clip, notes }))
    }

    fn curve(&self, param: Param, mut points: Vec<Point>) -> Result<Edit> {
        let start = self.clip.start;
        let end = (start + self.clip.length).min(self.project.length);
        if let Some(old) = self.track.curve(param) {
            points.extend(old.points.iter().filter(|p| p.beat < start || p.beat > end));
        }
        for beat in [
            (start - MIN_BEAT).max(0.),
            (end + MIN_BEAT).min(self.project.length),
        ] {
            if (beat < start || beat > end) && !points.iter().any(|p| p.beat == beat) {
                points.push(Point {
                    beat,
                    value: self.track.value_at(param, beat),
                });
            }
        }
        points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        ensure!(
            points.windows(2).all(|p| p[0].beat < p[1].beat),
            "Duplicate {} point; use one value per beat",
            param.name()
        );
        ensure!(
            points.len() <= MAX_POINTS,
            "{} exceeds {MAX_POINTS} points including existing and boundary points",
            param.name()
        );
        Ok(Edit::Automate {
            track: self.track.id,
            param,
            points,
        })
    }

    pub(super) fn finish(mut self) -> Result<Plan> {
        let mut summary = Summary::default();
        let mut edits = Vec::new();
        if let Some(edit) = self.notes_edit(&mut summary)? {
            edits.push(edit);
        }
        for &param in Param::ALL {
            if let Some(points) = self.curves.remove(&param) {
                summary.points += points.len();
                summary.lanes.push(param);
                edits.push(self.curve(param, points)?);
            }
            if self.mix.contains_key(&param) {
                summary.mix.push(param);
            }
        }
        let track = self.track.id;
        let mut take = |p| self.mix.remove(&p);
        let (gain, pan, reverb, delay) = (
            take(Param::Gain),
            take(Param::Pan),
            take(Param::Reverb),
            take(Param::Delay),
        );
        if [gain, pan, reverb, delay].iter().any(Option::is_some) {
            edits.push(Edit::Track {
                track,
                gain,
                pan,
                reverb,
                delay,
                name: None,
                color: None,
                muted: None,
                solo: None,
            });
        }
        let patch = PatchUpdate {
            tone: take(Param::Tone),
            resonance: take(Param::Resonance),
            morph: take(Param::Morph),
            motion: take(Param::Motion),
            width: take(Param::Width),
            ..Default::default()
        };
        if patch != PatchUpdate::default() {
            edits.push(Edit::Patch { track, patch });
        }
        ensure!(
            !edits.is_empty(),
            "No changes for this selection. Try a different setting or phrase."
        );
        Ok(Plan { summary, edits })
    }
}
