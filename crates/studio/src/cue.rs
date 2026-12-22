use crate::Studio;
use anyhow::{Context, Result, ensure};
use cadence_core::{Clip, Project, Variation};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy)]
pub struct ReturnPoint {
    beat: f64,
    playing: bool,
    follow: bool,
    view: (f64, f64),
}

pub struct Cue {
    pub start: f64,
    pub end: f64,
    resume: Option<ReturnPoint>,
    playback: Option<Arc<Project>>,
}

fn changed_phrases(a: &Project, take: &Variation) -> Option<(f64, f64)> {
    let b = &take.change.project;
    let mut first = f64::INFINITY;
    let mut last: f64 = 0.;
    let mut mark = |start: f64, length: f64| {
        first = first.min(start);
        last = last.max(start + length);
    };
    for &id in &take.entry.tracks {
        let old_clips = a.track(id).map_or(&[][..], |t| t.clips.as_slice());
        let new_clips = b.track(id).map_or(&[][..], |t| t.clips.as_slice());
        let previous: HashMap<_, _> = old_clips.iter().map(|c| (c.id, c)).collect();
        let after: HashMap<_, _> = new_clips.iter().map(|c| (c.id, c)).collect();
        for c in new_clips {
            let Some(&old) = previous.get(&c.id) else {
                mark(c.start, c.length);
                continue;
            };
            if c == old {
                continue;
            }
            if (c.start, c.length, c.muted, c.audio)
                != (old.start, old.length, old.muted, old.audio)
            {
                mark(c.start, c.length);
                continue;
            }
            let old_notes: HashMap<_, _> = old.notes.iter().map(|n| (n.id, n)).collect();
            let new_notes: HashMap<_, _> = c.notes.iter().map(|n| (n.id, n)).collect();
            for n in &c.notes {
                if old_notes.get(&n.id).copied() != Some(n) {
                    mark(c.start + n.start, n.length);
                }
            }
            for n in &old.notes {
                if !new_notes.contains_key(&n.id) {
                    mark(old.start + n.start, n.length);
                }
            }
        }
        for c in old_clips {
            if !after.contains_key(&c.id) {
                mark(c.start, c.length);
            }
        }
    }
    (last > first).then_some((first, last))
}

impl Cue {
    fn new(a: &Project, take: &Variation, selected: Option<u64>, span: Option<(f64, f64)>) -> Self {
        let b = &take.change.project;
        let phrase = |c: &Clip| (c.start, c.start + c.length);
        let (start, end) = span
            .or_else(|| changed_phrases(a, take))
            .or_else(|| selected.and_then(|id| a.clip(id)).map(|(_, c)| phrase(c)))
            .or_else(|| {
                take.entry
                    .tracks
                    .iter()
                    .filter_map(|id| b.track(*id))
                    .flat_map(|t| t.clips.iter())
                    .find(|c| !c.muted)
                    .map(phrase)
            })
            .unwrap_or((a.loop_start, a.loop_end));
        let start = (start / 4.).floor() * 4.;
        let longest = a.length.max(b.length);
        let end = (((end - 1e-9) / 4.).ceil() * 4.)
            .min(start + 32.)
            .min(longest);
        let start = start.min((end - 0.0625).max(0.));
        Self {
            start,
            end,
            resume: None,
            playback: None,
        }
    }

    pub fn active(&self) -> bool {
        self.resume.is_some()
    }

    pub fn state(&self) -> Value {
        json!({"start":self.start,"beats":self.end-self.start,"active":self.active()})
    }

    pub fn document(&self) -> Option<&Arc<Project>> {
        self.playback.as_ref()
    }

    pub fn label(&self) -> String {
        let first = (self.start / 4.).floor() as usize + 1;
        let last = (self.end / 4.).ceil() as usize;
        if first == last {
            format!("Hear bar {first}")
        } else {
            format!("Hear bars {first}–{last}")
        }
    }
}

impl Studio {
    pub fn prepare_comparison(&mut self, span: Option<(f64, f64)>) {
        self.compare_selection = Some(self.selection.clone());
        self.cue = self
            .session
            .variation()
            .map(|v| Cue::new(self.session.original(), v, self.selection.clip, span));
    }

    pub fn playback_document(&self) -> &Arc<Project> {
        self.cue
            .as_ref()
            .and_then(Cue::document)
            .unwrap_or_else(|| self.session.project())
    }

    pub fn sync_cue(&mut self) -> Option<ReturnPoint> {
        if self.session.variation().is_none() {
            return self.cue.take().and_then(|c| c.resume);
        }
        let cue = self.cue.as_mut()?;
        if cue.active() {
            let mut project = (**self.session.project()).clone();
            project.length = project.length.max(cue.end);
            project.looping = true;
            project.loop_start = cue.start;
            project.loop_end = cue.end;
            self.ui.beats = (cue.end - cue.start).max(8.).min(project.length);
            self.ui.start = cue.start.min((project.length - self.ui.beats).max(0.));
            cue.playback = Some(Arc::new(project));
        } else {
            cue.playback = None;
        }
        None
    }

    pub fn restore_cue(&mut self, point: ReturnPoint) {
        self.ui.follow = point.follow;
        (self.ui.start, self.ui.beats) = point.view;
        self.ui.normalize(self.session.project(), &self.selection);
        if !point.playing && self.status.playing {
            self.stop(false);
        }
        self.seek(point.beat.min(self.project().length));
        if point.playing && !self.status.playing {
            self.play();
        }
    }

    pub fn cue_change(&mut self, enabled: bool) -> Result<()> {
        ensure!(self.preview.is_none(), "Finish your hand edit first");
        let cue = self.cue.as_mut().context("No take to compare")?;
        if enabled {
            cue.resume.get_or_insert(ReturnPoint {
                beat: self.status.beat,
                playing: self.status.playing,
                follow: self.ui.follow,
                view: (self.ui.start, self.ui.beats),
            });
            self.ui.follow = false;
            let start = cue.start;
            self.update_engine();
            self.seek(start);
            self.play();
        } else if let Some(point) = cue.resume.take() {
            self.update_engine();
            self.restore_cue(point);
        }
        Ok(())
    }

    pub fn leave_cue(&mut self) {
        if let Some(cue) = &mut self.cue
            && let Some(point) = cue.resume.take()
        {
            self.ui.follow = point.follow;
            self.update_engine();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadence_core::{Command, Edit, Side};

    fn variation() -> Studio {
        let mut s = Studio::startup(true);
        s.seek(52.);
        s.act(Command::Propose {
            label: "An offbeat answer".into(),
            edits: vec![Edit::AddClip {
                track: 1,
                id: None,
                name: Some("First phrase".into()),
                start: 32.25,
                length: 15.5,
                notes: vec![],
            }],
        });
        s
    }

    #[test]
    fn changes_are_cued_only_on_request_and_do_not_mutate_either_document() {
        let mut s = variation();
        let Some(cue) = &s.cue else {
            panic!("Missing comparison")
        };
        assert_eq!(cue.label(), "Hear bars 9–12");
        assert_eq!(s.status.beat, 52.);
        assert!(!s.status.playing);
        let rev = s.session.revision();
        let before = s.session.original().clone();
        let proposed = s.session.project().clone();
        s.cue_change(true).unwrap();
        assert!(s.status.playing);
        assert_eq!(s.status.beat, 32.);
        assert_eq!((s.project().loop_start, s.project().loop_end), (32., 48.));
        assert_eq!(s.session.project(), &proposed);
        s.seek(34.);
        s.act(Command::Compare { side: Side::A });
        assert_eq!(s.status.beat, 34.);
        assert_eq!((s.project().loop_start, s.project().loop_end), (32., 48.));
        assert_eq!(s.session.project(), &before);
        s.cue_change(false).unwrap();
        assert_eq!(s.status.beat, 52.);
        assert!(!s.status.playing);
        assert_eq!(s.session.revision(), rev);
        s.cue_change(true).unwrap();
        s.act(Command::Keep);
        assert_eq!(s.status.beat, 52.);
        assert!(!s.status.playing && s.cue.is_none());
        assert_eq!(s.session.project(), &proposed);
        s.act(Command::Undo);
        assert_eq!(s.session.project(), &before);
    }

    #[test]
    fn comparing_a_new_ending_pads_only_the_audible_original() {
        let mut s = Studio::startup(true);
        s.act(Command::Propose {
            label: "Coda".into(),
            edits: vec![Edit::AddClip {
                track: 1,
                id: None,
                name: None,
                start: 64.,
                length: 8.,
                notes: vec![],
            }],
        });
        s.cue_change(true).unwrap();
        s.act(Command::Compare { side: Side::A });
        assert_eq!(s.project().length, 72.);
        assert_eq!(s.session.original().length, 64.);
        s.act(Command::Stop);
        assert!(!s.status.playing);
        assert_eq!(s.status.beat, 0.);
        assert_eq!(s.project().length, 64.);
        s.act(Command::Discard);
        assert_eq!(s.status.beat, 0.);
    }
}
