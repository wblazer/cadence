use crate::studio::Studio;
use cadence_core::{Author, Command};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn path(key: &str) -> String {
    env::var(key).unwrap()
}

fn state(value: &str) {
    let dest = path("FIXTURE_STATE");
    let next = format!("{dest}.new");
    fs::write(&next, value).unwrap();
    fs::rename(&next, &dest).unwrap();
}

fn wait(s: &mut Studio, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(s) {
        thread::park_timeout(Duration::from_secs(3));
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "missing wake: {:?} {:?}",
            s.midi_input.error(),
            s.notice
        );
        s.pump();
    }
}

fn request(s: &mut Studio, v: Value) -> Value {
    let mut socket = UnixStream::connect(path("CADENCE_SOCKET")).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    writeln!(socket, "{v}").unwrap();
    let t = thread::current();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(socket).read_line(&mut line).unwrap();
        tx.send(serde_json::from_str::<Value>(&line).unwrap())
            .unwrap();
        t.unpark();
    });
    let start = Instant::now();
    loop {
        thread::park_timeout(Duration::from_secs(3));
        assert!(start.elapsed() < Duration::from_secs(3));
        s.pump();
        if let Ok(reply) = rx.try_recv() {
            assert_eq!(reply["Ok"]["ok"], true, "{reply}");
            return reply["Ok"].clone();
        }
    }
}

#[test]
fn mock_alsa_controller_to_agent() {
    let home = path("CADENCE_HOME");
    assert!(home.contains("/daw-10/") && path("CADENCE_SOCKET").contains("/daw-10/"));
    let t = thread::current();
    let mut s = Studio::new();
    s.start(true, Arc::new(move || t.unpark())).unwrap();
    assert!(s.bridge_error.is_none());
    assert!(s.silent && s.status.device.is_none());
    s.act(Command::New { name: None });
    let baseline = s.session.revision();
    assert!(!s.midi_input.scanned());
    assert!(!fs::exists(path("FIXTURE_CALLS")).unwrap());
    println!("Launch: --silent engine; no sound device and zero MIDI calls.");
    state("X");
    s.refresh_midi();
    wait(&mut s, |s| !s.midi_input.busy());
    println!("Permission denied: {:?}", s.midi_input.error());
    assert!(s.midi_input.error().is_some());
    state("0");
    s.refresh_midi();
    wait(&mut s, |s| !s.midi_input.busy());
    assert!(
        s.midi_input.scanned() && s.midi_input.error().is_none() && s.midi_input.ports().is_empty()
    );
    state("1");
    s.refresh_midi();
    wait(&mut s, |s| !s.midi_input.busy());
    assert_eq!(s.midi_input.ports().len(), 1);
    assert!(s.midi_input.ports()[0].contains("Fennel"));
    state("R");
    s.connect_midi(0);
    wait(&mut s, |s| !s.midi_input.busy());
    assert!(s.midi_input.connected().is_none() && s.midi_input.error().is_some());
    assert!(
        !fs::read_to_string(path("FIXTURE_CALLS"))
            .unwrap()
            .contains("subscribe")
    );
    println!("No-device scan empty. Renamed source with reused ID refused before subscription.");
    state("1");
    s.refresh_midi();
    wait(&mut s, |s| !s.midi_input.busy());
    state("2");
    s.connect_midi(0);
    wait(&mut s, |s| !s.midi_input.busy());
    assert!(s.midi_input.connected().unwrap().contains("Fennel"));
    assert!(
        fs::read_to_string(path("FIXTURE_CALLS"))
            .unwrap()
            .contains("subscribe 55")
    );
    println!(
        "Another port added at index 0; connected to prior selection: {:?}",
        s.midi_input.connected()
    );
    let mut midi = fs::OpenOptions::new()
        .write(true)
        .open(path("FIXTURE_MIDI"))
        .unwrap();
    let mut times = Vec::new();
    for i in 0..1024 {
        thread::sleep(Duration::from_millis(2));
        let pressed = i % 2 == 0;
        let start = Instant::now();
        midi.write_all(&[0x90, 60, if pressed { 100 } else { 0 }])
            .unwrap();
        wait(&mut s, |s| s.held.contains_key(&(1, 60)) == pressed);
        times.push(start.elapsed().as_micros());
    }
    times.sort_unstable();
    println!(
        "FIFO write → midir ALSA handler → worker wake → Studio::pump → key state change + silent engine dispatch: 1,024 events at 2 ms spacing, µs p50={} p95={} p99={} max={}",
        times[512], times[972], times[1013], times[1023]
    );
    assert_eq!(s.session.revision(), baseline);
    assert!(s.project().note_count() == 0 && s.recording.is_none());
    s.transport(Command::Record { enabled: true }, Author::You)
        .unwrap();
    let beat = Duration::from_secs_f64(60. / s.project().bpm);
    midi.write_all(&[0x90, 67, 83, 0xb0, 64, 127, 0x80, 67, 0])
        .unwrap();
    thread::sleep(beat / 2);
    s.pump();
    assert_eq!(s.held[&(1, 67)].velocity, 83. / 127.);
    assert!(s.recording.as_ref().unwrap().notes.is_empty());
    thread::sleep(beat / 2);
    midi.write_all(&[0xb0, 64, 0]).unwrap();
    wait(&mut s, |s| s.held.is_empty());
    s.transport(Command::Record { enabled: false }, Author::You)
        .unwrap();
    s.stop(false);
    let read = || json!({"command":{"op":"clip","clip":2}});
    let clip = request(&mut s, read());
    println!(
        "After ½-beat UI stall and 1-beat sustain, agent reads committed take via private socket: {}",
        clip["data"]["notes"]
    );
    let note = &clip["data"]["notes"][0];
    assert_eq!(note["pitch"], 67);
    assert_eq!(note["start"], 0.);
    assert_eq!(note["length"], 0.95);
    let edit = request(
        &mut s,
        json!({"if_revision":clip["revision"],"command":{"op":"edit","label":"Raise recorded G","edits":[{"op":"transpose","clip":2,"semitones":2,"notes":[note["id"]]}]}}),
    );
    assert_eq!(s.clip().unwrap().notes[0].pitch, 69);
    request(
        &mut s,
        json!({"if_revision":edit["revision"],"command":{"op":"undo"}}),
    );
    assert_eq!(s.clip().unwrap().notes[0].pitch, 67);
    println!("Agent transposed same note 67 → 69 in studio, then undo restored 67.");
    midi.write_all(&[0x90, 71, 50]).unwrap();
    wait(&mut s, |s| !s.held.is_empty());
    let start = Instant::now();
    state("0");
    wait(&mut s, |s| s.midi_input.connected().is_none());
    assert!(s.held.is_empty() && s.midi_input.error().is_some());
    println!(
        "Unplug with held note: {:?} after {:?}; held={}",
        s.midi_input.error(),
        start.elapsed(),
        s.held.len()
    );
}
