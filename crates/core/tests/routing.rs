use cadence_core::*;
use serde_json::{Value, json};

fn song() -> Project {
    let mut p = Project::default();
    for (i, name) in ["Kick", "Snare", "Hat", "Bass", "Room"].iter().enumerate() {
        p.tracks.push(Track {
            id: 1 + i as u64,
            name: name.to_string(),
            ..Track::default()
        });
    }
    p
}

fn changes(batch: Value) -> Vec<Edit> {
    serde_json::from_value(batch).unwrap()
}

#[test]
fn racks_belong_on_sources_even_when_bypassed_muted_or_soloed_out() {
    let mut project = song();
    project.tracks[1].muted = true;
    project.tracks[2].solo = true;
    for bypass in [false, true] {
        let rack = json!({"op":"plugin_rack","track":2,"plugins":[{
            "id":"a".repeat(64),"kind":"effect","name":"Level","bypass":bypass
        }]});
        for wire in [
            json!({"op":"output","track":1,"target":2}),
            json!({"op":"send","track":1,"target":2,"db":-12.}),
        ] {
            for (first, second) in [(&wire, &rack), (&rack, &wire)] {
                let s = Session::new(project.clone()).unwrap();
                let one = s.stage(&changes(json!([first])), &[]).unwrap();
                let s = Session::new((*one.project).clone()).unwrap();
                let err = s.stage(&changes(json!([second])), &[]).err().unwrap();
                assert!(format!("{err:#}").contains("Snare receives a bus or send"));
            }
        }
        let s = Session::new(song()).unwrap();
        s.stage(
            &changes(json!([
                rack, {"op":"duck","track":2,"sidechain":{"source":1}},
                {"op":"output","track":2,"target":3},
                {"op":"duck","track":4,"sidechain":{"source":2}}
            ])),
            &[],
        )
        .unwrap();
    }
}

#[test]
fn group_return_key_and_undo_survive_save_reorder_splice_and_renumber() {
    let p = song();
    let raw = serde_json::to_string(&p).unwrap();
    assert!(!raw.contains("routing"));
    let mut s = Session::new(serde_json::from_str(&raw).unwrap()).unwrap();
    let edits = changes(json!([
        {"op":"add_bus","id":20,"name":"Drums","tracks":[1,2,3]},
        {"op":"add_bus","id":25,"name":"Shells","tracks":[1,2]},
        {"op":"add_bus","tracks":[1,3],"return_fx":"reverb"},
        {"op":"send","track":2,"target":5,"db":-5.5,"pre":true},
        {"op":"duck","track":4,"sidechain":{"source":1}},
        {"op":"move_track","track":20,"index":0}
    ]));
    s.propose("Mix", Author::Agent, edits, &[]).unwrap();
    s.compare(Side::B).unwrap();
    assert_eq!(s.original().as_ref(), &p);
    let mixed = s.project().clone();
    assert_eq!(mixed.tracks[0].id, 20);
    assert_eq!(mixed.track(1).unwrap().routing.output, Some(25));
    assert_eq!(mixed.track(25).unwrap().routing.output, Some(20));
    assert_eq!(
        mixed.track(4).unwrap().routing.duck.unwrap().threshold_db,
        -30.
    );
    let room = mixed.track(26).unwrap();
    assert_eq!((room.gain, room.reverb, room.inserts[0].mix), (1., 0., 1.));
    assert_eq!(mixed.track(1).unwrap().routing.sends[0].target, room.id);
    s.keep().unwrap();
    s.undo().unwrap();
    assert_eq!(s.project().as_ref(), &p);
    s.redo().unwrap();
    let saved = serde_json::to_vec(s.project()).unwrap();
    let reopened = Session::new(serde_json::from_slice(&saved).unwrap()).unwrap();
    assert_eq!(reopened.project(), &mixed);
    let mut renumbered = (*mixed).clone();
    renumbered.number_objects();
    renumbered.validate().unwrap();
    let kick = renumbered
        .track(renumbered.tracks[4].routing.duck.unwrap().source)
        .unwrap();
    assert_eq!(kick.name, "Kick");
    let mut next = reopened
        .stage(
            &changes(json!([
                {"op":"remove_track","track":25},
                {"op":"remove_track","track":26},
                {"op":"remove_track","track":1}
            ])),
            &[],
        )
        .unwrap();
    assert!(next.project.track(4).unwrap().routing.duck.is_none());
    assert_eq!(next.project.track(2).unwrap().routing.output, Some(20));
    assert!(next.project.track(3).unwrap().routing.sends.is_empty());
    next.project.mix_graph().unwrap();
    next = next
        .project
        .apply(
            &changes(json!([
                {"op":"send","track":2,"target":5,"db":null},
                {"op":"output","track":2,"target":null}
            ])),
            50,
            &[],
        )
        .unwrap();
    assert!(next.project.track(2).unwrap().routing.is_empty());
}

#[test]
fn every_edge_participates_in_feedback_and_orphan_checks_before_commit() {
    let s = Session::new(song()).unwrap();
    let revision = s.revision();
    for bad in [
        json!({"op":"send","track":3,"target":1,"db":0}),
        json!({"op":"send","track":1,"target":2,"db":-6}),
        json!({"op":"duck","track":1,"sidechain":{"source":3}}),
        json!({"op":"output","track":3,"target":1}),
        json!({"op":"output","track":3,"target":3}),
        json!({"op":"send","track":2,"target":8,"db":0}),
        json!({"op":"duck","track":1,"sidechain":{"source":8}}),
        json!({"op":"output","track":3,"target":8}),
        json!({"op":"duck","track":4,"sidechain":{"source":3,"release_ms":0}}),
        json!({"op":"send","track":3,"target":4,"db":13}),
        json!({"op":"add_bus","tracks":[3,3]}),
        json!({"op":"add_bus","tracks":[1,80]}),
    ] {
        let batch = changes(json!([
            {"op":"output","track":1,"target":2},
            {"op":"send","track":2,"target":3,"db":-15}, bad
        ]));
        assert!(s.stage(&batch, &[]).is_err(), "{bad}");
        assert_eq!(s.project().as_ref(), &song());
        assert_eq!(s.revision(), revision);
    }
    let mut p = song();
    p.tracks[0].routing.sends = vec![
        MixSend {
            target: 4,
            db: 0.,
            pre: false
        };
        2
    ];
    assert!(p.validate().unwrap_err().to_string().contains("already"));
    p.tracks[0].routing.sends.clear();
    p.tracks[0].routing.duck = Some(Ducker {
        source: 2,
        attack_ms: f32::NAN,
        ..Ducker::default()
    });
    assert!(p.validate().is_err());
}

#[test]
fn solo_sources_are_separate_from_bus_and_key_only_paths() {
    let mut p = song();
    for t in &mut p.tracks {
        t.reverb = 0.;
    }
    p.tracks[0].routing.output = Some(5);
    p.tracks[1].routing.output = Some(5);
    p.tracks[1].routing.duck = Some(Ducker {
        source: 3,
        ..Ducker::default()
    });
    p.tracks[4].solo = true;
    assert_eq!(p.audible_tracks(), [true, true, false, false, true]);
    p.tracks[4].solo = false;
    p.tracks[1].solo = true;
    assert_eq!(p.audible_tracks(), [false, true, false, false, false]);
    assert!(p.mix_graph().unwrap().nodes[4].heard);
    p.tracks[4].muted = true;
    assert_eq!(p.audible_tracks(), [false; 5]);
    p.tracks[1].routing.sends.push(MixSend {
        target: 4,
        db: -12.,
        pre: true,
    });
    assert_eq!(p.audible_tracks(), [false, true, false, false, false]);
}

#[test]
fn dense_and_deep_graphs_validate_iteratively_and_count_toward_resource_limits() {
    let mut p = Project::default();
    p.tracks.resize(8192, Track::default());
    p.number_objects();
    for pair in (1..8192).rev() {
        p.tracks[pair].routing.output = Some(pair as u64);
    }
    p.validate().unwrap();
    let graph = p.mix_graph().unwrap();
    assert!(graph.receives(0));
    assert_eq!(graph.nodes[0].rank, 8191);
    p.tracks[0].routing.output = Some(8192);
    assert!(p.validate().unwrap_err().to_string().contains("feedback"));
    let fan = vec![
        MixSend {
            target: 3,
            db: -12.,
            pre: false
        };
        250
    ];
    for t in &mut p.tracks {
        t.routing.sends.clone_from(&fan);
    }
    assert!(
        p.validate()
            .unwrap_err()
            .to_string()
            .contains("Score exceeds")
    );
}
