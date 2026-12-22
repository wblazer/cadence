use super::*;

#[test]
fn independent_recovery_is_reclaimed_only_after_the_writer_exits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = Arc::new(Project::blank("Early \"bird\" 🌅"));
    let b = Arc::new(Project::blank("Late"));
    let mut writers = [Recovery::default(), Recovery::default()];
    run(root, &mut writers[0], Job::Backup, &a).unwrap();
    run(root, &mut writers[1], Job::Backup, &b).unwrap();
    let Done::Files(files) = run(root, &mut writers[1], Job::Files, &a).unwrap() else {
        panic!()
    };
    assert!(files.recovery);
    assert_eq!(files.recovery_slots.len(), 2);
    assert_eq!(
        files
            .recovery_slots
            .iter()
            .find(|s| s.slot == 1)
            .unwrap()
            .name
            .as_deref(),
        Some(a.name.as_str())
    );
    assert_eq!(recovery::load_slot(root, 1).unwrap(), *a);
    assert_eq!(recovery::load_slot(root, 2).unwrap(), *b);
    writers[0] = Recovery::default();
    run(root, &mut writers[1], Job::Backup, &b).unwrap();
    assert_eq!(recovery::load_slot(root, 1).unwrap(), *a);
    run(root, &mut writers[0], Job::Backup, &b).unwrap();
    assert_eq!(recovery::load_slot(root, 1).unwrap(), *b);
    assert!(recovery::load_slot(root, 0).is_err());
    assert!(recovery::load_slot(root, 17).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_is_never_a_backup_or_a_lease() {
    use std::os::unix::fs::symlink;
    for name in [".recovery-1.lock", "Last session.cadence"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let real = root.join("not-a-project");
        fs::write(&real, "keep me").unwrap();
        symlink(&real, root.join(name)).unwrap();
        let p = Arc::new(Project::blank("Empty"));
        assert!(run(root, &mut Recovery::default(), Job::Backup, &p).is_err());
        assert!(recovery::slots(root).is_empty());
        assert!(recovery::load_slot(root, 1).is_err());
        assert_eq!(fs::read_to_string(&real).unwrap(), "keep me");
    }
}

#[test]
fn implicit_save_never_replaces_another_writer_or_a_deleted_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut recovery = Recovery::default();
    let a = Arc::new(Project::blank("Early"));
    let b = Arc::new(Project::blank("Later"));
    let write = |expected| Job::Save {
        name: "Shared".into(),
        overwrite: true,
        expected,
    };
    let Done::Saved(path, first) = run(root, &mut recovery, write(None), &a).unwrap() else {
        panic!()
    };
    let Done::Saved(_, later) = run(root, &mut recovery, write(Some(first.clone())), &b).unwrap()
    else {
        panic!()
    };
    assert!(run(root, &mut recovery, write(Some(first)), &a).is_err());
    assert_eq!(load(&path).unwrap(), *b);
    fs::remove_file(&path).unwrap();
    assert!(run(root, &mut recovery, write(Some(later)), &a).is_err());
    assert!(!path.exists());
}

#[test]
fn first_midi_covers_all_bars_but_midi_after_audio_keeps_the_audio_tempo() {
    let mut keys = Project::blank("Keys");
    keys.bpm = 120.;
    let clip = &mut keys.tracks[0].clips[0];
    clip.length = 28.;
    clip.notes.push(Note {
        id: 3,
        pitch: 64,
        start: 25.,
        length: 1.,
        velocity: 0.72,
    });
    let mut midi_data = Vec::new();
    midi::write(&keys, &mut midi_data).unwrap();
    let mut empty = Project::blank("Blank");
    empty.bpm = 140.;
    let (first, _) = midi::read(&empty, &midi_data, 0., empty.next_id()).unwrap();
    assert_eq!(
        (first.bpm, first.loop_start, first.loop_end),
        (120., 0., 28.)
    );
    let sample = Arc::new(Sample {
        disk: None,
        name: "Wave".into(),
        sample_rate: 24000,
        frames: vec![[0.2, -0.1]; 24000],
    });
    let (audio, _) = add_sample(&empty, sample, None, 0., empty.next_id()).unwrap();
    let (both, _) = midi::read(&audio, &midi_data, 0., audio.next_id()).unwrap();
    assert_eq!(both.bpm, audio.bpm);
    assert_eq!(both.tracks[1], audio.tracks[1]);
    assert_eq!(both.loop_end, audio.loop_end);
}
