use cadence_core::*;
use serde_json::json;

fn device() -> Plugin {
    serde_json::from_value(json!({
        "id":"31".repeat(32),"name":"Keys","kind":"instrument",
        "params":[{"id":37,"value":10.25,"motion":20.5}]
    }))
    .unwrap()
}

#[test]
fn optional_racks_round_trip_without_changing_legacy_songs() {
    let song = Project::blank("Keys");
    let legacy = serde_json::to_value(&song).unwrap();
    assert!(legacy["tracks"][0].get("plugins").is_none());
    assert_eq!(serde_json::from_value::<Project>(legacy).unwrap(), song);
    let mut s = Session::new(song.clone()).unwrap();
    let edit = Edit::PluginRack {
        track: 1,
        plugins: vec![device()],
    };
    let staged = s.stage(&[edit], &[]).unwrap();
    let saved = serde_json::to_vec(&staged.project).unwrap();
    let other: Project = serde_json::from_slice(&saved).unwrap();
    other.validate().unwrap();
    assert_eq!(other.tracks[0].plugins, vec![device()]);
    s.commit("CLAP", Author::You, staged.project).unwrap();
    s.undo().unwrap();
    assert_eq!(**s.project(), song);
    s.redo().unwrap();
    assert_eq!(**s.project(), other);
}

#[test]
fn no_native_paths_or_opaque_state_in_songs_or_agent_edits() {
    for field in [
        "path",
        "library",
        "binary",
        "state",
        "descriptor",
        "approval",
    ] {
        let mut slot = serde_json::to_value(device()).unwrap();
        slot[field] = "/tmp/not-a-library.clap".into();
        assert!(serde_json::from_value::<Plugin>(slot.clone()).is_err());
        assert!(
            serde_json::from_value::<Edit>(json!({"op":"plugin_rack","track":1,"plugins":[slot]}))
                .is_err()
        );
    }
    let mut bad = device();
    bad.id = "/tmp/not-a-library.clap".into();
    assert!(validate_plugins(&[bad]).is_err());
    let mut bad = device();
    bad.params.push(bad.params[0].clone());
    assert!(validate_plugins(&[bad]).is_err());
    let mut bad = device();
    bad.params[0].motion = Some(f64::NAN);
    assert!(validate_plugins(&[bad]).is_err());
    assert!(validate_plugins(&[device(), device()]).is_err());
}
