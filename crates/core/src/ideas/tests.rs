use super::{IdeaKind::*, IdeaStyle::*, *};
use crate::{Author, Note, Session, Side, library};
use std::collections::HashSet;

fn note(start: f64, length: f64, pitch: u8) -> Note {
    Note {
        id: 0,
        start,
        length,
        pitch,
        velocity: 0.83,
    }
}

fn phrase(beats: f64, notes: Vec<Note>) -> Project {
    let mut p = Project::blank("Call");
    p.length = beats.max(0.25);
    p.loop_end = beats;
    let c = &mut p.tracks[0].clips[0];
    c.length = beats;
    c.notes = notes;
    p.number_objects();
    p.validate().unwrap();
    p
}

fn apply(p: &Project, idea: &Idea) -> Project {
    let b = p
        .apply(&idea.edits, p.next_id(), &library::presets())
        .unwrap()
        .project;
    let loaded: Project = serde_json::from_slice(&serde_json::to_vec(&b).unwrap()).unwrap();
    assert_eq!(&loaded, b.as_ref());
    loaded
}

#[test]
fn build_a_song_as_three_ordinary_takes() {
    let mut s = Session::new(Project::blank("Do not rename")).unwrap();
    let presets = library::presets();
    let mut hook = None;
    for (kind, style, seed) in [(Start, Pocket, 0), (Answer, Pocket, 0), (Next, Drive, 1)] {
        let a = s.project().clone();
        let take = plan(&a, s.next_id(), kind, style, seed, hook).unwrap();
        let replay = plan(&a, s.next_id(), kind, style, seed, hook).unwrap();
        assert_eq!(
            serde_json::to_value(&take).unwrap(),
            serde_json::to_value(replay).unwrap()
        );
        let first = s.revision();
        s.propose(&take.label, Author::You, take.edits.clone(), &presets)
            .unwrap();
        let b = s.project().clone();
        assert!(s.revision() > first);
        assert_eq!(s.original(), &a);
        assert_ne!(b, a);
        assert_eq!(b.name, a.name);
        s.compare(Side::A).unwrap();
        assert_eq!(s.project(), &a);
        s.discard().unwrap();
        assert_eq!(s.project(), &a);
        s.propose(&take.label, Author::Agent, take.edits, &presets)
            .unwrap();
        if kind == Start {
            hook = Some(s.variation().unwrap().change.created.clips[0]);
            assert!(b.clip(hook.unwrap()).unwrap().0.name.starts_with("Hook"));
            assert_eq!((b.tracks.len(), b.clip_count(), b.length), (4, 4, 16.));
        }
        if kind == Answer {
            assert_eq!(b.tracks[..4], a.tracks);
        }
        if kind == Next {
            assert_eq!(
                (take.start, take.beats, b.loop_end, b.length),
                (16., 16., 32., 32.)
            );
            assert_eq!(b.clip_count(), 10);
            for t in &b.tracks {
                assert_eq!(&t.clips[0], &a.track(t.id).unwrap().clips[0]);
                assert_ne!(t.clips[0].notes.len(), 0);
            }
        }
        s.keep().unwrap();
        assert_eq!(&b, s.project());
        assert_eq!(s.undo().unwrap(), take.label);
        assert_eq!(s.project(), &a);
        s.redo().unwrap();
        assert_eq!(s.project(), &b);
    }
    assert_eq!(s.history().count(), 3);
}

#[test]
fn seeds_change_notes_not_just_take_names() {
    let p = Project::default();
    let song = apply(&p, &plan(&p, 1, Start, Pocket, 0, None).unwrap());
    for style in IdeaStyle::ALL {
        for kind in IdeaKind::ALL {
            let mut heard = HashSet::new();
            let mut prior = Vec::new();
            let project = if *kind == Start { &p } else { &song };
            for seed in (0..16).chain([u64::MAX]) {
                let take = plan(
                    project,
                    1,
                    *kind,
                    *style,
                    seed,
                    Some(song.tracks[0].clips[0].id),
                )
                .unwrap();
                let mut notes: Vec<NoteInput> = Vec::new();
                for edit in &take.edits {
                    if let Edit::AddClip { notes: events, .. } = edit {
                        notes.extend(events);
                    }
                }
                assert!(!notes.is_empty());
                let shape: Vec<_> = notes.iter().map(|n| (n.pitch, n.start)).collect();
                assert_ne!(
                    shape, prior,
                    "{kind:?} {style:?} {seed}: same pitches and attacks"
                );
                prior = shape;
                assert!(
                    heard.insert(serde_json::to_vec(&notes).unwrap()),
                    "{kind:?} {style:?} {seed}"
                );
                let b = apply(project, &take);
                assert!(b.tracks.iter().all(|t| !t.clips.is_empty()));
            }
        }
    }
}

#[test]
fn the_same_loop_can_lift_or_drop_to_half_time() {
    let blank = Project::blank("Swing");
    let a = apply(&blank, &plan(&blank, 1, Start, Pocket, 0, None).unwrap());
    let rhythm = |p: &Project| {
        p.tracks
            .iter()
            .find(|t| t.patch.instrument == Instrument::Kit)
            .unwrap()
            .clips
            .last()
            .unwrap()
            .notes
            .clone()
    };
    let original = rhythm(&a);
    assert!(a.swing > 0.);
    assert!(
        original
            .iter()
            .any(|n| n.pitch == 38 && n.start > 1. && n.start < 1.06)
    );
    let lift = rhythm(&apply(&a, &plan(&a, 1, Next, Drive, 0, None).unwrap()));
    let drift = rhythm(&apply(&a, &plan(&a, 1, Next, Drift, 0, None).unwrap()));
    assert_eq!(lift.iter().filter(|n| n.pitch == 36).count(), 16);
    assert!(drift.iter().filter(|n| n.pitch == 36).count() < 8);
    assert!(
        drift
            .iter()
            .any(|n| n.pitch == 37 && (n.start - 2.03).abs() < 0.01)
    );
    assert!(lift.iter().all(|n| n.start + n.length <= 15.75));
    assert!(drift.len() < original.len());
}

#[test]
fn start_respects_custom_empty_tracks_and_session_id_floor() {
    let mut p = Project::blank("My instrument");
    p.tracks[0].patch.instrument = Instrument::Lead;
    p.bpm = 73.;
    let take = plan(&p, 4000, Start, Drive, 3, None).unwrap();
    let b = apply(&p, &take);
    assert_eq!(p.tracks[0], b.tracks[0]);
    assert_eq!(p.bpm, b.bpm);
    assert_eq!(b.tracks[1].id, 4000);
    assert!(plan(&b, 1, Start, Drive, 3, None).is_err());
}

#[test]
fn reply_uses_the_call_rhythm_in_its_rests_and_a_different_register() {
    let p = phrase(
        8.,
        vec![
            note(0., 0.38, 72),
            note(0.75, 0.35, 76),
            note(1.25, 0.5, 79),
        ],
    );
    let b = apply(&p, &plan(&p, 1, Answer, Pocket, 0, Some(2)).unwrap());
    let reply = &b.tracks[1].clips[0].notes;
    assert_eq!(reply.len(), 4);
    assert_eq!(reply[1].start - reply[0].start, 0.75);
    assert_eq!(reply[2].start - reply[1].start, 0.5);
    for n in reply {
        assert!(n.start >= 1.75 && n.pitch < 72);
        assert!([0, 2, 4, 5, 7, 9, 11].contains(&(n.pitch % 12)));
    }
    assert_eq!(p.tracks[0], b.tracks[0]);
}

#[test]
fn answer_interlocks_with_sustains_and_does_not_transpose_kit_hits() {
    let mut p = phrase(4., vec![note(0., 4., 36)]);
    let b = apply(&p, &plan(&p, 1, Answer, Drift, 1, Some(2)).unwrap());
    let reply = &b.tracks[1].clips[0].notes;
    assert!(!reply.is_empty() && reply[0].start > 0.);
    assert!(reply.iter().all(|n| n.pitch >= 60));
    p.tracks[0].patch.instrument = Instrument::Kit;
    p.tracks[0].solo = true;
    p.tracks[0].clips[0].notes = (0..8).map(|i| note(i as f64 * 0.5, 0.12, 42)).collect();
    p.number_objects();
    for style in IdeaStyle::ALL {
        let b = apply(&p, &plan(&p, 1, Answer, *style, 7, Some(2)).unwrap());
        let new = &b.tracks[1];
        assert!(new.solo && new.patch.instrument == Instrument::Kit);
        assert_eq!(new.clips[0].notes.len(), 2);
        for n in &new.clips[0].notes {
            assert!([37, 39, 45, 70, 75].contains(&n.pitch));
            assert!((n.start * 2.).fract() > 0.12);
        }
    }
}

#[test]
fn next_slices_the_loop_and_skips_occupied_space_even_on_muted_tracks() {
    let mut p = phrase(12., vec![note(1., 10., 66)]);
    p.loop_start = 2.;
    p.loop_end = 6.;
    let mut muted = p.tracks[0].clone();
    muted.muted = true;
    muted.clips[0].start = 8.;
    p.tracks.push(muted);
    p.length = 20.;
    p.number_objects();
    let take = plan(&p, 1, Next, Drift, 1, None).unwrap();
    assert_eq!((take.start, take.beats), (22., 4.));
    let b = apply(&p, &take);
    assert_eq!((b.loop_start, b.loop_end), (22., 26.));
    assert_eq!(p.tracks[1], b.tracks[1]);
    assert_eq!(p.tracks[0].clips[0], b.tracks[0].clips[0]);
    assert_eq!(b.tracks[0].clips.len(), 2);
}

#[test]
fn long_sparse_clip_uses_the_sounding_bar_not_the_empty_head() {
    let p = phrase(128., vec![note(87., 0.5, 63)]);
    let answer = plan(&p, 1, Answer, Drive, 3, Some(2)).unwrap();
    assert_eq!((answer.start, answer.beats), (84., 4.));
    apply(&p, &answer);
    let next = plan(&p, 1, Next, Pocket, 2, Some(2)).unwrap();
    assert_eq!((next.start, next.beats), (128., 4.));
    assert!(next.summary.contains("Bar 22 → Bar 33"));
    apply(&p, &next);
}

#[test]
fn odd_phrases_and_pitch_extremes_fit_all_takes() {
    for beats in [0.25, 0.375, 1.25, 3.5, 7.33, 9., 32., 33.5] {
        let p = phrase(beats, vec![note(0., beats, 0), note(0., beats, 127)]);
        for &style in IdeaStyle::ALL {
            for kind in [Answer, Next] {
                let take = plan(&p, 1, kind, style, u64::MAX, Some(2)).unwrap();
                assert!((0.25..=32.).contains(&take.beats));
                let b = apply(&p, &take);
                assert!(b.note_count() > p.note_count());
            }
        }
    }
}

#[test]
fn a_fractional_loop_fits_the_exact_song_end_after_swing() {
    for (length, at, end) in [(0.91, 0., 2.05), (1.6, 0.96, 3.43), (0.25, 0., 0.73)] {
        let mut p = phrase(length, vec![note(at, length - at, 60)]);
        p.swing = 1.;
        p.tracks[0].clips[0].start = 0.23;
        p.loop_start = 0.23;
        p.loop_end = 0.23 + length;
        p.length = end;
        p.validate().unwrap();
        let b = apply(&p, &plan(&p, 1, Next, Pocket, 156, None).unwrap());
        assert_eq!(b.loop_end, end);
        assert_eq!(b.length, end);
        let clip = &b.tracks[0].clips[1];
        assert!(clip.notes.iter().all(|n| n.start + 0.15 < clip.length));
    }
}

#[test]
fn missing_muted_empty_and_overflowing_phrases_fail_cleanly() {
    let p = Project::blank("Nothing");
    for kind in [Answer, Next] {
        for clip in [None, Some(2), Some(100)] {
            assert!(plan(&p, 1, kind, Pocket, 0, clip).is_err());
        }
    }
    let tiny = phrase(0.125, vec![note(0., 0.1, 72)]);
    assert!(plan(&tiny, 1, Next, Drive, 0, Some(2)).is_err());
    let mut p = phrase(4., vec![note(0., 1., 66)]);
    assert!(plan(&p, MAX_ID, Answer, Drive, 0, Some(2)).is_err());
    p.tracks[0].clips[0].muted = true;
    assert!(plan(&p, 1, Answer, Drive, 0, Some(2)).is_err());
    assert!(plan(&p, 1, Next, Drive, 0, Some(2)).is_err());
    p.tracks[0].clips[0].muted = false;
    p.tracks[0].clips[0].start = MAX_BEATS - 8.;
    p.length = MAX_BEATS;
    let exact = plan(&p, 1, Next, Drive, 0, Some(2)).unwrap();
    assert_eq!(exact.start + exact.beats, MAX_BEATS);
    apply(&p, &exact);
    p.tracks[0].clips[0].start += 0.01;
    assert!(plan(&p, 1, Next, Drive, 0, Some(2)).is_err());
    let mut p = phrase(4., vec![note(0., 1., 66)]);
    p.tracks.resize(384, Track::default());
    p.number_objects();
    let idea = plan(&p, 1, Answer, Drive, 0, Some(2)).unwrap();
    assert_eq!(apply(&p, &idea).tracks.len(), 385);
    let clip = p.tracks[0].clips[0].clone();
    p.tracks[0].clips.resize(MAX_CLIPS, clip);
    p.number_objects();
    assert!(plan(&p, 1, Answer, Drive, 0, Some(2)).is_err());
}

#[test]
fn all_songbook_openers_accept_replies_and_new_sections_without_overwriting() {
    for p in library::songs() {
        let first = &p.tracks[0].clips[0];
        let end = p
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .map(|c| c.start + c.length)
            .fold(0., f64::max);
        let b = apply(&p, &plan(&p, 1, Answer, Drive, 0, Some(first.id)).unwrap());
        assert_eq!(b.tracks[..p.tracks.len()], p.tracks);
        if let Some(kit) = p
            .tracks
            .iter()
            .find(|t| t.patch.instrument == Instrument::Kit)
        {
            let kit_answer = plan(&p, 1, Answer, Pocket, 3, Some(kit.clips[0].id)).unwrap();
            assert_eq!(
                apply(&p, &kit_answer)
                    .tracks
                    .last()
                    .unwrap()
                    .patch
                    .instrument,
                Instrument::Kit
            );
        }
        for (clip, style) in [(Some(first.id), Drift), (None, Drive)] {
            let next = plan(&p, 1, Next, style, 8, clip).unwrap();
            assert!(next.start >= end);
            let b = apply(&p, &next);
            assert_eq!(p.tracks.len(), b.tracks.len());
            for t in &p.tracks {
                let track = b.track(t.id).unwrap();
                assert_eq!(track.clips[..t.clips.len()], t.clips);
                assert_eq!(track.automation, t.automation);
            }
        }
    }
}
