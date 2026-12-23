use super::*;

fn request() -> Command {
    Command::Sketch {
        cells: "E4:1/2 G4:1/2 D5+B5!0.743 . G4<0.02".into(),
        start: 0.,
        repeats: Some(2),
    }
}

fn render(s: &mut Studio) -> Completion {
    let Outcome::Later(job) = s.run_command(request(), Author::Agent).unwrap() else {
        panic!()
    };
    let snapshot = s.session.project().clone();
    let done = storage::run(
        Path::new(""),
        &mut storage::Recovery::default(),
        job,
        &snapshot,
    );
    assert!(matches!(done, Ok(Done::Sketch(_))));
    Completion {
        done,
        revision: s.session.revision(),
        snapshot,
        author: Author::Agent,
        call: None,
    }
}

#[test]
fn sketch_is_only_available_in_blood() {
    let mut s = Studio::startup(true);
    assert!(s.run_command(request(), Author::Agent).is_err());
    s.headless = true;
    s.act(Command::Propose {
        label: "Existing take".into(),
        edits: vec![Edit::Tempo { bpm: 81. }],
    });
    assert!(s.run_command(request(), Author::Agent).is_err());
    assert_eq!(s.session.variation().unwrap().entry.label, "Existing take");
}

#[test]
#[ignore = "needs CADENCE_NOTATION"]
fn sketch_preserves_an_occupied_expressive_clip_and_rechecks_after_parsing() {
    let mut s = Studio::startup(true);
    s.headless = true;
    let mut a = s.project().clone();
    a.tracks[0].solo = true;
    let c = &mut a.tracks[0].clips[0];
    c.notes.push(Note {
        id: 3,
        pitch: 67,
        start: 0.024,
        length: 0.935,
        velocity: 0.743,
    });
    c.performance.push(PerformancePoint {
        beat: 0.1,
        state: Expression {
            bend: -275,
            pressure: 10,
            ..Default::default()
        },
    });
    s.session = Session::new(a.clone()).unwrap();
    let first = render(&mut s);
    let late = render(&mut s);
    s.finish(first);
    assert!(!s.status.playing);
    let b = s.project().clone();
    assert_eq!(b.tracks[0], a.tracks[0]);
    assert_eq!(b.tracks.len(), 2);
    assert!(b.tracks[1].solo);
    let added = &b.tracks[1].clips[0];
    assert_eq!(s.selection.clip, Some(added.id));
    assert_eq!(added.length, 8.);
    assert_eq!(added.notes.len(), 10);
    assert_eq!(added.notes[8].velocity, 0.743);
    assert!((added.notes[9].start - 6.98).abs() < 1e-8);
    s.act(Command::Compare { side: Side::A });
    assert_eq!(s.project(), &a);
    s.act(Command::Discard);
    s.finish(late);
    assert!(s.session.variation().is_none());
    assert_eq!(s.project(), &a);
    let again = render(&mut s);
    s.finish(again);
    s.act(Command::Keep);
    assert_eq!(s.project(), &b);
    s.act(Command::Undo);
    assert_eq!(s.project(), &a);
}
