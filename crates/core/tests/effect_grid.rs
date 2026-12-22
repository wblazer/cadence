use cadence_core::{Author, Edit, Patch, PatchUpdate, Project, Session, Side};
use serde_json::json;

fn effect(patch: PatchUpdate) -> Edit {
    Edit::Patch { track: 1, patch }
}

#[test]
fn optional_effect_survives_comparison_save_and_undo() {
    let before = Project::blank("Waves");
    let old = json!(before.tracks[0].patch);
    assert!(old.get("fx_graph").is_none() && old.get("fx_wet").is_none());
    let old: Patch = serde_json::from_value(old).unwrap();
    assert_eq!(old.fx_wet, 1.);
    assert_eq!(old, before.tracks[0].patch);
    let mut session = Session::new(before.clone()).unwrap();
    let (_, graph) = cadence_grid::effect_presets().remove(0);
    let patch = PatchUpdate {
        fx_graph: Some(graph.clone()),
        fx_wet: Some(0.72),
        ..Default::default()
    };
    session
        .propose("Wet room", Author::Agent, vec![effect(patch)], &[])
        .unwrap();
    assert_eq!(
        session.project().tracks[0].patch.fx_graph.as_deref(),
        Some(&graph)
    );
    session.compare(Side::A).unwrap();
    assert_eq!(**session.project(), before);
    session.keep().unwrap();
    let bytes = serde_json::to_vec(session.project()).unwrap();
    let saved: Project = serde_json::from_slice(&bytes).unwrap();
    saved.validate().unwrap();
    assert_eq!(saved.tracks[0].patch.fx_wet, 0.72);
    assert_eq!(saved.tracks[0].patch.fx_graph.as_deref(), Some(&graph));
    let muted = saved
        .apply(
            &[effect(PatchUpdate {
                fx_wet: Some(0.),
                ..Default::default()
            })],
            saved.next_id(),
            &[],
        )
        .unwrap()
        .project;
    assert_eq!(muted.tracks[0].patch.fx_graph.as_deref(), Some(&graph));
    let dry = muted
        .apply(
            &[effect(PatchUpdate {
                clear_fx_graph: Some(true),
                ..Default::default()
            })],
            muted.next_id(),
            &[],
        )
        .unwrap()
        .project;
    assert!(dry.tracks[0].patch.fx_graph.is_none());
    session.undo().unwrap();
    assert_eq!(**session.project(), before);
}

#[test]
fn rejects_wrong_grid_role_both_actions_and_invalid_mix() {
    let p = Project::blank("Boundaries");
    let (_, graph) = cadence_grid::effect_presets().remove(0);
    for update in [
        PatchUpdate {
            graph: Some(graph.clone()),
            ..Default::default()
        },
        PatchUpdate {
            fx_graph: Some(graph),
            clear_fx_graph: Some(true),
            ..Default::default()
        },
        PatchUpdate {
            fx_wet: Some(-0.1),
            ..Default::default()
        },
        PatchUpdate {
            fx_wet: Some(1.1),
            ..Default::default()
        },
        PatchUpdate {
            fx_wet: Some(f32::NAN),
            ..Default::default()
        },
    ] {
        assert!(p.apply(&[effect(update)], p.next_id(), &[]).is_err());
    }
}
