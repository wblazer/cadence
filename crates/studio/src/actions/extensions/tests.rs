use super::*;
use crate::{storage, studio::Completion};
use cadence_core::{Edit, NoteInput, Side};

fn song() -> Studio {
    let mut s = Studio::startup(true);
    s.edit(
        "Draw notes",
        vec![Edit::AddNotes {
            clip: 2,
            notes: vec![
                NoteInput {
                    id: 3,
                    pitch: 60,
                    start: 0.,
                    length: 0.25,
                    velocity: 0.8,
                },
                NoteInput {
                    id: 4,
                    pitch: 64,
                    start: 2.,
                    length: 0.25,
                    velocity: 0.5,
                },
            ],
        }],
    );
    s.select(None, None, Some(vec![3]), None).unwrap();
    s
}

fn command(s: &Studio, id: &str) -> Command {
    Command::RunExtension {
        id: id.into(),
        generation: s.extensions.generation,
        clip: s.selection.clip.unwrap(),
        notes: s.selection.notes.clone(),
        params: Params::new(),
        seed: 7,
    }
}

fn work(s: &mut Studio, id: &str, author: Author) -> Completion {
    let Outcome::Later(job) = s.run_command(command(s, id), author).unwrap() else {
        panic!()
    };
    let snapshot = s.session.project().clone();
    let done = storage::run(
        std::path::Path::new(""),
        &mut Default::default(),
        job,
        &snapshot,
    );
    Completion {
        done,
        revision: s.session.revision(),
        snapshot,
        author,
        call: None,
    }
}

fn rendered(project: &Project) -> (Vec<u8>, Vec<u8>) {
    let mut midi = vec![];
    crate::midi::write(project, &mut midi).unwrap();
    let audio = cadence_audio::listen(project, 0., 4., true)
        .unwrap()
        .wav
        .unwrap();
    (midi, audio)
}

#[test]
fn hand_edit_then_agent_script_roundtrips_both_exports_and_undo() {
    let mut s = song();
    s.edit(
        "Move one note",
        vec![Edit::Note {
            clip: 2,
            note: 3,
            start: Some(0.25),
            length: None,
            pitch: Some(63),
            velocity: None,
        }],
    );
    let before = s.session.original().clone();
    let a = rendered(&before);
    let original_rev = s.session.revision();
    let result = work(&mut s, "cadence.glass-trail", Author::Agent);
    s.finish(result);
    let b = rendered(s.project());
    assert!(a.0 != b.0 && a.1 != b.1);
    assert_eq!(s.clip().unwrap().notes.len(), 5);
    assert!(
        s.clip()
            .unwrap()
            .notes
            .iter()
            .filter(|n| n.id > 4)
            .all(|n| n.pitch == 75)
    );
    assert_eq!(s.selection.notes, [3]);
    assert_eq!(s.session.revision(), original_rev + 1);
    assert_eq!(s.session.original(), &before);
    assert!(!s.status.playing);
    s.act(Command::Compare { side: Side::A });
    assert_eq!(s.project(), before.as_ref());
    s.act(Command::Keep);
    assert_eq!(s.session.undoable().unwrap().author, Author::Agent);
    assert_eq!(rendered(s.project()), b);
    s.act(Command::Undo);
    assert_eq!(s.session.undoable().unwrap().label, "Move one note");
    assert_eq!(rendered(s.project()), a);
    s.act(Command::Redo);
    assert_eq!(rendered(s.project()), b);
}

#[test]
fn pending_work_cannot_replace_selection_song_hand_or_another_take() {
    let mut s = song();
    let id = "cadence.chord-loom";
    let pending = work(&mut s, id, Author::Agent);
    s.select(None, None, Some(vec![4]), None).unwrap();
    s.finish(pending);
    assert!(s.session.variation().is_none());
    assert!(s.notice.as_ref().unwrap().0.contains("selection"));
    let pending = work(&mut s, id, Author::Agent);
    s.extensions.replace(Ok(Catalog::default()));
    s.finish(pending);
    assert!(s.session.variation().is_none());
    let pending = work(&mut s, id, Author::Agent);
    s.edit("Manual tempo", vec![Edit::Tempo { bpm: 98. }]);
    s.finish(pending);
    assert!(s.session.variation().is_none());
    let pending = work(&mut s, id, Author::Agent);
    s.install_preview(s.session.project().clone());
    s.finish(pending);
    assert!(s.session.variation().is_none());
    s.cancel_preview();
    let pending = work(&mut s, id, Author::Agent);
    s.act(Command::Propose {
        label: "Someone else".into(),
        edits: vec![Edit::Tempo { bpm: 123. }],
    });
    s.finish(pending);
    assert_eq!(s.session.variation().unwrap().entry.label, "Someone else");
    s.act(Command::Compare { side: Side::A });
    assert!(s.run_command(command(&s, id), Author::Agent).is_err());
}

#[test]
fn modal_guards_edits_and_dismissal_cancels_result() {
    let mut s = song();
    s.open_extensions();
    let id = "cadence.glass-trail";
    assert!(s.run_command(command(&s, id), Author::Agent).is_err());
    assert!(
        s.run_command(Command::Extensions { refresh: true }, Author::Agent)
            .is_err()
    );
    assert!(
        s.run_command(Command::Extension { id: id.into() }, Author::Agent)
            .is_ok()
    );
    let pending = work(&mut s, id, Author::You);
    s.dismiss();
    s.open_extensions();
    s.finish(pending);
    assert!(s.session.variation().is_none());
    let pending = work(&mut s, id, Author::You);
    s.finish(pending);
    assert_eq!(s.session.variation().unwrap().entry.author, Author::You);
    assert_eq!(s.ui.modal, None);
    s.act(Command::Discard);
    assert_eq!(s.selection.notes, [3]);
}

#[test]
fn clip_tool_makes_motion_on_audio_without_touching_pcm() {
    let mut s = song();
    let source = Arc::new(cadence_core::Sample {
        disk: None,
        name: "Fixture".into(),
        sample_rate: 24000,
        frames: vec![[0.04; 2]; 48000],
    });
    let (p, track) =
        storage::add_sample(s.project(), source.clone(), None, 0., s.session.next_id()).unwrap();
    s.session = cadence_core::Session::new(p).unwrap();
    s.select(Some(track), None, None, None).unwrap();
    assert!(s.clip().unwrap().audio.is_some());
    let pending = work(&mut s, "cadence.glass-trail", Author::Agent);
    s.finish(pending);
    assert!(s.session.variation().is_none());
    let pending = work(&mut s, "cadence.orbit", Author::Agent);
    s.finish(pending);
    assert_eq!(s.track().unwrap().automation.len(), 2);
    assert!(Arc::ptr_eq(&s.project().media[0].sample, &source));
    assert!(
        s.session
            .original()
            .track(track)
            .unwrap()
            .automation
            .is_empty()
    );
}
