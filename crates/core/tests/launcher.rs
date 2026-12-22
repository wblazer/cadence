use cadence_core::*;
use std::sync::Arc;

fn score() -> Project {
    let mut p = Project::blank("Switch");
    p.bpm = 93.;
    p.conductor = Conductor::new(
        vec![TempoPoint {
            beat: 10.,
            bpm: 176.,
            ramp: true,
        }],
        vec![MeterPoint {
            beat: 1.75,
            numerator: 7,
            denominator: 16,
        }],
    )
    .unwrap();
    let c = &mut p.tracks[0].clips[0];
    c.start = 9.7;
    c.length = 1.625;
    c.notes.push(Note {
        id: 3,
        start: 0.125,
        length: 1.5,
        pitch: 47,
        velocity: 1.,
    });
    p.tracks[0].automation.push(Automation {
        param: Param::Gain,
        points: vec![
            Point {
                beat: 1.,
                value: 0.,
            },
            Point {
                beat: 20.,
                value: 1.,
            },
        ],
    });
    p.validate().unwrap();
    p
}

fn take(clip: u64, start: f64, end: f64, once: bool) -> Edit {
    Edit::LaunchTake {
        runs: vec![LaunchRun {
            clip,
            start,
            end,
            once,
        }],
        end,
    }
}

#[test]
fn launcher_capture_repeats_expression_and_remaps_the_record_pin() {
    let mut p = score();
    let clip = &mut p.tracks[0].clips[0];
    clip.performance = vec![
        PerformancePoint {
            beat: 0.,
            state: Expression {
                bend: 1024,
                ..Default::default()
            },
        },
        PerformancePoint {
            beat: 1.1,
            state: Expression {
                bend: 4096,
                ..Default::default()
            },
        },
    ];
    p.midi.track = Some(1);
    p.midi.clip = Some(2);
    p.validate().unwrap();
    let q = p
        .apply(&[take(2, 0.19, 4.32, false)], 80, &[])
        .unwrap()
        .project;
    q.validate().unwrap();
    assert_eq!(q.midi.clip, Some(80));
    assert_eq!(
        q.tracks[0].clips[1].performance,
        p.tracks[0].clips[0].performance
    );
    assert_eq!(q.tracks[0].clips[2].performance.len(), 1);
    assert_eq!(q.tracks[0].clips[2].performance[0].state.bend, 1024);
}

#[test]
fn launcher_take_has_new_ids_exact_cuts_automation_and_an_unchanged_clock() {
    let p = score();
    let change = p.apply(&[take(2, 0.19, 4.32, false)], 80, &[]).unwrap();
    let q = change.project;
    assert_eq!(q.length, 4.32);
    assert_eq!(q.loop_end, q.length);
    assert!(!q.looping);
    assert!(q.clip(2).is_none());
    assert_eq!(change.created.clips, vec![80, 82, 84]);
    assert_eq!(change.created.notes, vec![81, 83, 85]);
    let last = q.clip(84).unwrap().1;
    assert!((last.start + last.length - q.length).abs() < 1e-10);
    assert_eq!(last.notes[0].length, last.length - 0.125);
    for i in 0..=432 {
        let beat = i as f64 / 100.;
        assert_eq!(p.measure(beat).index, q.measure(beat).index);
        assert!((p.seconds_at(beat) - q.seconds_at(beat)).abs() < 1e-12);
        assert!(
            (p.tracks[0].value_at(Param::Gain, beat) - q.tracks[0].value_at(Param::Gain, beat))
                .abs()
                < 1e-6
        );
    }
    let once = p.apply(&[take(2, 0.19, 8., true)], 80, &[]).unwrap();
    assert_eq!(once.project.clip_count(), 1);
}

#[test]
fn launcher_take_keeps_the_sampler_source_even_when_only_midi_was_launched() {
    let mut p = score();
    let sample = Arc::new(Sample {
        name: "Ice".into(),
        sample_rate: 8000,
        disk: None,
        frames: vec![[0.5, 0.5]; 8000],
    });
    p.media.push(Media {
        id: 4,
        sample: sample.clone(),
    });
    p.tracks[0].patch.instrument = Instrument::Sampler;
    p.tracks[0].clips.push(Clip {
        id: 5,
        name: "Flake".into(),
        start: 0.07,
        length: 0.1,
        audio: Some(AudioRegion {
            source: 4,
            ..Default::default()
        }),
        ..Default::default()
    });
    p.validate().unwrap();
    let take = p.apply(&[take(2, 0., 8., false)], 7, &[]).unwrap().project;
    assert_eq!(take.tracks[0].sample_source, Some(4));
    assert!(Arc::ptr_eq(take.sample(4).unwrap(), &sample));
}

#[test]
fn launcher_takes_reject_conflicts_tiny_fragments_and_oversized_expansions() {
    let p = score();
    let bad = [
        take(2, 0., 0., false),
        take(2, 0., f64::NAN, false),
        take(2, 0., MAX_BEATS, false),
        take(2, 0., MAX_BEATS + 1., true),
        take(400, 0., 1., false),
        take(2, 0.99999, 1., true),
    ];
    for edit in bad {
        assert!(p.apply(&[edit], 8, &[]).is_err());
    }
    let run = LaunchRun {
        clip: 2,
        start: 1.,
        end: 2.,
        once: false,
    };
    assert!(
        p.apply(
            &[Edit::LaunchTake {
                runs: vec![run; 2],
                end: 3.
            }],
            8,
            &[]
        )
        .is_err()
    );
    let mut s = Session::new(p.clone()).unwrap();
    assert!(
        s.propose(
            "Take",
            Author::Agent,
            vec![take(2, 0., MAX_BEATS, false)],
            &[]
        )
        .is_err()
    );
    assert!(s.variation().is_none());
    assert_eq!(s.original().as_ref(), &p);
}

#[test]
fn launcher_grid_obeys_partial_measures_and_denominator_pulses() {
    let p = score();
    use LaunchGrid::*;
    for grid in [Now, HalfPulse, Pulse, Bar, TwoBars] {
        assert_eq!(grid.boundary(&p, 0.), 0.);
    }
    assert_eq!(Bar.boundary(&p, 0.01), 1.75);
    assert_eq!(TwoBars.boundary(&p, 0.01), 3.5);
    assert_eq!(Pulse.boundary(&p, 1.70), 1.75);
    assert_eq!(HalfPulse.boundary(&p, 1.8), 1.875);
    assert_eq!(Pulse.boundary(&p, 1.87), 2.);
    assert_eq!(Bar.boundary(&p, 1.75), 3.5);
    assert_eq!(TwoBars.boundary(&p, 3.5), 7.);
    assert_eq!(Now.boundary(&p, 4.017), 4.017);
}
