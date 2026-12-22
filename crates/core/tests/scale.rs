use cadence_core::*;
use serde_json::json;

#[test]
fn large_arrangement_edits_keep_identity_and_undo_across_a_saved_variation() {
    let mut s = Session::new(Project::blank("Big band")).unwrap();
    let edits: Vec<_> = (0..768)
        .map(|i| Edit::AddTrack {
            id: None,
            name: Some(format!("Chair {}", i + 2)),
            instrument: None,
            color: None,
        })
        .collect();
    let change = s.stage(&edits, &[]).unwrap();
    assert_eq!(change.created.tracks.len(), 768);
    assert_eq!(change.project.tracks[256].color, 6);
    let id = change.project.tracks[767].id;
    s.commit("Chairs", Author::You, change.project).unwrap();
    let original = s.project().clone();
    let edits = serde_json::from_value(json!([
        {"op":"duplicate_track","track":1},
        {"op":"move_track","track":id,"index":533},
        {"op":"remove_track","track":1},
        {"op":"track","track":id,"solo":true,"pan":0.95},
        {"op":"automate","track":id,"param":"gain","points":[{"beat":1,"value":0.75}]},
        {"op":"add_clip","track":id,"start":0,"length":8,
         "notes":[{"start":1,"length":2,"pitch":62}]}
    ]))
    .unwrap();
    s.propose("Feature", Author::Agent, edits, &[]).unwrap();
    s.compare(Side::B).unwrap();
    let changed = s.project().clone();
    assert_eq!(s.original(), &original);
    let t = &changed.tracks[532];
    assert_eq!(t.id, id);
    assert!(t.solo);
    assert_eq!(t.value_at(Param::Gain, 2.), 0.75);
    assert_eq!(t.clips[0].notes[0].pitch, 62);
    s.keep().unwrap();
    assert!(s.undoable().unwrap().tracks.contains(&id));
    s.undo().unwrap();
    assert_eq!(&original, s.project());
    s.redo().unwrap();
    assert_eq!(&changed, s.project());
    let saved = serde_json::to_vec(s.project()).unwrap();
    let reopened = Session::new(serde_json::from_slice(&saved).unwrap()).unwrap();
    assert_eq!(reopened.project(), &changed);
}

#[test]
fn delay_buffers_are_preflighted_atomically_without_limiting_empty_tracks() {
    let mut p = Project::blank("Room");
    p.tracks.resize(8192, Track::default());
    p.number_objects();
    let s = Session::new(p).unwrap();
    let edits: Vec<_> = s
        .project()
        .tracks
        .iter()
        .take(40)
        .map(|t| Edit::Inserts {
            track: Some(t.id),
            effects: vec![Effect::new(EffectKind::Delay); MAX_INSERTS],
        })
        .collect();
    let before = s.revision();
    assert!(s.stage(&edits[..32], &[]).is_ok());
    let error = s.stage(&edits, &[]).unwrap_err().to_string();
    assert!(error.contains("shared Delay"), "{error}");
    assert!(s.project().tracks.iter().all(|t| t.inserts.is_empty()));
    assert_eq!(s.revision(), before);
    let mut oversized = Project::default();
    oversized.tracks.resize(
        40,
        Track {
            inserts: vec![Effect::new(EffectKind::Delay); MAX_INSERTS],
            ..Track::default()
        },
    );
    oversized.number_objects();
    let json = serde_json::to_vec(&oversized).unwrap();
    assert!(
        serde_json::from_slice::<Project>(&json)
            .unwrap_err()
            .to_string()
            .contains("Rack memory")
    );
}
