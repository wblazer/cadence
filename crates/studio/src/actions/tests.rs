use super::*;
use crate::storage;
use std::path::Path;

mod export;
mod sketch;

#[test]
fn songbook_appends_kite_string_after_the_originals_and_opens_an_editable_copy() {
    let mut s = Studio::new();
    assert_eq!(s.project(), &songs()[0]);
    let Outcome::Ready(book) = s.run_command(Command::Library, Author::Agent).unwrap() else {
        panic!()
    };
    let titles: Vec<_> = book["songs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "Apricot Radio",
            "Porch Swing",
            "Switchyard",
            "Moth Atlas",
            "Six Forty-Six",
            "Kite String",
        ]
    );
    s.act(Command::Song {
        name: "Kite String".into(),
    });
    let p = s.project();
    assert_eq!(p.tracks.len(), 36);
    assert_eq!(p.note_count(), 3498);
    assert_eq!(p.bars_until(p.length), 64);
    assert_eq!(p.bar_start(40), 144.);
    assert_eq!(p.bpm_at(144.), 128.);
    assert!(p.sources().next().is_none());
    assert!(s.saved.is_none() && !s.session.dirty());
    s.edit(
        "Retitle",
        vec![Edit::Rename {
            name: "Copy".into(),
        }],
    );
    assert_eq!(s.project().name, "Copy");
    assert_eq!(songs()[5].name, "Kite String");
    s.act(Command::Undo);
    assert_eq!(s.project(), &songs()[5]);
    s.act(Command::Undo);
    assert_eq!(s.project(), &songs()[0]);
}

#[test]
fn agent_can_frame_the_view_and_restore_follow_without_changing_the_song() {
    let mut s = Studio::new();
    let mut layout = s.ui.live.layout.get();
    layout.visible = 7;
    s.ui.live.layout.set(layout);
    let before = s.session.revision();
    let view = |args: Value| -> Command { serde_json::from_value(args).unwrap() };
    let change = view(json!({"op":"view","start":72,"beats":32,"track_offset":9}));
    let Outcome::Ready(manual) = s.run_command(change, Author::Agent).unwrap() else {
        panic!()
    };
    assert_eq!(manual["track_offset"], 3);
    assert_eq!(manual["follow"], false);
    assert_eq!(s.ui.start, 72.);
    let bad = view(json!({"op":"view","start":58,"track_offset":10,"follow":true}));
    assert!(s.run_command(bad, Author::Agent).is_err());
    assert_eq!(s.summary()["view"], manual);
    let reset = view(json!({"op":"view","follow":true}));
    s.run_command(reset, Author::Agent).unwrap();
    assert!(s.ui.follow);
    assert_eq!(s.ui.start, 0.);
    assert_eq!(s.session.revision(), before);
}

fn with_phrase() -> Studio {
    let mut s = Studio::startup(true);
    let sample = Arc::new(Sample {
        disk: None,
        name: "Guide".into(),
        sample_rate: 24000,
        frames: (0..24000)
            .map(|i| {
                let t = i as f32 / 24000.;
                let hz = if t < 0.5 { 220. } else { 330. };
                [(std::f32::consts::TAU * t * hz).sin() * 0.5; 2]
            })
            .collect(),
    });
    let (p, track) =
        storage::add_sample(s.project(), sample, None, 3.5, s.session.next_id()).unwrap();
    s.session = Session::new(p).unwrap();
    s.select(Some(track), None, None, None).unwrap();
    s
}

#[test]
fn dropping_a_large_project_then_midi_and_wav_keeps_the_last_lane() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let mut project = Project::default();
    project.tracks.resize(1001, Track::default());
    project.number_objects();
    let mut keys = Project::blank("Echo");
    keys.tracks[0].clips[0].notes.push(Note {
        id: 3,
        pitch: 67,
        start: 0.,
        length: 1.,
        velocity: 0.8,
    });
    std::fs::write(
        root.join("Band.cadence"),
        serde_json::to_vec(&project).unwrap(),
    )
    .unwrap();
    crate::midi::write(&keys, std::fs::File::create(root.join("Echo.mid")).unwrap()).unwrap();
    cadence_audio::export_wav(&keys, &root.join("Echo.wav"), 8000).unwrap();
    let drop_file = |p: Project, file: &str| {
        let job = Job::Drop {
            path: root.join(file),
            beat: 0.,
            next_id: p.next_id(),
        };
        storage::run(root, &mut storage::Recovery::default(), job, &Arc::new(p)).unwrap()
    };
    let Done::Opened(p, _) = drop_file(Project::default(), "Band.cadence") else {
        panic!()
    };
    assert_eq!(p, project);
    let Done::Imported(p, _, id) = drop_file(p, "Echo.mid") else {
        panic!()
    };
    assert_eq!(p.tracks[1001].id, id);
    assert_eq!(p.tracks[1001].clips[0].notes[0].pitch, 67);
    let Done::Imported(p, _, id) = drop_file(p, "Echo.wav") else {
        panic!()
    };
    assert_eq!(p.tracks[1002].id, id);
    assert!(p.tracks[1002].clips[0].audio.is_some());
    assert_eq!(p.tracks[1002].color, 2);
}

#[test]
fn large_track_pages_and_empty_selection_are_stable_during_hand_edits() {
    let mut s = Studio::startup(true);
    let mut p = Project::default();
    p.tracks.resize(1025, Track::default());
    p.number_objects();
    s.session = Session::new(p).unwrap();
    s.select(Some(513), None, None, Some(Panel::Mix)).unwrap();
    s.select(Some(1025), None, None, None).unwrap();
    assert_eq!(s.ui.track_offset.get(), 1024);
    s.install_preview(s.session.project().clone());
    let page = |s: &mut Studio, offset, limit| {
        let Outcome::Ready(data) = s.run_command(
            Command::Tracks {
                offset: Some(offset),
                limit: Some(limit),
            },
            Author::Agent,
        )?
        else {
            panic!()
        };
        Ok::<_, anyhow::Error>(data)
    };
    let data = page(&mut s, 768, 256).unwrap();
    assert_eq!(data["tracks"][255]["id"], 1024);
    assert_eq!(data["next_offset"], 1024);
    let end = page(&mut s, 1024, 1).unwrap();
    assert_eq!(end["tracks"][0]["index"], 1024);
    assert_eq!(end["tracks"][0]["id"], 1025);
    assert!(end["next_offset"].is_null());
    assert_eq!(end["total"], 1025);
    assert!(page(&mut s, 0, 257).is_err());
    assert!(page(&mut s, 0, 0).is_err());
    assert_eq!(s.selection.track, Some(1025));
}

#[test]
fn hand_controls_own_the_transport_but_leave_inspection_and_release_available() {
    let mut s = Studio::startup(true);
    s.seek(5.875);
    s.install_preview(s.session.project().clone());
    s.play();
    for command in [
        Command::Pause,
        Command::Stop,
        Command::Seek { beat: 0. },
        Command::Play,
        Command::Save {
            name: Some("Copy".into()),
            overwrite: false,
        },
        Command::NoteOn {
            track: 1,
            pitch: 60,
            velocity: None,
        },
    ] {
        let Err(error) = s.run_command(command, Author::Agent) else {
            panic!()
        };
        assert!(error.to_string().contains("hand edit"));
    }
    for command in [
        Command::Status,
        Command::Project,
        Command::Panic,
        Command::NoteOff {
            track: 1,
            pitch: 60,
        },
    ] {
        assert!(s.run_command(command, Author::Agent).is_ok());
    }
    assert!(s.status.playing && s.preview.is_some());
    assert_eq!(s.status.beat, 5.875);
    s.cancel_preview();
    assert!(s.run_command(Command::Pause, Author::Agent).is_ok());
    assert!(!s.status.playing);
}

fn rendered(s: &mut Studio, clip: Option<u64>) -> Completion {
    let Outcome::Later(job) = s
        .run_command(Command::Melody { clip, snap: false }, Author::Agent)
        .unwrap()
    else {
        panic!()
    };
    let snapshot = s.session.project().clone();
    let done = storage::run(
        Path::new(""),
        &mut storage::Recovery::default(),
        job,
        &snapshot,
    );
    assert!(matches!(done, Ok(Done::Melody { result: Ok(_), .. })));
    s.melody_busy = true;
    s.busy = 1;
    Completion {
        done,
        revision: s.session.revision(),
        snapshot,
        author: Author::Agent,
        call: None,
    }
}

#[test]
fn editing_dialog_protects_its_target_from_remote_and_in_flight_changes() {
    use crate::ui::Modal;

    let mut s = with_phrase();
    let original = s.selection.clip;
    let work = rendered(&mut s, None);
    let select = Command::Select {
        clip: Some(2),
        track: None,
        notes: None,
        panel: None,
        grid_fx: None,
    };
    for modal in [
        Modal::Clip,
        Modal::Track,
        Modal::Presets,
        Modal::SavePatch,
        Modal::Replace,
        Modal::Unsaved,
    ] {
        s.ui.modal = Some(modal);
        assert_eq!(s.summary()["editing_dialog"], true);
        assert!(s.run_command(select.clone(), Author::Agent).is_err());
        assert!(s.run_command(Command::Status, Author::Agent).is_ok());
    }
    s.finish(work);
    assert!(s.session.variation().is_none() && !s.melody_busy);
    assert_eq!(s.selection.clip, original);
    s.ui.modal = Some(Modal::Agent);
    assert!(s.summary().get("editing_dialog").is_none());
    assert!(s.run_command(select, Author::Agent).is_ok());
    assert_eq!(s.selection.clip, Some(2));
}

#[test]
fn melody_completion_refuses_a_changed_song_or_a_live_gesture() {
    let mut s = with_phrase();
    let work = rendered(&mut s, None);
    assert!(
        s.run_command(
            Command::Melody {
                clip: None,
                snap: false
            },
            Author::Agent
        )
        .is_err()
    );
    s.edit("New tempo", vec![Edit::Tempo { bpm: 126. }]);
    let changed = s.session.revision();
    s.finish(work);
    assert!(!s.melody_busy && s.session.variation().is_none());
    assert_eq!(s.session.revision(), changed);
    assert_eq!(s.project().bpm, 126.);
    let work = rendered(&mut s, None);
    s.install_preview(s.session.project().clone());
    s.finish(work);
    assert!(s.preview.is_some() && s.session.variation().is_none());
    assert_eq!(s.session.revision(), changed);
}

#[test]
fn only_an_explicit_melody_target_survives_a_selection_change() {
    let mut s = with_phrase();
    let source = s.selection.clip.unwrap();
    let work = rendered(&mut s, None);
    s.select(None, Some(2), None, None).unwrap();
    assert_eq!(work.revision, s.session.revision());
    s.finish(work);
    assert!(s.session.variation().is_none());
    assert!(
        s.notice
            .as_ref()
            .unwrap()
            .0
            .contains("Selected clip changed")
    );
    let work = rendered(&mut s, Some(source));
    s.finish(work);
    assert!(s.project().clip(source).unwrap().1.muted);
    assert!(!s.session.original().clip(source).unwrap().1.muted);
    assert_eq!(s.clip().unwrap().notes.len(), 2);
    assert!(!s.status.playing);
    s.act(Command::Discard);
    assert_eq!(s.selection.clip, Some(2));
}

#[test]
fn melody_cannot_overwrite_an_intervening_proposal() {
    let mut s = with_phrase();
    let work = rendered(&mut s, None);
    s.act(Command::Propose {
        label: "A different thought".into(),
        edits: vec![Edit::Tempo { bpm: 101. }],
    });
    let rev = s.session.revision();
    s.finish(work);
    assert_eq!(
        s.session.variation().unwrap().entry.label,
        "A different thought"
    );
    assert_eq!(s.session.revision(), rev);
    assert_eq!(s.project().tracks.len(), 2);
}

fn written(s: &mut Studio, root: &Path, name: &str) -> Completion {
    let Outcome::Later(job) = s
        .run_command(
            Command::Save {
                name: Some(name.into()),
                overwrite: false,
            },
            Author::You,
        )
        .unwrap()
    else {
        panic!()
    };
    let snapshot = s.session.project().clone();
    let done = storage::run(root, &mut storage::Recovery::default(), job, &snapshot);
    assert!(matches!(done, Ok(Done::Saved(_, _))));
    Completion {
        done,
        revision: s.session.revision(),
        snapshot,
        author: Author::You,
        call: None,
    }
}

#[test]
fn overwriting_without_a_name_requires_a_bound_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Studio::startup(true);
    let work = written(&mut s, dir.path(), "Untitled");
    s.finish(work);
    let overwrite = |s: &mut Studio| {
        s.run_command(
            Command::Save {
                name: None,
                overwrite: true,
            },
            Author::Agent,
        )
    };
    assert!(matches!(
        overwrite(&mut s),
        Ok(Outcome::Later(Job::Save {
            expected: Some(_),
            ..
        }))
    ));
    s.act(Command::New { name: None });
    assert!(overwrite(&mut s).is_err());
    s.act(Command::Undo);
    assert!(overwrite(&mut s).is_err());
    assert!(
        s.run_command(
            Command::Save {
                name: Some("Untitled".into()),
                overwrite: true
            },
            Author::Agent,
        )
        .is_ok()
    );
}

#[test]
fn dropping_a_project_suggests_its_filename_but_never_grants_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let p = Project::blank("Switchyard");
    let mut s = Studio::startup(true);
    for (file, suggested) in [
        ("Switchyard Live.cadence", Some("Switchyard Live")),
        ("Bad:Name.cadence", None),
        ("Switchyard.cadence", None),
    ] {
        let path = dir.path().join(file);
        std::fs::write(&path, serde_json::to_vec(&p).unwrap()).unwrap();
        let snapshot = s.session.project().clone();
        let done = storage::run(
            dir.path(),
            &mut storage::Recovery::default(),
            Job::Drop {
                path,
                beat: 0.,
                next_id: snapshot.next_id(),
            },
            &snapshot,
        );
        s.finish(Completion {
            snapshot,
            done,
            author: Author::You,
            revision: s.session.revision(),
            call: None,
        });
        assert_eq!(s.project(), &p);
        assert_eq!(s.ui.dropped_name.as_deref(), suggested);
        assert!(s.saved.is_none());
        assert!(
            s.run_command(
                Command::Save {
                    name: None,
                    overwrite: true
                },
                Author::Agent
            )
            .is_err()
        );
        s.act(Command::Undo);
        assert!(s.ui.dropped_name.is_none());
    }
}

#[test]
fn agent_and_save_dialog_distinguish_the_copy_name_from_an_overwrite_target() {
    let mut s = Studio::startup(true);
    s.ui.dropped_name = Some("Tide Wheel".into());
    let state = s.summary();
    assert_ne!(state["name"], "Tide Wheel");
    assert_eq!(state["save_name"], "Tide Wheel");
    assert_eq!(state["save_bound"], false);
    let issue = |s: &mut Studio, args: Value| {
        s.run_command(serde_json::from_value(args).unwrap(), Author::Agent)
    };
    for op in ["save", "export"] {
        let job = issue(&mut s, json!({"op":op})).unwrap();
        let Outcome::Later(Job::Save { name, .. } | Job::Export { name, .. }) = job else {
            panic!()
        };
        assert_eq!(name, "Tide Wheel");
        assert!(issue(&mut s, json!({"op":op,"overwrite":true})).is_err());
    }
    let dir = tempfile::tempdir().unwrap();
    let work = written(&mut s, dir.path(), "Tide Wheel");
    s.finish(work);
    assert_eq!(s.summary()["save_bound"], true);
    assert_eq!(s.summary()["save_name"], "Tide Wheel");
    assert!(s.ui.dropped_name.is_none());
    assert!(matches!(
        issue(&mut s, json!({"op":"save","overwrite":true})),
        Ok(Outcome::Later(Job::Save { expected: Some(_), name, .. })) if name == "Tide Wheel"
    ));
    assert!(matches!(
        issue(&mut s, json!({"op":"export","name":"Other","overwrite":true})),
        Ok(Outcome::Later(Job::Export { name, .. })) if name == "Other"
    ));
}

#[test]
fn opening_equal_content_switches_documents_without_leaking_the_save_target() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Studio::startup(true);
    let work = written(&mut s, dir.path(), "First");
    s.finish(work);
    let before = s.session.revision();
    let other = s.project().clone();
    s.replace(other, "Open session", Author::You, None).unwrap();
    assert!(s.session.revision() > before);
    assert!(s.session.undoable().unwrap().switches_song);
    let work = written(&mut s, dir.path(), "Second");
    s.finish(work);
    assert_eq!(s.saved.as_ref().unwrap().name, "Second");
    s.act(Command::Undo);
    assert!(s.saved.is_none());
    assert!(s.session.dirty());
    s.act(Command::Redo);
    assert!(s.saved.is_none());
    assert!(!s.session.dirty());
}

#[test]
fn late_save_marks_its_snapshot_not_the_current_song_or_current_revision() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Studio::startup(true);
    s.edit("Tempo", vec![Edit::Tempo { bpm: 123. }]);
    let work = written(&mut s, dir.path(), "Early");
    s.act(Command::Undo);
    assert!(!s.session.dirty());
    s.finish(work);
    assert!(s.session.dirty());
    assert_eq!(s.saved.as_ref().unwrap().name, "Early");
    s.act(Command::Redo);
    assert!(!s.session.dirty());
    let work = written(&mut s, dir.path(), "Later");
    s.act(Command::New {
        name: Some("Next session".into()),
    });
    s.finish(work);
    assert!(s.saved.is_none());
    assert!(!s.session.dirty());
    assert_eq!(s.project().name, "Next session");
}
