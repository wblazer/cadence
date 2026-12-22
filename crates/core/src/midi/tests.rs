use super::*;
use crate::{Author, Edit, Session};
use serde_json::json;

fn apply(p: &Project, edits: serde_json::Value) -> Project {
    let ops: Vec<Edit> = serde_json::from_value(edits).unwrap();
    (*p.apply(&ops, p.next_id(), &[]).unwrap().project).clone()
}

#[test]
fn expression_and_learn_share_the_song_and_history_memory_budget() {
    let p = Project::blank("Keyboard");
    let bytes = p.resources().score;
    let p = apply(
        &p,
        json!([
            {"op":"midi_learn","track":1,"channel":2,"cc":21,"param":"tone"},
            {"op":"performance","clip":2,"points":[
                {"beat":0,"state":{"pressure":45}}, {"beat":0.5,"state":{}}
            ]}
        ]),
    );
    assert_eq!(
        p.resources().score - bytes,
        size_of::<MidiMapping>() + 2 * size_of::<PerformancePoint>()
    );
}

#[test]
fn empty_defaults_are_absent_and_bindings_survive_a_round_trip() {
    let p = Project::blank("Controller");
    let bytes = serde_json::to_string(&p).unwrap();
    assert!(!bytes.contains("\"midi\"") && !bytes.contains("\"performance\""));
    let p = apply(
        &p,
        json!([
            {"op":"midi_route","track":1,"channel":16,"clip":2},
            {"op":"midi_learn","track":1,"channel":3,"cc":4,"param":"tone"},
            {"op":"midi_learn","track":1,"channel":3,"cc":4,"param":"gain"},
            {"op":"midi_learn","track":1,"channel":3,"cc":7,"param":"gain"},
            {"op":"performance","clip":2,"points":[{"beat":0,"state":{"bend":-8192}}]}
        ]),
    );
    assert_eq!(p.midi.mappings.len(), 1);
    assert_eq!(p.midi.mappings[0].cc, 7);
    let reopened: Project = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    reopened.validate().unwrap();
    assert_eq!(reopened, p);
    let p = apply(
        &p,
        json!([{"op":"midi_learn","channel":3,"cc":7},{"op":"remove_clip","clip":2}]),
    );
    assert!(p.midi.mappings.is_empty());
    assert_eq!(p.midi.clip, None);
    assert_eq!(p.midi.track, Some(1));
    let p = apply(&p, json!([{"op":"remove_track","track":1}]));
    assert_eq!(p.midi.track, None);
}

#[test]
fn invalid_routes_learn_and_expression_are_rejected_atomically() {
    let p = Project::blank("Safe");
    for op in [
        json!({"op":"midi_route","channel":0}),
        json!({"op":"midi_route","track":5}),
        json!({"op":"midi_route","clip":2}),
        json!({"op":"midi_learn","channel":17,"cc":4}),
        json!({"op":"midi_learn","channel":1,"cc":64,"track":1,"param":"pan"}),
        json!({"op":"midi_learn","channel":1,"cc":7,"track":1}),
        json!({"op":"performance","clip":2,"points":[{"beat":0,"state":{"bend":8192}}]}),
        json!({"op":"performance","clip":2,"points":[{"beat":0,"state":{"brightness":128}}]}),
        json!({"op":"performance","clip":2,"points":[{"beat":2,"state":{}},{"beat":2,"state":{}}]}),
    ] {
        let edit = serde_json::from_value(op.clone()).unwrap();
        assert!(p.apply(&[edit], 3, &[]).is_err(), "{op}");
    }
}

#[test]
fn expression_chases_at_splits_moves_duplicates_and_trims() {
    let p = apply(
        &Project::blank("Chase"),
        json!([
            {"op":"performance","clip":2,"points":[{"beat":1,"state":{"modulation":90}},{"beat":6,"state":{"expression":10}}]},
            {"op":"split","clip":2,"beat":4,"id":4},
            {"op":"duplicate_clip","clip":4,"id":5,"start":20},
            {"op":"clip","clip":4,"start":9,"length":1}
        ]),
    );
    assert_eq!(p.clip(2).unwrap().1.performance.len(), 1);
    let right = p.clip(4).unwrap().1;
    assert_eq!(right.expression_at(0.).modulation, 90);
    assert_eq!(right.performance.len(), 1);
    assert_eq!(p.clip(5).unwrap().1.expression_at(2.).expression, 10);
}

#[test]
fn one_undo_per_sweep_never_absorbs_an_intervening_edit() {
    let mut s = Session::new(Project::blank("Sweep")).unwrap();
    let start = s.project().clone();
    let mut prev = None;
    let turn = |value| serde_json::from_value(json!({"op":"track","track":1,"pan":value})).unwrap();
    for value in 1..=50 {
        s.move_controller(&[turn(value as f32 / 100.)], prev)
            .unwrap();
        prev = Some(s.revision());
    }
    assert_eq!(s.history().count(), 1);
    let sweep = s.project().clone();
    let agent = s.stage(&[Edit::Master { gain: 0.2 }], &[]).unwrap().project;
    s.commit("Balance", Author::Agent, agent.clone()).unwrap();
    s.move_controller(&[turn(1.)], prev).unwrap();
    s.undo().unwrap();
    assert_eq!(s.project(), &agent);
    s.undo().unwrap();
    assert_eq!(s.project(), &sweep);
    s.undo().unwrap();
    assert_eq!(s.project(), &start);
}

#[test]
fn form_chases_expression_across_repeated_cuts() {
    let p = apply(
        &Project::blank("Repeat"),
        json!([
            {"op":"add_notes","clip":2,"notes":[{"start":4,"length":4,"pitch":64,"velocity":0.7}]},
            {"op":"performance","clip":2,"points":[{"beat":2,"state":{"bend":4096}},{"beat":5,"state":{}}]}
        ]),
    );
    let block = crate::form::Block {
        start: 4.,
        beats: 4.,
        mute: vec![],
    };
    let plan = crate::form::plan(&p, p.next_id(), &[block.clone(), block]).unwrap();
    let change = p.apply(&plan.edits, p.next_id(), &[]).unwrap();
    let clips = &change.project.tracks[0].clips;
    assert_eq!(clips.len(), 2);
    for clip in clips {
        assert_eq!(clip.expression_at(0.).bend, 4096);
        assert_eq!(clip.expression_at(1.2).bend, 0);
    }
}
