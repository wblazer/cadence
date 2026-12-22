use cadence_core::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn song() -> Project {
    let mut p = Project::blank("Field tape");
    p.bpm = 120.;
    p.loop_end = p.length;
    p.media.push(Media {
        id: 3,
        sample: Arc::new(Sample {
            disk: None,
            name: "Reeds".into(),
            sample_rate: 8000,
            frames: vec![[0.42, -0.25]; 16000],
        }),
    });
    p.tracks[0].clips[0].length = 4.;
    p.tracks[0].clips[0].audio = Some(AudioRegion {
        source: 3,
        ..Default::default()
    });
    p.validate().unwrap();
    p
}

fn edit(v: Value) -> Edit {
    serde_json::from_value(v).unwrap()
}

fn updated(p: &Project, v: Value) -> Arc<Project> {
    p.apply(&[edit(v)], p.next_id(), &[]).unwrap().project
}

#[test]
fn old_note_projects_and_audio_sources_round_trip_without_pcm_duplication() {
    let blank = serde_json::to_value(Project::blank("Tape")).unwrap();
    assert!(blank.get("media").is_none());
    assert!(blank["tracks"][0]["clips"][0].get("audio").is_none());
    let p = song();
    assert_eq!(p.next_id(), 4);
    let mut b = (*updated(&p, json!({"op":"duplicate_clip","clip":2}))).clone();
    assert_eq!(b.sample_frames(), 16000);
    assert!(Arc::ptr_eq(p.sample(3).unwrap(), b.sample(3).unwrap()));
    assert_eq!(b.clip(4).unwrap().1.audio.unwrap().source, 3);
    b.number_objects();
    b.validate().unwrap();
    assert_eq!(b.tracks[0].clips[1].audio.unwrap().source, 4);
    let data = serde_json::to_string(&b).unwrap();
    assert_eq!(data.matches("pcm_f32le").count(), 1);
    let restored: Project = serde_json::from_str(&data).unwrap();
    restored.validate().unwrap();
    assert_eq!(b, restored);
}

#[test]
fn trim_speed_and_tempo_keep_a_source_window_and_extend_a_whole_song_loop() {
    let p = updated(
        &song(),
        json!({"op":"clip","clip":2,"start":60,"length":2,"audio":{"offset":0.25,"gain":1.3,"fade_in":0.2,"fade_out":0.4}}),
    );
    let p = updated(&p, json!({"op":"clip","clip":2,"audio":{"speed":0.25}}));
    assert_eq!(p.clip(2).unwrap().1.length, 8.);
    assert_eq!((p.length, p.loop_end), (68., 68.));
    let p = updated(&p, json!({"op":"tempo","bpm":180}));
    let c = p.clip(2).unwrap().1;
    assert_eq!(c.length, 12.);
    assert_eq!(c.audio.unwrap().end(c.length, p.bpm), 1.25);
    assert_eq!(p.loop_end, 72.);
    let p = updated(&p, json!({"op":"clip","clip":2,"audio":{"reverse":true}}));
    let p = updated(&p, json!({"op":"clip","clip":2,"length":3}));
    let a = p.clip(2).unwrap().1.audio.unwrap();
    assert_eq!(a.offset, 1.);
    assert_eq!((a.gain, a.fade_in, a.fade_out), (1.3, 0.2, 0.4));
}

#[test]
fn moving_an_earlier_region_does_not_replace_the_sample_on_the_keys() {
    let mut project = song();
    project.tracks[0].patch.instrument = Instrument::Sampler;
    project.media.push(Media {
        id: 4,
        sample: Arc::new(Sample {
            disk: None,
            name: "Doorbell".into(),
            sample_rate: 8000,
            frames: vec![[0.1, 0.5]; 8000],
        }),
    });
    project.tracks[0].clips.push(Clip {
        name: "Second take".into(),
        start: 6.,
        length: 2.,
        id: 5,
        audio: Some(AudioRegion {
            source: 4,
            ..Default::default()
        }),
        ..Default::default()
    });
    project.validate().unwrap();
    let moved = updated(&project, json!({"op":"clip","clip":2,"start":8.0}));
    assert_eq!(moved.tracks[0].clips[0].id, 5);
    assert_eq!(moved.tracks[0].key_source(), Some(3));
    assert_eq!(moved.sampler(&moved.tracks[0]).unwrap().name, "Reeds");
    let line = updated(
        &moved,
        json!({"op":"add_clip","track":1,"start":12.0,"length":4.,
        "notes":[{"start":0.,"length":1.,"pitch":60,"velocity":0.75}]}),
    );
    let kept = updated(&line, json!({"op":"remove_clip","clip":2}));
    assert_eq!(kept.media.len(), 2);
    assert_eq!(kept.tracks[0].key_source(), Some(3));
    let serialized = serde_json::to_vec(kept.as_ref()).unwrap();
    let mut restored: Project = serde_json::from_slice(&serialized).unwrap();
    restored.number_objects();
    restored.validate().unwrap();
    assert_eq!(restored.sampler(&restored.tracks[0]).unwrap().name, "Reeds");
    let switched = updated(
        &kept,
        json!({"op":"patch","track":1,"patch":{"sample_source":4}}),
    );
    assert_eq!(switched.tracks[0].key_source(), Some(4));
    assert_eq!(switched.media.len(), 1);
    assert_eq!(
        switched.sampler(&switched.tracks[0]).unwrap().name,
        "Doorbell"
    );
    assert!(
        switched
            .apply(
                &[edit(
                    json!({"op":"patch","track":1,"patch":{"sample_source":999}})
                )],
                12,
                &[]
            )
            .is_err()
    );
    let dropped = updated(&moved, json!({"op":"remove_clip","clip":2}));
    assert_eq!(dropped.media.len(), 1);
    assert_eq!(dropped.tracks[0].key_source(), Some(4));
}

#[test]
fn split_move_delete_and_undo_share_one_stereo_source() {
    for reverse in [false, true] {
        let mut p = song();
        p.tracks.push(Track {
            id: 4,
            name: "Echo".into(),
            ..Default::default()
        });
        let mut s = Session::new(p).unwrap();
        let edits = vec![
            edit(
                json!({"op":"clip","clip":2,"audio":{"reverse":reverse,"fade_in":0.05,"fade_out":0.1}}),
            ),
            edit(json!({"op":"split","clip":2,"beat":1,"id":5})),
            edit(json!({"op":"clip","clip":5,"track":4})),
        ];
        s.propose("Splice", Author::Agent, edits, &[]).unwrap();
        let a = s.project().clip(2).unwrap().1.audio.unwrap();
        let (track, right) = s.project().clip(5).unwrap();
        let b = right.audio.unwrap();
        assert_eq!(track.id, 4);
        assert_eq!(
            (a.offset, b.offset),
            if reverse { (1.5, 0.) } else { (0., 0.5) }
        );
        assert_eq!(
            (a.fade_in, a.fade_out, b.fade_in, b.fade_out),
            (0.05, 0., 0., 0.1)
        );
        s.compare(Side::A).unwrap();
        assert!(s.project().clip(5).is_none());
        s.keep().unwrap();
        s.undo().unwrap();
        assert_eq!(s.project().clip_count(), 1);
        s.redo().unwrap();
        let remaining = updated(s.project(), json!({"op":"remove_clip","clip":2}));
        assert_eq!(remaining.sample_frames(), 16000);
        let empty = updated(&remaining, json!({"op":"remove_clip","clip":5}));
        assert!(empty.media.is_empty());
        s.commit("Clear tape", Author::You, empty).unwrap();
        s.undo().unwrap();
        assert_eq!(s.project().sample_frames(), 16000);
    }
}

#[test]
fn sliced_source_can_be_placed_at_a_new_beat_without_stretching_it_again() {
    let p = song();
    for reverse in [true, false] {
        let source = AudioRegion {
            source: 3,
            reverse,
            gain: 0.8,
            speed: 1.5,
            offset: 0.25,
            fade_in: 0.9,
            fade_out: 0.8,
            ..Default::default()
        };
        let slice = source.slice(0.1, 0.7, 1.);
        let edits = [
            edit(json!({"op":"add_clip","track":1,"id":4,"start":7,"length":1.2})),
            edit(json!({"op":"clip","clip":4,"audio":AudioUpdate::from_region(slice)})),
        ];
        let placed = p.apply(&edits, 4, &[]).unwrap().project;
        let clip = placed.clip(4).unwrap().1;
        assert_eq!(clip.length, 1.2);
        assert_eq!(clip.audio, Some(slice));
        assert!((slice.offset - if reverse { 0.7 } else { 0.4 }).abs() < 1e-12);
        for i in 0..=60 {
            let t = i as f64 / 100.;
            assert!((slice.gain_at(t, 0.6 - t) - source.gain_at(0.1 + t, 0.9 - t)).abs() < 1e-6);
        }
        let trim = updated(
            &placed,
            json!({"op":"clip","clip":4,"audio":{"fade_in":0.12}}),
        );
        let reset = trim.clip(4).unwrap().1.audio.unwrap();
        assert_eq!(reset.fade_in_range, [0., 1.]);
        assert_eq!(reset.fade_out_range, slice.fade_out_range);
        assert!(
            placed
                .apply(
                    &[edit(
                        json!({"op":"clip","clip":4,"audio":{"fade_in_range":[1.,0.2]}})
                    )],
                    5,
                    &[]
                )
                .is_err()
        );
    }
}

#[test]
fn malformed_references_and_note_commands_fail_atomically() {
    let p = song();
    for audio in [
        json!({"offset": -0.001}),
        json!({"offset": 0.001}),
        json!({"source": 2}),
        json!({"speed": 4.1}),
        json!({"speed": 0.24}),
        json!({"gain": -0.1}),
        json!({"gain": 2.1}),
        json!({"fade_in": 2.1}),
        json!({"fade_out": -0.1}),
    ] {
        assert!(
            p.apply(&[edit(json!({"op":"clip","clip":2,"audio":audio}))], 4, &[])
                .is_err()
        );
    }
    assert!(
        p.apply(
            &[edit(json!({"op":"quantize","clip":2,"grid":0.25}))],
            4,
            &[]
        )
        .is_err()
    );
    let mut bad = p.clone();
    bad.media[0].id = 1;
    assert!(bad.validate().is_err());
    let mut bad = p.clone();
    bad.tracks[0].clips.clear();
    assert!(bad.validate().is_err());
    assert_eq!(p, song());
}
