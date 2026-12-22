use cadence_core::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn audio(n: usize) -> Arc<Sample> {
    Arc::new(Sample {
        name: "Plucked glass".into(),
        sample_rate: 8000,
        disk: None,
        frames: vec![[0.2, -0.1]; n],
    })
}

fn project() -> Project {
    let mut p = Project::blank("Glass");
    p.bpm = 120.;
    p.media.push(Media {
        id: 3,
        sample: audio(24000),
    });
    let c = &mut p.tracks[0].clips[0];
    c.length = 4.;
    c.audio = Some(AudioRegion {
        source: 3,
        offset: 0.25,
        gain: 0.7,
        speed: 1.25,
        reverse: true,
        fade_in: 1.3,
        fade_out: 0.18,
        ..Default::default()
    });
    p.validate().unwrap();
    p
}

fn plan(p: &Project, v: Value) -> StretchPlan {
    serde_json::from_value::<StretchRequest>(v)
        .unwrap()
        .plan(p, Some(2))
        .unwrap()
}

#[test]
fn pins_land_on_the_conductor_and_pitch_only_never_quantizes() {
    let mut p = project();
    p.conductor = Conductor::new(
        vec![
            TempoPoint {
                beat: 4.,
                bpm: 160.,
                ramp: true,
            },
            TempoPoint {
                beat: 5.,
                bpm: 100.,
                ramp: false,
            },
        ],
        vec![MeterPoint {
            beat: 4.,
            numerator: 7,
            denominator: 8,
        }],
    )
    .unwrap();
    p.validate().unwrap();
    let fit = plan(&p, json!({"bars":2}));
    assert_eq!(fit.beats, 7.5);
    assert_eq!(fit.seconds, p.seconds_at(7.5));
    assert_eq!(fit.pitch, 0.);
    for at in [0., 0.375, 1., 3.25, 4., 4.75, 5., 6., 7.5] {
        assert!((fit.position(&p, p.seconds_at(at) / fit.seconds) - at / fit.beats).abs() < 1e-10);
    }
    let pinned = plan(
        &p,
        json!({"beats":6,"anchors":[{"seconds":0.8,"beat":2.25}]}),
    );
    assert!(
        (pinned.position(&p, p.seconds_at(2.25) / pinned.seconds) * pinned.before - 0.8).abs()
            < 1e-10
    );
    let pitch = plan(&p, json!({"semitones":-3.5}));
    assert_eq!(pitch.beats, 4.);
    assert_eq!(pitch.seconds, p.duration(0., 4.));
    assert_eq!(pitch.position(&p, 0.125), 0.125);
    let absolute = plan(&p, json!({"seconds":1.85}));
    assert!((absolute.beats - p.beat_at(1.85)).abs() < 1e-9);
    assert_eq!(absolute.position(&p, 0.125), 0.125);
}

#[test]
fn original_survives_repeated_edits_keep_undo_save_reopen_and_restore() {
    let p = project();
    let mut s = Session::new(p.clone()).unwrap();
    let first = plan(&p, json!({"beats":2,"semitones":-2}));
    first
        .stage(&mut s, Author::Agent, Some(audio(10000)), "Pitch")
        .unwrap();
    assert_eq!(s.project().media.len(), 2);
    assert_eq!(s.project().clip(2).unwrap().1.audio.unwrap().fade_in, 1.);
    s.compare(Side::A).unwrap();
    assert_eq!(s.project().as_ref(), &p);
    s.keep().unwrap();
    s.undo().unwrap();
    assert_eq!(s.project().as_ref(), &p);
    s.redo().unwrap();
    let second = plan(s.project(), json!({"beats":5,"semitones":7}));
    assert_eq!(second.input.source, 3);
    assert_eq!(second.pitch, 5.);
    second
        .stage(&mut s, Author::You, Some(audio(25000)), "Tune again")
        .unwrap();
    s.keep().unwrap();
    assert_eq!(s.project().media.len(), 2);
    assert_eq!(s.project().clip(2).unwrap().1.audio.unwrap().source, 5);
    let data = serde_json::to_vec(s.project()).unwrap();
    let mut s = Session::new(serde_json::from_slice(&data).unwrap()).unwrap();
    let restore = plan(s.project(), json!({"restore":true}));
    restore.stage(&mut s, Author::You, None, "Restore").unwrap();
    assert_eq!(s.project().as_ref(), &p);
    s.discard().unwrap();
    assert_eq!(s.project().media.len(), 2);
}

#[test]
fn cuts_are_reprocessed_as_heard_and_dangling_links_are_rejected() {
    let p = project();
    let mut s = Session::new(p.clone()).unwrap();
    let fit = plan(&p, json!({"beats":5}));
    fit.stage(&mut s, Author::You, Some(audio(25000)), "Fit")
        .unwrap();
    s.keep().unwrap();
    let edits = vec![Edit::Split {
        clip: 2,
        id: Some(8),
        beat: 2.5,
    }];
    let cut = s.stage(&edits, &[]).unwrap().project;
    s.commit("Split", Author::You, cut).unwrap();
    let mut p = (**s.project()).clone();
    p.number_objects();
    p.validate().unwrap();
    assert_eq!(p.media.len(), 2);
    for c in &p.tracks[0].clips {
        let a = c.audio.unwrap();
        assert_eq!(a.original.unwrap().source, p.media[0].id);
        let time = plan(&p, json!({"clip":c.id,"seconds":1.5}));
        assert_eq!(time.input.source, a.source);
        assert!(time.original.linear_pitch.is_none());
    }
    p.tracks[0].clips[0]
        .audio
        .as_mut()
        .unwrap()
        .original
        .as_mut()
        .unwrap()
        .source = 99;
    assert!(p.validate().is_err());
}

#[test]
fn invalid_or_ambiguous_requests_cannot_stage() {
    let p = project();
    for v in [
        json!({}),
        json!({"bars":0}),
        json!({"clip":99}),
        json!({"seconds":3,"bars":1}),
        json!({"seconds":-1}),
        json!({"seconds":10}),
        json!({"restore":true}),
        json!({"semitones":25}),
        json!({"beats":4,"anchors":[{"seconds":1,"beat":3.95}]}),
        json!({"beats":4,"anchors":[{"seconds":1,"beat":3},{"seconds":1.5,"beat":2}]}),
    ] {
        assert!(
            serde_json::from_value::<StretchRequest>(v.clone())
                .unwrap()
                .plan(&p, Some(2))
                .is_err(),
            "{v}"
        );
    }
    assert!(serde_json::from_value::<Command>(json!({"op":"stretch","pitch":3})).is_err());
    assert!(
        serde_json::from_value::<Command>(json!({"op":"stretch","clip":2,"semitones":1}))
            .unwrap()
            .requires_revision()
    );
    assert!(Command::CancelStretch { job: 3 }.requires_revision());
}

#[test]
fn filtered_sampler_notes_keep_their_source_and_restoring_a_split_recalls_the_full_window() {
    let mut p = project();
    p.tracks[0].patch.instrument = Instrument::Sampler;
    let a = p.tracks[0].clips[0].audio.as_mut().unwrap();
    a.fade_in_range = [0.25, 0.95];
    a.fade_out_range = [0.1, 0.7];
    let extra: Edit = serde_json::from_value(json!({
        "op":"add_clip","track":1,"start":5,"length":1,
        "notes":[{"start":0,"length":0.25,"pitch":69}]
    }))
    .unwrap();
    let baseline = p.apply(&[extra], p.next_id(), &[]).unwrap().project;
    let mut s = Session::new((*baseline).clone()).unwrap();
    let fit = plan(s.project(), json!({"beats":2}));
    fit.stage(&mut s, Author::You, Some(audio(10000)), "Fit")
        .unwrap();
    s.keep().unwrap();
    assert_eq!(s.project().tracks[0].key_source(), Some(3));
    let cut = s
        .stage(
            &[Edit::Split {
                clip: 2,
                beat: 0.75,
                id: None,
            }],
            &[],
        )
        .unwrap();
    let right = cut.created.clips[0];
    s.commit("Cut", Author::You, cut.project).unwrap();
    let request = plan(s.project(), json!({"clip":right,"restore":true}));
    request.stage(&mut s, Author::You, None, "Restore").unwrap();
    let restored = s.project().clip(right).unwrap().1;
    assert_eq!(restored.audio, baseline.clip(2).unwrap().1.audio);
    assert_eq!(restored.start, 0.75);
    assert_eq!(restored.length, 4.);
    assert_eq!(s.project().media.len(), 2);
    assert!(
        s.project()
            .clip(2)
            .unwrap()
            .1
            .audio
            .unwrap()
            .original
            .is_some()
    );
    s.discard().unwrap();
    assert_eq!(s.project().clip(right).unwrap().1.length, 1.25);
}

#[test]
fn missing_sidecars_cannot_become_a_silent_take() {
    let p = project();
    let mut s = Session::new(p.clone()).unwrap();
    plan(&p, json!({"beats":5}))
        .stage(&mut s, Author::You, Some(audio(25000)), "Fit")
        .unwrap();
    s.keep().unwrap();
    for missing in [0, 1] {
        let mut p = (**s.project()).clone();
        let sample = Arc::make_mut(&mut p.media[missing].sample);
        sample.disk = Some(
            serde_json::from_value(json!({
                "id": "a".repeat(32), "frames": sample.frames.len(), "crc32": 0
            }))
            .unwrap(),
        );
        sample.frames.clear();
        p.validate().unwrap();
        for v in [json!({"semitones":3}), json!({"restore":true})] {
            let request: StretchRequest = serde_json::from_value(v).unwrap();
            let err = request.plan(&p, Some(2)).err().unwrap();
            assert!(err.to_string().contains("Relink"));
        }
    }
}

#[test]
fn grouped_paste_remaps_both_sources_even_if_document_ids_collide() {
    let p = project();
    let mut donor = Session::new(p.clone()).unwrap();
    plan(&p, json!({"beats":5,"semitones":3}))
        .stage(&mut donor, Author::You, Some(audio(25000)), "Fit")
        .unwrap();
    donor.keep().unwrap();
    let copied = ClipBundle::capture(donor.project(), &[2]).unwrap();
    let mut destination = Session::new(project()).unwrap();
    let change = copied.paste(&destination, 7., 1).unwrap();
    let id = change.created.clips[0];
    destination
        .commit("Paste", Author::You, change.project)
        .unwrap();
    let pasted = destination.project().clip(id).unwrap().1.audio.unwrap();
    let old = pasted.original.unwrap().source;
    assert_ne!(old, 3);
    assert_ne!(old, pasted.source);
    assert_eq!(destination.project().media.len(), 3);
    assert!(Arc::ptr_eq(
        destination.project().sample(old).unwrap(),
        donor.project().sample(3).unwrap()
    ));
    let restore = plan(destination.project(), json!({"clip":id,"restore":true}));
    restore
        .stage(&mut destination, Author::You, None, "Restore")
        .unwrap();
    let restored = destination.project().clip(id).unwrap().1;
    assert_eq!(restored.start, 7.);
    assert_eq!(restored.audio.unwrap().source, old);
    assert_eq!(destination.project().media.len(), 2);
}
