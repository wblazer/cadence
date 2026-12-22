use super::{
    tests::{instrument, keyboard},
    *,
};
use crate::ui::Modal;
use cadence_core::{Edit, Project};
use std::time::Duration;

#[test]
fn pinned_channel_monitors_and_records_its_clip_without_following_selection() {
    let mut s = instrument();
    s.edit(
        "Pin",
        vec![
            Edit::DuplicateTrack {
                track: 1,
                id: Some(30),
            },
            Edit::MidiRoute {
                track: Some(1),
                clip: Some(2),
                channel: Some(3),
            },
        ],
    );
    s.select(Some(30), None, None, None).unwrap();
    let (mut keys, _) = keyboard(&mut s);
    keys.receive(&[0x91, 55, 100], Instant::now());
    keys.receive(&[0x92, 56, 100], Instant::now());
    s.pump();
    assert_eq!(s.held.len(), 1);
    assert!(s.held.contains_key(&(1, 56)));
    s.key_down(56, 1.);
    s.key_up(56);
    assert_eq!(s.held.len(), 1);
    s.act(Command::Record { enabled: true });
    let at = Instant::now();
    keys.receive(&[0x92, 60, 120], at);
    keys.receive(&[0xb2, 64, 127], at);
    keys.receive(&[0x82, 60, 0], at);
    s.pump();
    assert_eq!(s.recording.as_ref().unwrap().track, 1);
    assert_eq!(s.selection.track, Some(30));
    assert!(s.held.contains_key(&(1, 60)));
    keys.receive(
        &[0xb2, 64, 0],
        at + Duration::from_secs_f64(s.project().duration(0., 1.)),
    );
    s.pump();
    s.act(Command::Record { enabled: false });
    assert_eq!(s.project().clip(2).unwrap().1.notes[0].pitch, 60);
    assert!(s.project().track(30).unwrap().clips[0].notes.is_empty());
    s.act(Command::Undo);
    assert_eq!(s.project().note_count(), 0);
    assert_eq!(s.project().midi.channel, Some(3));
}

#[test]
fn learn_pickup_sweep_forget_and_undo_stay_bound_to_the_target() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    s.ui.modal = Some(Modal::Midi);
    s.midi_input.learn = Some((1, Param::Pan));
    let before = s.session.revision();
    keys.receive(&[0xb3, 64, 127], Instant::now());
    keys.receive(&[0xb3, 22, 0], Instant::now());
    s.pump();
    assert_eq!(s.project().midi.mappings.len(), 1);
    assert_eq!(s.session.revision(), before + 1);
    assert_eq!(s.project().tracks[0].pan, 0.);
    s.dismiss();
    keys.receive(&[0xb3, 22, 27], Instant::now());
    keys.receive(&[0xb2, 22, 74], Instant::now());
    s.pump();
    assert_eq!(s.project().tracks[0].pan, 0.);
    for sweep in [50..70, 70..90, 90..128] {
        for i in sweep {
            keys.receive(&[0xb3, 22, i], Instant::now());
        }
        s.pump();
        std::thread::sleep(Duration::from_millis(18));
    }
    s.pump();
    assert_eq!(s.project().tracks[0].pan, 1.);
    assert_eq!(
        s.summary()["transport"]["midi"]["setup"]["mappings"][0]["cc"],
        22
    );
    s.act(Command::Undo);
    assert_eq!(s.project().tracks[0].pan, 0.);
    assert_eq!(s.project().midi.mappings.len(), 1);
    s.edit(
        "Forget CC 22",
        vec![Edit::MidiLearn {
            channel: 4,
            cc: 22,
            track: None,
            param: None,
        }],
    );
    keys.receive(&[0xb3, 22, 64], Instant::now());
    keys.receive(&[0xb3, 22, 127], Instant::now());
    s.pump();
    assert!(s.project().midi.mappings.is_empty());
    assert_eq!(s.project().tracks[0].pan, 0.);
}

#[test]
fn captured_wheels_pressure_and_notes_commit_and_reopen_together() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    let start = s.session.revision();
    s.act(Command::Record { enabled: true });
    let at = Instant::now();
    keys.receive(&[0x90, 69, 100], at);
    s.pump();
    s.status.beat = 0.5;
    for bytes in [
        &[0xe0, 127, 127][..],
        &[0xb0, 11, 93],
        &[0xb0, 1, 20],
        &[0xb0, 74, 58],
        &[0xd0, 40],
    ] {
        keys.receive(bytes, at + Duration::from_millis(100));
    }
    s.pump();
    s.status.beat = 1.;
    keys.receive(&[0xe0, 0, 64], at + Duration::from_millis(300));
    keys.receive(&[0x80, 69, 0], at + Duration::from_millis(500));
    s.pump();
    s.act(Command::Record { enabled: false });
    assert_eq!(s.session.revision(), start + 1);
    let bytes = serde_json::to_vec(s.project()).unwrap();
    let reopened: Project = serde_json::from_slice(&bytes).unwrap();
    reopened.validate().unwrap();
    let clip = &reopened.tracks[0].clips[0];
    assert_eq!(clip.notes.len(), 1);
    assert_eq!(
        clip.expression_at(0.7),
        Expression {
            bend: 8191,
            modulation: 20,
            expression: 93,
            brightness: 58,
            pressure: 40
        }
    );
    assert_eq!(clip.expression_at(1.1).bend, 0);
    s.act(Command::Undo);
    assert!(s.clip().unwrap().performance.is_empty());
    assert_eq!(s.project().note_count(), 0);
    s.act(Command::Redo);
    assert_eq!(s.project(), &reopened);
}

#[test]
fn song_switch_panic_and_stale_port_cannot_reuse_authority() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    keys.receive(&[0x90, 64, 90], Instant::now());
    keys.receive(&[0xb0, 64, 127], Instant::now());
    keys.receive(&[0xe0, 0, 0], Instant::now());
    s.pump();
    s.act(Command::Panic);
    assert!(s.held.is_empty());
    assert_eq!(s.midi_input.expression[0], Expression::default());
    s.act(Command::New { name: None });
    keys.receive(&[0x90, 60, 90], Instant::now());
    s.pump();
    assert!(s.held.is_empty());
    assert!(s.midi_input.connected().is_none());
    s.act(Command::Undo);
    assert!(s.midi_input.connected().is_none());
    assert!(!s.midi_input.busy());
}

#[test]
fn recording_status_reports_gestures_only_once_they_exist() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    s.act(Command::Record { enabled: true });
    let blank = s.transport_state();
    assert!(blank["note_take"].is_object());
    assert!(blank["note_take"].get("performance_points").is_none());
    keys.receive(&[0xe0, 0, 96], Instant::now() + Duration::from_millis(50));
    s.status.beat = 1.;
    s.pump();
    assert_eq!(s.transport_state()["note_take"]["performance_points"], 1);
}

#[test]
fn a_controller_only_pass_is_channel_filtered_and_undoable() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    s.edit(
        "Ch 3",
        vec![Edit::MidiRoute {
            track: None,
            clip: None,
            channel: Some(3),
        }],
    );
    s.act(Command::Record { enabled: true });
    let at = Instant::now() + Duration::from_millis(50);
    for bytes in [[0xe2, 0, 96], [0xb2, 11, 49], [0xb3, 121, 0], [0xe3, 0, 0]] {
        keys.receive(&bytes, at);
    }
    s.status.beat = 1.;
    s.pump();
    s.act(Command::Record { enabled: false });
    let c = s.clip().unwrap();
    assert!(c.notes.is_empty());
    assert_eq!(c.performance.len(), 1);
    assert_eq!(c.performance[0].state.bend, 4096);
    assert_eq!(c.performance[0].state.expression, 49);
    s.act(Command::Undo);
    assert!(s.clip().unwrap().performance.is_empty());
}
