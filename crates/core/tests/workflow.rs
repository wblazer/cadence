use cadence_core::*;
use serde_json::{Value, json};

fn batch(v: Value) -> Vec<Edit> {
    serde_json::from_value(v).unwrap()
}

fn trial(project: &Project, v: Value) -> anyhow::Result<Change> {
    project.apply(&batch(v), project.next_id(), &[])
}

#[test]
fn blank_to_chord_is_atomic_and_created_ids_are_stable() {
    let p = Project::blank("Tin foil");
    let change = trial(
        &p,
        json!([
            {"op":"add_track","id":4,"name":"Air","instrument":"pad"},
            {"op":"add_clip","track":4,"id":5,"length":8,"start":64,
            "notes":[{"start":0,"length":4,"pitch":60},{"start":0,"length":4,"pitch":67,"id":6}]},
            {"op":"patch","track":4,"patch":{"layer":"keys","tone":0.2,"mods":[
                {"source":"velocity","target":"tone","amount":-0.25}]}},
            {"op":"track","track":4,"gain":0.23}
        ]),
    )
    .unwrap();
    assert_eq!(p.tracks.len(), 1);
    assert_eq!(change.created.notes, [7, 6]);
    let q = change.project;
    assert_eq!(q.length, 72.);
    assert_eq!(q.track(4).unwrap().patch.mods.len(), 1);
    assert_eq!(q.clip(5).unwrap().1.notes[0].velocity, 0.8);
    let err = trial(
        &q,
        json!([
            {"op":"tempo","bpm":90},{"op":"move_track","track":4,"index":0},
            {"op":"transpose","clip":5,"semitones":127}
        ]),
    )
    .unwrap_err();
    assert!(format!("{err:#}").contains("MIDI"));
    assert_eq!(q.bpm, p.bpm);
    assert_eq!(q.tracks[0].id, 1);
}

#[test]
fn malformed_input_and_collisions_cannot_escape_validation() {
    let p = Project::blank("Day off");
    for bad in [
        json!({"op":"add_track","id":1}),
        json!({"op":"add_track","id":0}),
        json!({"op":"loop","start":32,"end":4}),
        json!({"op":"track","track":1,"gain":-0.1}),
        json!({"op":"patch","track":1,"patch":{"layer":"bass","clear_layer":true}}),
        json!({"op":"inserts","effects":[{"kind":"drive","mix":100}]}),
        json!({"op":"add_notes","clip":2,"notes":[{"start":15,"length":4,"pitch":60}]}),
        json!({"op":"automate","track":1,"param":"gain","points":[{"beat":4,"value":1},{"beat":3,"value":1}]}),
        json!({"op":"remove_notes","clip":2,"notes":[999]}),
        json!({"op":"add_track","id":u64::MAX}),
    ] {
        assert!(trial(&p, json!([&bad])).is_err(), "{bad:?}");
    }
    assert!(serde_json::from_value::<Edit>(json!({"op":"tempo","bpm":80,"mutes":[]})).is_err());
    assert!(
        serde_json::from_value::<Edit>(json!({"op":"patch","track":1,"patch":{"sample":{}}}))
            .is_err()
    );
}

#[test]
fn copied_split_clips_have_new_ids_and_sound_on_both_sides() {
    let p = Project::blank("Split");
    let q = trial(&p, json!([
        {"op":"add_notes","clip":2,"notes":[{"start":0,"length":6,"pitch":62},{"start":4,"length":2,"pitch":74}]},
        {"op":"split","clip":2,"id":19,"beat":4},
        {"op":"duplicate_clip","clip":2,"start":16},
        {"op":"duplicate_track","track":1}
    ])).unwrap().project;
    assert_eq!(q.note_count(), 8);
    assert_eq!(q.clip_count(), 6);
    assert_eq!(q.clip(2).unwrap().1.notes[0].length, 4.);
    let (_, right) = q.clip(19).unwrap();
    assert_eq!(right.notes[0].start, 0.);
    assert_eq!(right.notes[0].length, 2.);
    assert_ne!(right.notes[0].id, q.clip(2).unwrap().1.notes[0].id);
    q.validate().unwrap();
}

#[test]
fn continuous_curves_hold_at_the_ends_and_interpolate_inside() {
    let p = Project::blank("Lines");
    let q = trial(
        &p,
        json!([{"op":"automate","track":1,"param":"pan",
        "points":[{"beat":1,"value":-1},{"beat":5,"value":1}]}]),
    )
    .unwrap()
    .project;
    let t = &q.tracks[0];
    assert_eq!(t.value_at(Param::Pan, 0.), -1.);
    assert_eq!(t.value_at(Param::Pan, 3.), 0.);
    assert_eq!(t.value_at(Param::Pan, 9.), 1.);
    assert_eq!(t.value_at(Param::Tone, 2.), t.patch.tone);
}

#[test]
fn compare_is_transient_keep_is_one_undo_and_intervening_changes_win() {
    let mut s = Session::new(Project::blank("Morning")).unwrap();
    let r = s.revision();
    let edits = batch(json!([
        {"op":"tempo","bpm":96},{"op":"patch","track":1,"patch":{"layer":"bell"}}
    ]));
    s.propose("Glass", Author::Agent, edits.clone(), &[])
        .unwrap();
    assert!(s.undoable().is_none());
    assert!(!s.dirty());
    assert_eq!(s.project().bpm, 96.);
    assert_eq!(s.revision(), r + 1);
    assert!(s.stage(&edits, &[]).is_err());
    for side in [Side::A, Side::B, Side::A] {
        s.compare(side).unwrap();
    }
    assert_eq!(s.revision(), r + 1);
    assert_eq!(s.project().bpm, 112.);
    s.keep().unwrap();
    assert_eq!(s.history().count(), 1);
    assert!(s.dirty());
    assert_eq!(s.project().bpm, 96.);
    assert_eq!(s.undo().unwrap(), "Glass");
    assert_eq!(s.project().bpm, 112.);
    assert!(!s.dirty());
    s.redo().unwrap();
    assert_eq!(s.project().tracks[0].patch.layer, Some(Instrument::Bell));
    s.undo().unwrap();
    s.propose("Again", Author::Agent, edits, &[]).unwrap();
    let stale = Request {
        command: Command::Keep,
        if_revision: Some(s.revision()),
    };
    s.compare(Side::A).unwrap();
    let change = s.stage(&[Edit::Tempo { bpm: 127. }], &[]).unwrap();
    s.commit("Tempo", Author::You, change.project).unwrap();
    assert!(s.variation().is_none());
    assert!(s.check_revision(&stale).is_err());
    assert!(s.keep().is_err());
    assert_eq!(s.project().bpm, 127.);
    assert!(s.redoable().is_none());
}

#[test]
fn a_new_proposal_is_not_a_stale_clients_old_take() {
    let mut s = Session::new(Project::blank("Time")).unwrap();
    s.propose("A", Author::Agent, vec![Edit::Tempo { bpm: 126. }], &[])
        .unwrap();
    let req = Request {
        command: Command::Keep,
        if_revision: Some(s.revision()),
    };
    s.discard().unwrap();
    s.propose("B", Author::Agent, vec![Edit::Tempo { bpm: 115. }], &[])
        .unwrap();
    assert!(s.check_revision(&req).is_err());
    assert_eq!(s.original().bpm, 112.);
}

#[test]
fn every_factory_song_and_preset_meets_the_live_contract() {
    for q in library::songs() {
        q.validate().unwrap_or_else(|e| panic!("{}: {e:#}", q.name));
        assert!(q.note_count() > 0);
    }
    for (name, p) in library::presets() {
        p.validate().unwrap_or_else(|e| panic!("{name}: {e:#}"));
    }
}
