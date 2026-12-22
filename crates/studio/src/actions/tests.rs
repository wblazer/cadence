use super::*;
use crate::storage;
use std::path::Path;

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
