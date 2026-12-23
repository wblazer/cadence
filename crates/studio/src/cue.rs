use crate::Studio;
use anyhow::{Context, Result, ensure};
use cadence_core::{CompAction, Edit, Project, Variation, form::Block};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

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
    pub(crate) bars: (usize, usize),
    pub melody: Option<Value>,
    pub tentative: HashSet<u64>,
    resume: Option<ReturnPoint>,
    playback: Option<Arc<Project>>,
    padded: Option<Arc<Project>>,
}

fn conductor_phrase(a: &Project, b: &Project) -> Option<(f64, f64)> {
    if a.conductor == b.conductor {
        return None;
    }
    let tempos = a.conductor.tempos();
    let meters = a.conductor.meters();
    let new_tempos = b.conductor.tempos();
    let new_meters = b.conductor.meters();
    let ti = tempos
        .iter()
        .zip(new_tempos)
        .take_while(|(x, y)| x == y)
        .count();
    let mi = meters
        .iter()
        .zip(new_meters)
        .take_while(|(x, y)| x == y)
        .count();
    let at = [tempos.get(ti), new_tempos.get(ti)]
        .into_iter()
        .flatten()
        .map(|v| v.beat)
        .chain(
            [meters.get(mi), new_meters.get(mi)]
                .into_iter()
                .flatten()
                .map(|v| v.beat),
        )
        .reduce(f64::min)?;
    let index = b.measure(at).index;
    Some((b.bar_start(index.saturating_sub(1)), b.bar_start(index + 2)))
}

fn changed_phrases(a: &Project, take: &Variation) -> Option<(f64, f64)> {
    if take.edits.iter().all(|e| matches!(e, Edit::Comp { .. })) {
        let mut span = (f64::INFINITY, 0_f64);
        for e in &take.edits {
            if let Edit::Comp {
                action: CompAction::Pick { start, end, .. },
                ..
            } = e
            {
                span = (span.0.min(*start), span.1.max(*end));
            }
        }
        if span.1 > span.0 {
            return Some(span);
        }
    }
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
                || c.takes != old.takes
                || c.performance != old.performance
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

fn sound_phrase(a: &Project, take: &Variation, selected: Option<u64>) -> Option<(f64, f64)> {
    let affected = &take.entry.tracks;
    let b = &take.change.project;
    let song = Block {
        start: 0.,
        beats: a.length.max(b.length),
        mute: vec![],
    };
    song.phrases(b)
        .chain(song.phrases(a))
        .filter(|p| affected.is_empty() || affected.contains(&p.track.id))
        .min_by(|a, b| {
            (Some(a.clip.id) != selected)
                .cmp(&(Some(b.clip.id) != selected))
                .then_with(|| a.entrance.total_cmp(&b.entrance))
        })
        .map(|p| (p.entrance, p.clip.start + p.clip.length))
}

impl Cue {
    fn new(a: &Project, take: &Variation, selected: Option<u64>, span: Option<(f64, f64)>) -> Self {
        let b = &take.change.project;
        let (start, end) = span
            .or_else(|| conductor_phrase(a, b))
            .or_else(|| changed_phrases(a, take))
            .or_else(|| sound_phrase(a, take, selected))
            .unwrap_or((a.loop_start, a.loop_end));
        let bar = b.measure(start);
        let start = bar.start;
        let longest = a.length.max(b.length);
        let end = b
            .bar_start(b.bars_until((end - 1e-9).max(0.)))
            .min(b.bar_start(bar.index + 8))
            .min(longest);
        let start = start.min((end - 0.0625).max(0.));
        let padded = (a.length != b.length).then(|| {
            let (short, long) = if a.length < b.length {
                (a, b.as_ref())
            } else {
                (b.as_ref(), a)
            };
            let mut p = short.clone();
            p.length = long.length;
            p.loop_start = long.loop_start;
            p.loop_end = long.loop_end;
            p.looping = long.looping;
            Arc::new(p)
        });
        Self {
            start,
            end,
            bars: (b.measure(start).index + 1, b.bars_until(end)),
            melody: None,
            tentative: HashSet::new(),
            resume: None,
            playback: None,
            padded,
        }
    }

    pub fn active(&self) -> bool {
        self.resume.is_some()
    }

    pub fn attach_melody(&mut self, analysis: Value, notes: &[u64]) {
        self.tentative = analysis["uncertain"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|index| notes.get(index.as_u64()? as usize).copied())
            .collect();
        self.melody = Some(analysis);
    }

    pub fn state(&self) -> Value {
        let mut state =
            json!({"start":self.start,"beats":self.end-self.start,"active":self.active()});
        if let Some(p) = &self.padded {
            state["timeline_beats"] = p.length.into();
        }
        state
    }

    pub fn aligned<'a>(&'a self, active: &'a Arc<Project>) -> &'a Arc<Project> {
        self.padded
            .as_ref()
            .filter(|p| p.length > active.length)
            .unwrap_or(active)
    }

    pub fn label(&self) -> String {
        let (first, last) = self.bars;
        if first == last {
            format!("Hear bar {first}")
        } else {
            format!("Hear bars {first}–{last}")
        }
    }
}

impl Studio {
    pub fn prepare_comparison(&mut self, span: Option<(f64, f64)>) {
        if self.clip_ids().is_empty() {
            self.selection.clips.clear();
        }
        self.compare_selection = Some(self.selection.clone());
        self.cue = self
            .session
            .variation()
            .map(|v| Cue::new(self.session.original(), v, self.selection.clip, span));
    }

    pub fn playback_document(&self) -> &Arc<Project> {
        if let Some(recording) = &self.recording {
            return &recording.backing;
        }
        let active = self.session.project();
        if let Some(cue) = &self.cue
            && self.session.variation().is_some()
        {
            return cue.playback.as_ref().unwrap_or_else(|| cue.aligned(active));
        }
        active
    }

    pub fn sync_cue(&mut self) -> Option<ReturnPoint> {
        if self.session.variation().is_none() {
            return self.cue.take().and_then(|c| c.resume);
        }
        let cue = self.cue.as_mut()?;
        if cue.active() {
            let mut project = (**cue.aligned(self.session.project())).clone();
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
        let timeline = self.playback_document().clone();
        self.ui.normalize(&timeline, &self.selection);
        if !point.playing && self.status.playing {
            self.stop(false);
        }
        self.seek(point.beat);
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

    #[test]
    fn conductor_cue_previews_the_change_in_context_and_preserves_the_beat_across_sides() {
        let mut s = Studio::startup(true);
        s.seek(46.5);
        let opening = s.project().bpm;
        s.act(Command::Propose {
            label: "Lift".into(),
            edits: vec![
                Edit::TempoPoint {
                    beat: 16.,
                    bpm: 147.5,
                    ramp: Some(true),
                    from: None,
                },
                Edit::Meter {
                    beat: 16.,
                    numerator: 7,
                    denominator: 8,
                    from: None,
                },
            ],
        });
        let cue = s.cue.as_ref().unwrap();
        assert_eq!(cue.label(), "Hear bars 4–6");
        assert_eq!((cue.start, cue.end), (12., 23.));
        s.cue_change(true).unwrap();
        assert!(s.status.playing);
        assert_eq!(s.status.beat, 12.);
        s.seek(17.5);
        for (side, bpm, stamp) in [(Side::A, opening, "05.2.3"), (Side::B, 147.5, "05.4.1")] {
            s.act(Command::Compare { side });
            assert_eq!(s.transport_state()["bpm"], bpm);
            assert_eq!(s.transport_state()["position"], stamp);
            assert_eq!(s.status.beat, 17.5);
            assert_eq!((s.timeline().loop_start, s.timeline().loop_end), (12., 23.));
        }
        s.act(Command::Keep);
        assert_eq!(s.status.beat, 46.5);
        assert!(!s.status.playing);
        s.act(Command::Undo);
        assert!(s.project().conductor.is_empty());
    }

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

    #[test]
    fn uncued_late_form_clock_and_view_survive_every_side_and_return() {
        use cadence_core::ideas::{IdeaKind, IdeaStyle};
        let mut s = Studio::startup(true);
        s.act(Command::Idea {
            kind: IdeaKind::Start,
            style: IdeaStyle::Pocket,
            seed: 22,
            clip: None,
        });
        s.act(Command::Keep);
        let original = s.session.original().clone();
        assert_eq!(original.length, 16.);
        let order = cadence_core::form::chart(&original, None)
            .unwrap()
            .suggested;
        s.act(Command::Form { order });
        let proposed = s.session.project().clone();
        assert_eq!(proposed.length, 112.);
        s.ui.start = 80.;
        s.ui.beats = 32.;
        s.act(Command::Seek { beat: 96.125 });
        for side in [Side::A, Side::B, Side::A] {
            s.act(Command::Compare { side });
            assert_eq!(s.status.beat, 96.125);
            assert_eq!((s.ui.start, s.ui.beats), (80., 32.));
            let raw = if side == Side::A {
                &original
            } else {
                &proposed
            };
            assert_eq!(s.session.project(), raw);
            assert_eq!(s.project(), raw.as_ref());
            assert_eq!((s.timeline().length, s.timeline().loop_end), (112., 112.));
            assert!(!s.cue.as_ref().unwrap().active());
        }
        s.cue_change(true).unwrap();
        s.cue_change(false).unwrap();
        assert_eq!((s.status.beat, s.ui.start, s.ui.beats), (96.125, 80., 32.));
        assert!(!s.status.playing);
        s.act(Command::Keep);
        assert_eq!(s.session.project(), &proposed);
        s.act(Command::Undo);
        assert_eq!(s.session.project(), &original);
    }

    #[test]
    fn a_shorter_proposed_cut_gets_padding_but_keeps_its_own_score_extent() {
        let mut s = Studio::startup(true);
        s.act(Command::Propose {
            label: "Short cut".into(),
            edits: vec![Edit::Length { beats: 16. }],
        });
        assert_eq!(s.session.project().length, 16.);
        s.act(Command::Seek { beat: 31.25 });
        assert_eq!(s.status.beat, 31.25);
        s.act(Command::Compare { side: Side::A });
        assert_eq!(s.timeline().length, 64.);
        assert_eq!(s.status.beat, 31.25);
        s.act(Command::Compare { side: Side::B });
        assert_eq!(s.session.project().length, 16.);
        assert_eq!(s.status.beat, 31.25);
        s.act(Command::Discard);
        assert_eq!(s.session.project().length, 64.);
        assert_eq!(s.status.beat, 31.25);
    }

    #[test]
    fn a_note_edit_does_not_hide_the_performance_change_in_the_next_clip() {
        let mut s = Studio::startup(true);
        s.edit(
            "Two phrases",
            serde_json::from_value(json!([
                {"op":"add_clip","track":1,"id":20,"start":0,"length":8,
                    "notes":[{"start":0,"length":1,"pitch":65}]},
                {"op":"add_clip","track":1,"id":30,"start":8,"length":8,
                    "notes":[{"start":0,"length":6,"pitch":65}]}
            ]))
            .unwrap(),
        );
        s.act(Command::Propose {
            label: "Lower the call and bend the answer".into(),
            edits: serde_json::from_value(json!([
                {"op":"transpose","clip":20,"semitones":-1},
                {"op":"performance","clip":30,"points":[{"beat":4,"state":{"bend":2200}}]}
            ]))
            .unwrap(),
        });
        let cue = s.cue.as_ref().unwrap();
        assert_eq!((cue.start, cue.end), (0., 16.));
    }

    #[test]
    fn a_sound_only_change_cues_music_on_the_affected_track() {
        let mut s = Studio::startup(true);
        let edit = |data| serde_json::from_value::<Edit>(data).unwrap();
        s.edit(
            "Make a late reply",
            vec![
                edit(json!({"op":"add_track","id":3})),
                edit(json!({"op":"add_clip","track":3,"id":4,"start":0,"length":8})),
                edit(
                    json!({"op":"add_clip","track":3,"id":5,"start":8,"length":40,
                    "notes":[{"start":32.5,"length":2,"pitch":65}]}),
                ),
                edit(
                    json!({"op":"add_clip","track":3,"id":6,"start":50,"length":8,
                    "notes":[{"start":0,"length":1,"pitch":60}]}),
                ),
            ],
        );
        for (selection, start) in [(2, 40.), (4, 40.), (6, 48.)] {
            s.select(None, Some(selection), None, None).unwrap();
            s.act(Command::Propose {
                label: "Dim the reply".into(),
                edits: vec![edit(json!({"op":"track","track":3,"gain":0.4}))],
            });
            assert_eq!(s.cue.as_ref().unwrap().start, start);
            s.act(Command::Discard);
        }
    }

    #[test]
    fn a_mix_cue_passes_over_silent_layers_but_still_finds_a_note_muted_by_b() {
        let mut s = Studio::startup(true);
        let edit = |data| serde_json::from_value::<Edit>(data).unwrap();
        s.edit(
            "A silent layer and a late voice",
            vec![
                edit(json!({"op":"track","track":1,"muted":true})),
                edit(
                    json!({"op":"add_clip","track":1,"id":20,"start":0,"length":4,
                            "notes":[{"start":0,"length":2,"pitch":61}]}),
                ),
                edit(json!({"op":"add_track","id":3})),
                edit(
                    json!({"op":"add_clip","track":3,"id":4,"start":40,"length":4,
                            "notes":[{"start":0.125,"length":2,"pitch":72}]}),
                ),
            ],
        );
        s.select(None, Some(20), None, None).unwrap();
        for edits in [
            vec![edit(json!({"op":"master","gain":0.23}))],
            vec![edit(json!({"op":"track","track":3,"muted":true}))],
            vec![
                edit(json!({"op":"track","track":1,"gain":0.2})),
                edit(json!({"op":"track","track":3,"gain":0.2})),
            ],
        ] {
            s.act(Command::Propose {
                label: "Mix".into(),
                edits,
            });
            let cue = s.cue.as_ref().unwrap();
            assert_eq!((cue.start, cue.end), (40., 44.));
            s.act(Command::Discard);
        }
    }

    #[test]
    fn returning_to_a_shorter_song_keeps_the_beat_in_bounds_without_an_engine() {
        let mut s = Studio::startup(true);
        s.act(Command::Propose {
            label: "Longer".into(),
            edits: vec![Edit::Length { beats: 112. }],
        });
        s.seek(96.125);
        s.act(Command::Discard);
        assert_eq!(s.status.beat, 0.);
    }
}
