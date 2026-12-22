use cadence_core::*;
use std::sync::Arc;

fn source(reverse: bool) -> Project {
    let mut p = Project::blank("Moraine");
    p.bpm = 110.;
    p.conductor = Conductor::new(
        vec![
            TempoPoint {
                beat: 6.,
                bpm: 145.,
                ramp: true,
            },
            TempoPoint {
                beat: 10.,
                bpm: 95.,
                ramp: false,
            },
        ],
        vec![],
    )
    .unwrap();
    for i in 0..3 {
        let id = 10 + i;
        p.media.push(Media {
            id,
            sample: Arc::new(Sample {
                disk: None,
                name: format!("Pass {i}"),
                frames: vec![[0.1 * i as f32; 2]; 80000],
                sample_rate: 8000,
            }),
        });
        let c = Clip {
            id: 2 + i,
            name: format!("Take {i}"),
            start: 1.,
            length: 12.,
            audio: Some(AudioRegion {
                source: id,
                offset: 0.25,
                reverse: i == 0 && reverse,
                speed: if i == 0 { 1.2 } else { 0.8 },
                fade_in: 0.5,
                ..Default::default()
            }),
            ..Default::default()
        };
        if i == 0 {
            p.tracks[0].clips[0] = c;
        } else {
            p.tracks[0].clips.push(c);
        }
    }
    p.validate().unwrap();
    p
}

fn edit(action: CompAction) -> Edit {
    Edit::Comp { clip: 2, action }
}
fn pick(lane: usize, start: f64, end: f64) -> Edit {
    edit(CompAction::Pick { lane, start, end })
}
fn choices() -> Vec<Edit> {
    vec![
        edit(CompAction::Add {
            take: 3,
            at: None,
            mute: true,
        }),
        edit(CompAction::Add {
            take: 4,
            at: Some(2.),
            mute: true,
        }),
        pick(1, 2., 10.),
        pick(2, 4., 6.),
        pick(0, 7., 8.),
        pick(1, 8., 9.),
        edit(CompAction::Blend { ms: 9. }),
    ]
}

#[test]
fn phrases_live_in_source_seconds_proposals_are_reversible_and_round_trip() {
    for reverse in [false, true] {
        let p = source(reverse);
        assert!(!serde_json::to_string(&p).unwrap().contains("\"takes\""));
        let mut session = Session::new(p.clone()).unwrap();
        session
            .propose("Three voices", Author::Agent, choices(), &[])
            .unwrap();
        let b = session.project().clone();
        let (_, c) = b.clip(2).unwrap();
        assert_eq!(c.audio, p.clip(2).unwrap().1.audio);
        let axis = TakeAxis::new(&b, c).unwrap();
        let t = c.takes.as_ref().unwrap();
        assert_eq!(t.picks.len(), 4);
        for (at, lane) in [
            (1.4, 0),
            (2.5, 1),
            (5., 2),
            (6.5, 1),
            (7.5, 0),
            (8.5, 1),
            (11., 0),
        ] {
            let x = axis.source(&b, at);
            let active = t.weights(x).into_iter().find(|(_, w)| *w > 0.999).unwrap();
            assert_eq!(active.0, lane);
            if lane > 0 {
                let expected = p.seconds_between(if lane == 2 { 2. } else { 1. }, at);
                assert!((t.lane(lane).unwrap().elapsed(x) - expected).abs() < 1e-10);
            }
        }
        let saved = serde_json::to_vec(&b).unwrap();
        let read: Project = serde_json::from_slice(&saved).unwrap();
        read.validate().unwrap();
        assert_eq!(&read, b.as_ref());
        session.compare(Side::A).unwrap();
        assert_eq!(session.project().as_ref(), &p);
        assert!(session.stage(&[pick(1, 3., 4.)], &[]).is_err());
        session.keep().unwrap();
        assert_eq!(session.project(), &b);
        session.undo().unwrap();
        assert_eq!(session.project().as_ref(), &p);
        session.redo().unwrap();
        assert_eq!(session.project(), &b);
    }
}

#[test]
fn preserve_muted_sources_across_deletion_arrange_form_and_clipboard_collisions() {
    let mut edits = choices();
    edits.extend([Edit::RemoveClip { clip: 3 }, Edit::RemoveClip { clip: 4 }]);
    let p = source(true).apply(&edits, 20, &[]).unwrap().project;
    assert_eq!(p.media.len(), 3);
    let block = form::Block {
        start: 2.,
        beats: 6.,
        mute: vec![],
    };
    let idea = form::plan(&p, 20, &[block.clone(), block]).unwrap();
    let repeat = p.apply(&idea.edits, 20, &[]).unwrap().project;
    assert_eq!(repeat.tracks[0].clips.len(), 2);
    for c in &repeat.tracks[0].clips {
        assert_eq!(c.takes, p.clip(2).unwrap().1.takes);
    }
    let split = p
        .apply(
            &[Edit::Arrange {
                clips: vec![2],
                action: ClipAction::Split { beat: 6. },
            }],
            20,
            &[],
        )
        .unwrap();
    let right = split.created.clips[0];
    let bundle = ClipBundle::capture(&split.project, &[right]).unwrap();
    let dest = Session::new(source(false)).unwrap();
    let pasted = bundle.paste(&dest, 16., 1).unwrap();
    let c = pasted.project.clip(pasted.created.clips[0]).unwrap().1;
    let takes = c.takes.as_ref().unwrap();
    for (i, id) in takes.sources().enumerate() {
        assert!(id > 12);
        assert!(Arc::ptr_eq(
            pasted.project.sample(id).unwrap(),
            p.sample(11 + i as u64).unwrap()
        ));
    }
    let mut copied = (*pasted.project).clone();
    copied.number_objects();
    copied.validate().unwrap();
    assert_eq!(copied.media.len(), 6);
    let empty = p
        .apply(&[Edit::RemoveClip { clip: 2 }], 20, &[])
        .unwrap()
        .project;
    assert!(empty.media.is_empty());
}

#[test]
fn stretched_lead_and_donor_keep_their_own_sources_through_comp_form_and_paste() {
    let mut session = Session::new(source(true)).unwrap();
    for (id, sample) in [(2, 10), (3, 11)] {
        let plan = StretchRequest {
            clip: Some(id),
            semitones: 2.,
            ..Default::default()
        }
        .plan(session.project(), None)
        .unwrap();
        let rendered = Arc::new((**session.project().sample(sample).unwrap()).clone());
        plan.stage(&mut session, Author::You, Some(rendered), "Raise")
            .unwrap();
        session.keep().unwrap();
    }
    let bank = session
        .project()
        .apply(&choices(), 30, &[])
        .unwrap()
        .project;
    let lead = bank.clip(2).unwrap().1;
    let donor = bank.clip(3).unwrap().1.audio.unwrap();
    let lane = lead.takes.as_ref().unwrap().lane(1).unwrap();
    assert_eq!(lead.audio.unwrap().original.unwrap().source, 10);
    assert_eq!(donor.original.unwrap().source, 11);
    assert_eq!(lane.audio.source, donor.source);
    assert!(lane.audio.original.is_none());
    let mut nested = (*bank).clone();
    Arc::make_mut(nested.clip_mut(2).unwrap().takes.as_mut().unwrap()).lanes[0]
        .audio
        .original = donor.original;
    assert!(nested.validate().is_err());

    let p = bank
        .apply(
            &[Edit::RemoveClip { clip: 3 }, Edit::RemoveClip { clip: 4 }],
            30,
            &[],
        )
        .unwrap()
        .project;
    assert!(p.sample(11).is_none());
    let section = form::Block {
        start: 2.,
        beats: 6.,
        mute: vec![],
    };
    let idea = form::plan(&p, 30, &[section.clone(), section]).unwrap();
    let repeated = p.apply(&idea.edits, 30, &[]).unwrap().project;
    assert_eq!(repeated.tracks[0].clips.len(), 2);
    for c in &repeated.tracks[0].clips {
        assert_eq!(c.audio.unwrap().original.unwrap().source, 10);
        assert_eq!(c.takes, lead.takes);
    }
    let bundle = ClipBundle::capture(&repeated, &[repeated.tracks[0].clips[0].id]).unwrap();
    let pasted = bundle
        .paste(&Session::new(source(false)).unwrap(), 0., 1)
        .unwrap();
    let copied = pasted.project.clip(pasted.created.clips[0]).unwrap().1;
    let audio = copied.audio.unwrap();
    let stack = copied.takes.as_ref().unwrap();
    for (new, old) in [
        (audio.source, lead.audio.unwrap().source),
        (audio.original.unwrap().source, 10),
        (stack.lane(1).unwrap().audio.source, donor.source),
        (stack.lane(2).unwrap().audio.source, 12),
    ] {
        assert!(Arc::ptr_eq(
            pasted.project.sample(new).unwrap(),
            bank.sample(old).unwrap()
        ));
    }
    let mut numbered = (*pasted.project).clone();
    numbered.number_objects();
    numbered.validate().unwrap();
}

#[test]
fn malformed_lanes_and_dangling_sources_fail_closed() {
    let mut p = (*source(false).apply(&choices(), 20, &[]).unwrap().project).clone();
    for op in [
        pick(3, 3., 5.),
        pick(2, 1., 6.),
        pick(1, 5., 2.),
        edit(CompAction::Blend { ms: 0. }),
        edit(CompAction::Nudge { lane: 0, ms: 1. }),
        edit(CompAction::Add {
            take: 2,
            at: None,
            mute: false,
        }),
    ] {
        assert!(p.apply(&[op], 20, &[]).is_err());
    }
    for issue in 0..6 {
        let mut invalid = p.clone();
        let stack = Arc::make_mut(invalid.clip_mut(2).unwrap().takes.as_mut().unwrap());
        match issue {
            0 => stack.picks[0].lane = usize::MAX,
            1 => stack.lanes[0].audio.source = 456,
            2 => stack.lanes[0].seconds = f64::INFINITY,
            3 => stack.picks.reverse(),
            4 => stack.lanes[0].scale = 0.,
            _ => stack.lanes[0].audio.offset = 100.,
        }
        assert!(invalid.validate().is_err());
    }
    p.comp(2, CompAction::Nudge { lane: 1, ms: 10. }).unwrap();
    p.validate().unwrap();
}
