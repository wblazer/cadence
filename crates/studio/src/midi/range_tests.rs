use super::*;
use cadence_core::{Conductor, Expression, MeterPoint, PerformancePoint, TempoPoint};

#[test]
fn crop_chases_controllers_before_retrigger_and_finishes_every_track() {
    let mut p = Project::blank("Steps");
    p.conductor = Conductor::new(
        vec![TempoPoint {
            beat: 8.,
            bpm: 165.,
            ramp: true,
        }],
        vec![
            MeterPoint {
                beat: 0.,
                numerator: 5,
                denominator: 8,
            },
            MeterPoint {
                beat: 2.5,
                numerator: 3,
                denominator: 4,
            },
        ],
    )
    .unwrap();
    let c = &mut p.tracks[0].clips[0];
    let note = |id, start, length, pitch| Note {
        id,
        pitch,
        start,
        length,
        velocity: 0.8,
    };
    c.notes = vec![
        note(3, 0., 1., 60),
        note(4, 0.5, 1., 62),
        note(5, 1., 3., 64),
        note(6, 3., 0.5, 66),
    ];
    let state = Expression {
        bend: -350,
        expression: 73,
        pressure: 38,
        ..Default::default()
    };
    c.performance = vec![
        PerformancePoint {
            beat: 0.,
            state: Expression {
                bend: 123,
                ..Default::default()
            },
        },
        PerformancePoint { beat: 0.5, state },
        PerformancePoint {
            beat: 2.,
            state: Expression {
                modulation: 65,
                ..state
            },
        },
        PerformancePoint {
            beat: 3.,
            state: Expression {
                modulation: 109,
                ..state
            },
        },
    ];
    let span = ExportSpan { start: 1., end: 3. };
    let mut bytes = vec![];
    write_span(&p, span, &mut bytes).unwrap();
    let smf = Smf::parse(&bytes).unwrap();
    for t in &smf.tracks {
        assert_eq!(t.iter().map(|e| e.delta.as_int()).sum::<u32>(), 1920);
    }
    let mut at = 0;
    let mut notes = vec![];
    let mut cc = vec![];
    let mut bends = vec![];
    for e in &smf.tracks[1] {
        at += e.delta.as_int();
        if let TrackEventKind::Midi { message, .. } = e.kind {
            match message {
                MidiMessage::NoteOn { key, .. } => {
                    assert_eq!(bends, [(0, -350)]);
                    assert_eq!(cc, [(0, 11, 73)]);
                    notes.push((at, key.as_int(), true));
                }
                MidiMessage::NoteOff { key, .. } => notes.push((at, key.as_int(), false)),
                MidiMessage::PitchBend { bend } => bends.push((at, bend.as_int())),
                MidiMessage::Controller { controller, value } => {
                    cc.push((at, controller.as_int(), value.as_int()))
                }
                _ => {}
            }
        }
    }
    assert_eq!(
        notes,
        [
            (0, 62, true),
            (0, 64, true),
            (480, 62, false),
            (1920, 64, false)
        ]
    );
    assert_eq!(bends, [(0, -350), (1920, 0)]);
    assert_eq!(
        cc,
        [(0, 11, 73), (960, 1, 65), (1920, 1, 0), (1920, 11, 127)]
    );
    let mut clock = Project::default();
    conductor::import(&mut clock, &smf, 960.).unwrap();
    assert_eq!(clock.measure(0.).numerator, 5);
    assert_eq!(clock.measure(1.5).numerator, 3);
    assert!((clock.seconds_at(2.) - p.seconds_between(1., 3.)).abs() < 1e-10);
    assert!(!has_notes_in(&p, ExportSpan { start: 4., end: 5. }));
}
