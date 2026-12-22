use cadence_core::*;
use serde_json::json;
use std::sync::Arc;

fn mixed() -> Project {
    let mut p = Project::blank("Lanes");
    p.bpm = 120.;
    p.media.push(Media {
        id: 3,
        sample: Arc::new(Sample {
            disk: None,
            name: "Reeds".into(),
            sample_rate: 8000,
            frames: vec![[0.5, -0.1]; 64000],
        }),
    });
    p.tracks[0].clips[0].length = 6.;
    p.tracks[0].clips[0].audio = Some(AudioRegion {
        source: 3,
        offset: 0.75,
        speed: 1.5,
        reverse: true,
        fade_in: 2.6,
        fade_out: 2.5,
        gain: 1.25,
        ..Default::default()
    });
    p.tracks[0].automation.push(Automation {
        param: Param::Gain,
        points: vec![
            Point {
                beat: 3.,
                value: 0.23,
            },
            Point {
                beat: 11.,
                value: 0.94,
            },
        ],
    });
    for id in 10..22 {
        p.tracks.push(Track {
            id,
            ..Default::default()
        });
    }
    p.tracks[2].clips.push(Clip {
        name: "Reprise".into(),
        id: 4,
        start: 0.25,
        length: 6.5,
        notes: vec![Note {
            id: 5,
            start: 0.25,
            length: 6.,
            pitch: 64,
            velocity: 0.7,
        }],
        ..Default::default()
    });
    let edits = serde_json::from_value::<Vec<Edit>>(json!([
        {"op":"tempo_point","beat":4,"bpm":84,"ramp":true},
        {"op":"tempo_point","beat":7,"bpm":180},
        {"op":"meter","beat":7,"numerator":7,"denominator":8},
    ]))
    .unwrap();
    (*p.apply(&edits, p.next_id(), &[]).unwrap().project).clone()
}

fn arrange(action: ClipAction) -> Edit {
    Edit::Arrange {
        clips: vec![4, 2],
        action,
    }
}

fn commit(session: &mut Session, action: ClipAction) -> Created {
    let c = session.stage(&[arrange(action)], &[]).unwrap();
    session.commit("Arrange", Author::You, c.project).unwrap();
    c.created
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} vs {b}");
}

#[test]
fn grouped_edits_carry_expression_and_respect_midi_pins() {
    let mut p = mixed();
    p.midi.track = Some(p.tracks[2].id);
    p.midi.clip = Some(4);
    p.clip_mut(4).unwrap().performance = vec![PerformancePoint {
        beat: 0.75,
        state: Expression {
            bend: 4100,
            ..Default::default()
        },
    }];
    let apply = |action| {
        p.apply(&[arrange(action)], p.next_id(), &[])
            .unwrap()
            .project
    };
    let split = apply(ClipAction::Split { beat: 2. });
    let part = split.tracks[2]
        .clips
        .iter()
        .find(|c| c.start == 2.)
        .unwrap();
    assert_eq!(part.expression_at(0.).bend, 4100);
    assert_eq!(split.midi.clip, Some(4));
    assert_eq!(
        apply(ClipAction::Move { beats: 1., rows: 0 }).midi.clip,
        Some(4)
    );
    let moved = apply(ClipAction::Move { beats: 1., rows: 1 });
    assert_eq!(moved.midi.clip, None);
    assert_eq!(moved.midi.track, p.midi.track);
    assert_eq!(moved.clip(4).unwrap().1.expression_at(1.).bend, 4100);
    assert_eq!(apply(ClipAction::Delete).midi.clip, None);
    let pasted = apply(ClipAction::Paste {
        beat: 10.,
        track: p.tracks[3].id,
    });
    assert_eq!(pasted.tracks[5].clips[0].expression_at(1.).bend, 4100);
    assert_eq!(pasted.midi.clip, Some(4));
}

#[test]
fn multitrack_ramps_move_duplicate_reopen_and_history() {
    let p = mixed();
    let mut session = Session::new(p.clone()).unwrap();
    commit(
        &mut session,
        ClipAction::Move {
            beats: 6.,
            rows: 10,
        },
    );
    let moved = session.project().clone();
    assert_eq!(moved.tracks[12].clips[0].notes, p.tracks[2].clips[0].notes);
    let tape = &moved.tracks[10].clips[0];
    assert_eq!(tape.audio, p.tracks[0].clips[0].audio);
    close(moved.duration(tape.start, tape.length), 3.);
    close(moved.tracks[12].clips[0].start - tape.start, 0.25);
    assert_eq!(moved.tracks[0].automation, p.tracks[0].automation);
    let ids = commit(
        &mut session,
        ClipAction::Duplicate {
            beats: 6.,
            rows: -4,
        },
    );
    let copies = session.project().clone();
    let midi = &copies.tracks[8].clips[0];
    let audio = &copies.tracks[6].clips[0];
    assert_eq!(ids.clips, [midi.id, audio.id]);
    assert_eq!(ids.notes, [midi.notes[0].id]);
    assert_ne!(midi.notes[0].id, 5);
    assert_eq!(audio.audio, tape.audio);
    close(copies.duration(audio.start, audio.length), 3.);
    let reopened: Project = serde_json::from_slice(&serde_json::to_vec(&copies).unwrap()).unwrap();
    reopened.validate().unwrap();
    assert_eq!(*copies, reopened);
    session.undo().unwrap();
    assert_eq!(session.project(), &moved);
    session.undo().unwrap();
    assert_eq!(**session.project(), p);
    session.redo().unwrap();
    session.redo().unwrap();
    assert_eq!(session.project(), &copies);
}

#[test]
fn split_and_isolate_keep_reverse_source_and_partial_fade_envelopes() {
    let p = mixed();
    for action in [
        ClipAction::Split { beat: 1.75 },
        ClipAction::Isolate {
            start: 1.75,
            end: 4.5,
        },
    ] {
        let q = p
            .apply(&[arrange(action)], p.next_id(), &[])
            .unwrap()
            .project;
        let expected = if matches!(action, ClipAction::Split { .. }) {
            2
        } else {
            3
        };
        assert_eq!(q.tracks[0].clips.len(), expected);
        assert_eq!(q.tracks[2].clips.len(), expected);
        let source = p.tracks[0].clips[0].audio.unwrap();
        for c in &q.tracks[0].clips {
            let a = c.audio.unwrap();
            let elapsed = p.seconds_at(c.start);
            let duration = q.duration(c.start, c.length);
            close(
                a.offset,
                source.offset + (3. - elapsed - duration) * source.speed,
            );
            for t in [0., duration * 0.4, duration] {
                assert!(
                    (a.gain_at(t, duration - t) - source.gain_at(elapsed + t, 3. - elapsed - t))
                        .abs()
                        < 1e-5
                );
            }
        }
        close(
            q.tracks[2].clips.iter().map(|c| c.notes[0].length).sum(),
            6.,
        );
    }
}

#[test]
fn cut_keeps_private_sources_and_paste_matches_the_shared_operation() {
    let p = mixed();
    let bundle = ClipBundle::capture(&p, &[4, 2]).unwrap();
    let mut session = Session::new(p.clone()).unwrap();
    let change = bundle.paste(&session, 9., 12).unwrap();
    let other = session
        .stage(
            &[arrange(ClipAction::Paste {
                beat: 9.,
                track: 12,
            })],
            &[],
        )
        .unwrap();
    assert_eq!(change.project, other.project);
    assert_eq!(change.project.media.len(), 1);
    commit(&mut session, ClipAction::Delete);
    assert!(session.project().media.is_empty());
    let pasted = bundle.paste(&session, 9., 12).unwrap();
    assert!(Arc::ptr_eq(
        &pasted.project.media[0].sample,
        &p.media[0].sample
    ));
    let a = &pasted.project.tracks[3].clips[0];
    close(pasted.project.duration(a.start, a.length), 3.);
    assert_eq!(pasted.project.tracks[5].clips[0].start, 9.25);
    assert!(bundle.paste(&session, 2., 21).is_err());
    session.undo().unwrap();
    assert_eq!(**session.project(), p);
}

#[test]
fn invalid_or_pending_edits_do_not_partially_change_the_group() {
    let mut session = Session::new(mixed()).unwrap();
    let rev = session.revision();
    let change = arrange(ClipAction::Mute { muted: true });
    for edit in [
        arrange(ClipAction::Move {
            beats: 0.,
            rows: 11,
        }),
        arrange(ClipAction::Resize { beats: 99. }),
        arrange(ClipAction::Split {
            beat: 0.25 + MIN_BEAT / 2.,
        }),
        arrange(ClipAction::Move {
            beats: -0.25,
            rows: 0,
        }),
        Edit::Arrange {
            clips: vec![4, 4],
            action: ClipAction::Delete,
        },
        Edit::Arrange {
            clips: vec![2, 99],
            action: ClipAction::Delete,
        },
    ] {
        assert!(session.stage(&[change.clone(), edit], &[]).is_err());
        assert_eq!(session.revision(), rev);
        assert!(!session.project().clip(2).unwrap().1.muted);
    }
    session
        .propose("Silence", Author::Agent, vec![change.clone()], &[])
        .unwrap();
    assert!(session.project().clip(2).unwrap().1.muted);
    for side in [Side::B, Side::A] {
        session.compare(side).unwrap();
        assert!(session.stage(std::slice::from_ref(&change), &[]).is_err());
    }
    session.discard().unwrap();
    assert!(!session.project().clip(2).unwrap().1.muted);
    assert!(session.undoable().is_none());
}

#[test]
fn selecting_more_than_the_batch_limit_is_one_ordered_operation() {
    let mut p = Project::blank("Many small clips");
    p.tracks[0].clips = (0..=MAX_EDITS)
        .map(|i| Clip {
            id: i as u64 + 2,
            name: "One hit".into(),
            start: i as f64 / 64.,
            length: 1. / 64.,
            ..Default::default()
        })
        .collect();
    let ids: Vec<_> = p.tracks[0].clips.iter().rev().map(|c| c.id).collect();
    let q = p
        .apply(
            &[Edit::Arrange {
                clips: ids.clone(),
                action: ClipAction::Duplicate {
                    beats: 24.,
                    rows: 0,
                },
            }],
            p.next_id(),
            &[],
        )
        .unwrap();
    assert_eq!(q.created.clips.len(), ids.len());
    assert_eq!(q.project.clip_count(), 2 * ids.len());
    assert_eq!(
        q.project.tracks[0].clips.last().unwrap().id,
        q.created.clips[0]
    );
    assert_eq!(q.project.tracks[0].clips[ids.len()].start, 24.);
}
