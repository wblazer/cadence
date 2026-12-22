use super::*;
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

pub(super) fn instrument() -> Studio {
    let mut studio = Studio::new();
    studio.act(Command::New { name: None });
    studio
}

pub(super) fn keyboard(s: &mut Studio) -> (device::Callback, mpsc::Receiver<()>) {
    let (notify, wakes) = mpsc::channel();
    let (tx, rx) = mpsc::channel();
    let conn = Connection::start(
        Port {
            id: "virtual".into(),
            name: "Test keys".into(),
        },
        Arc::new(move || notify.send(()).unwrap_or_default()),
        move |callback, stop, ready| {
            ready(());
            tx.send(callback).unwrap();
            let _ = stop.recv();
            Ok(())
        },
    )
    .unwrap();
    s.midi_input.connection = Some(conn);
    assert!(s.midi_input.busy());
    let callback = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    wakes.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(s.pump());
    assert_eq!(s.midi_input.connected(), Some("Test keys"));
    (callback, wakes)
}

#[test]
fn default_and_empty_scan_leave_the_typing_keyboard_available() {
    let mut s = instrument();
    assert!(!s.midi_input.busy());
    assert!(!s.midi_input.scanned());
    assert_eq!(s.midi_input.connected(), None);
    assert!(!s.pump_midi());
    let (tx, rx) = mpsc::channel();
    s.midi_input.scan = Some(rx);
    tx.send(Ok(vec![])).unwrap();
    assert!(s.pump_midi());
    assert!(s.midi_input.ports().is_empty());
    assert!(s.midi_input.scanned());
    s.connect_midi(0);
    assert!(s.midi_input.error().is_some());
    s.key_down(60, 0.8);
    s.disconnect_midi();
    assert_eq!(s.held.len(), 1);
    s.key_up(60);
    assert!(s.held.is_empty());
}

#[test]
fn accepts_only_supported_complete_messages() {
    for bytes in [
        &[][..],
        &[0x90],
        &[0x90, 61],
        &[0x90, 60, 128],
        &[0x90, 128, 64],
        &[0x90, 60, 1, 2],
        &[0xb0, 1, 127],
        &[0xe0, 0, 64],
        &[0xf8],
        &[0xfe],
    ] {
        assert_eq!(Message::parse(bytes), None);
    }
    assert_eq!(
        Message::parse(&[0x9f, 127, 1]),
        Some(Message::Down(1 << 15, 127, 1))
    );
    assert_eq!(Message::parse(&[0x90, 0, 0]), Some(Message::Up(1, 0)));
    assert_eq!(Message::parse(&[0x81, 60, 100]), Some(Message::Up(2, 60)));
    assert_eq!(Message::parse(&[0xff]), Some(Message::Silence(u16::MAX)));
}

#[test]
fn launcher_releases_held_keys_and_ignores_incoming_midi_until_return() {
    let mut s = Studio::new();
    s.start_engine();
    let (mut keys, _) = keyboard(&mut s);
    keys.receive(&[0x90, 60, 90], Instant::now());
    s.pump();
    assert_eq!(s.held.len(), 1);
    s.open_launcher();
    assert!(s.launcher.active() && s.held.is_empty());
    keys.receive(&[0x90, 67, 90], Instant::now());
    s.pump();
    assert!(s.held.is_empty());
    s.perform(cadence_core::LaunchAction::Back { discard: false });
    assert!(!s.launcher.active());
    keys.receive(&[0x90, 69, 90], Instant::now());
    s.pump();
    assert_eq!(s.held.len(), 1);
    assert!(s.held.keys().any(|&(_, pitch)| pitch == 69));
}

#[test]
fn shared_pitch_and_pedal_are_channel_specific() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    for bytes in [
        [0xb0, 64, 64],
        [0x90, 60, 100],
        [0x91, 60, 127],
        [0x90, 60, 0],
    ] {
        keys.receive(&bytes, Instant::now());
    }
    s.pump();
    assert_eq!(s.held[&(1, 60)].velocity, 1.);
    keys.receive(&[0x81, 60, 9], Instant::now());
    s.pump();
    assert_eq!(s.held.len(), 1);
    keys.receive(&[0xb0, 64, 63], Instant::now());
    s.pump();
    assert!(s.held.is_empty());
    assert!(s.recording.is_none());
    assert_eq!(s.project().note_count(), 0);
}

#[test]
fn changing_tracks_releases_the_original_note_not_a_new_voice() {
    let mut s = Studio::new();
    let first = s.project().tracks[0].id;
    let next = s.project().tracks[1].id;
    let (mut keys, _) = keyboard(&mut s);
    keys.receive(&[0x90, 60, 90], Instant::now());
    s.pump();
    assert!(s.held.contains_key(&(first, 60)));
    s.select(Some(next), None, None, None).unwrap();
    s.key_down(60, 0.75);
    keys.receive(&[0x80, 60, 0], Instant::now());
    s.pump();
    assert_eq!(s.held.len(), 1);
    assert_eq!(s.held[&(next, 60)].velocity, 0.75);
}

#[test]
fn refreshing_duplicate_names_preserves_the_selected_identity() {
    let mut s = instrument();
    let (_keys, _) = keyboard(&mut s);
    let a = Port {
        id: "virtual".into(),
        name: "Test keys".into(),
    };
    let b = Port {
        id: "second".into(),
        name: "Test keys".into(),
    };
    s.midi_input.set_ports(vec![a.clone(), b.clone()]);
    assert_ne!(s.midi_input.ports()[0], s.midi_input.ports()[1]);
    assert_eq!(s.midi_input.connected(), Some("Test keys · 1"));
    s.midi_input.set_ports(vec![b, a]);
    assert_eq!(s.midi_input.connected(), Some("Test keys · 2"));
    s.connect_midi(1);
    assert_eq!(s.midi_input.error(), None);
}

#[test]
fn refresh_releases_sustain_if_the_selected_port_disappears() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    for bytes in [[0x90, 49, 100], [0xb0, 64, 127], [0x80, 49, 0]] {
        keys.receive(&bytes, Instant::now());
    }
    s.pump();
    assert_eq!(s.held.len(), 1);
    let (tx, rx) = mpsc::channel();
    s.midi_input.scan = Some(rx);
    tx.send(Ok(vec![])).unwrap();
    assert!(s.pump());
    assert!(s.held.is_empty());
    assert_eq!(s.midi_input.pedals, 0);
    assert_eq!(s.midi_input.connected(), None);
    assert_eq!(s.midi_input.error(), Some(device::DISCONNECTED));
}

#[test]
fn retrigger_and_controller_resets_do_not_kill_other_keys() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    for bytes in [
        [0xb0, 64, 127],
        [0x90, 61, 70],
        [0x80, 61, 0],
        [0x90, 61, 1],
        [0x90, 62, 80],
        [0x80, 62, 0],
        [0x91, 63, 90],
        [0xb0, 121, 0],
    ] {
        keys.receive(&bytes, Instant::now());
    }
    s.pump();
    assert_eq!(s.held.len(), 2);
    assert_eq!(s.held[&(1, 61)].velocity, 1. / 127.);
    keys.receive(&[0xb0, 123, 0], Instant::now());
    s.pump();
    assert_eq!(s.held.len(), 1);
    assert!(s.held.contains_key(&(1, 63)));
    keys.receive(&[0xff], Instant::now());
    s.pump();
    assert!(s.held.is_empty());
}

#[test]
fn pedal_up_commits_one_timed_take_visible_to_undo_and_redo() {
    let mut s = instrument();
    let (mut keys, _) = keyboard(&mut s);
    let revision = s.session.revision();
    s.transport(Command::Record { enabled: true }, Author::You)
        .unwrap();
    let at = Instant::now();
    let beat = Duration::from_secs_f64(60. / s.project().bpm);
    keys.receive(&[0x90, 67, 83], at);
    keys.receive(&[0xb0, 64, 127], at + beat / 8);
    keys.receive(&[0x80, 67, 64], at + beat / 4);
    s.pump();
    assert_eq!(s.held[&(1, 67)].down, at);
    assert!(s.recording.as_ref().unwrap().notes.is_empty());
    keys.receive(&[0xb0, 64, 0], at + beat);
    s.pump();
    assert!(s.held.is_empty());
    s.transport(Command::Record { enabled: false }, Author::You)
        .unwrap();
    assert_eq!(s.session.revision(), revision + 1);
    let notes = &s.clip().unwrap().notes;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].pitch, 67);
    assert_eq!(notes[0].velocity, 83. / 127.);
    assert_eq!(notes[0].length, 0.95);
    assert_eq!(s.selection.notes, vec![notes[0].id]);
    s.act(Command::Undo);
    assert_eq!(s.project().note_count(), 0);
    s.act(Command::Redo);
    assert_eq!(s.project().note_count(), 1);
}

#[test]
fn new_source_and_unplug_release_only_owned_voices() {
    let mut s = instrument();
    let (mut first, _) = keyboard(&mut s);
    first.receive(&[0x90, 60, 100], Instant::now());
    first.receive(&[0x90, 62, 80], Instant::now());
    s.pump();
    s.key_down(62, 0.5);
    first.receive(&[0x90, 64, 80], Instant::now());
    s.disconnect_midi();
    let (mut second, _) = keyboard(&mut s);
    first.receive(&[0x90, 67, 80], Instant::now());
    second.receive(&[0x90, 69, 55], Instant::now());
    s.pump();
    assert_eq!(s.held.len(), 2);
    assert!(s.held.contains_key(&(1, 69)));
    drop(second);
    assert!(s.pump());
    assert_eq!(s.midi_input.connected(), None);
    assert!(s.midi_input.error().is_some());
    assert_eq!(s.held.len(), 1);
    assert_eq!(s.held[&(1, 62)].velocity, 0.5);
}

#[test]
fn wake_is_coalesced_and_overflow_rearms_without_replaying_the_burst() {
    let mut s = instrument();
    let (mut keys, wakes) = keyboard(&mut s);
    keys.receive(&[0xf8], Instant::now());
    assert!(wakes.try_recv().is_err());
    keys.receive(&[0x90, 60, 127], Instant::now());
    keys.receive(&[0xb0, 64, 127], Instant::now());
    keys.receive(&[0x80, 60, 0], Instant::now());
    assert_eq!(wakes.try_iter().count(), 1);
    s.pump();
    assert_eq!(s.held.len(), 1);
    for _ in 0..2048 {
        keys.receive(&[0x90, 72, 64], Instant::now());
    }
    assert_eq!(wakes.try_iter().count(), 1);
    s.pump();
    assert!(s.held.is_empty());
    assert_eq!(s.midi_input.pedals, 0);
    keys.receive(&[0x90, 72, 127], Instant::now());
    assert_eq!(wakes.try_iter().count(), 1);
    s.pump();
    assert_eq!(s.held.len(), 1);
    keys.receive(&[0x90, 71, 100], Instant::now());
    s.act(Command::Panic);
    s.pump();
    assert!(s.held.is_empty());
}
