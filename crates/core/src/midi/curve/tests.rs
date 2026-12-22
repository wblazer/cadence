use super::*;

fn wheel() -> Clip {
    Clip {
        length: 8.,
        performance: (0..=9)
            .map(|i| PerformancePoint {
                beat: i as f64 / 2.,
                state: Expression {
                    bend: 400 * i,
                    modulation: 2 * i as u8,
                    brightness: 46 + 4 * i as u8,
                    expression: 100 - 7 * i as u8,
                    pressure: 100,
                },
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn range_chases_four_other_controllers_even_at_collisions_and_restores_the_end() {
    let before = wheel();
    for lane in [
        Controller::Bend,
        Controller::Modulation,
        Controller::Brightness,
        Controller::Expression,
        Controller::Pressure,
    ] {
        for (start, end) in [(0., 8.), (1., 2.), (0.75, 2.25), (2., 4.75), (5., 6.)] {
            let mut clip = before.clone();
            let points = [
                Point {
                    beat: start,
                    value: 43.,
                },
                Point {
                    beat: (start + end) / 2.,
                    value: 115.,
                },
            ];
            clip.write_controller(lane, start, end, &points).unwrap();
            clip.validate_performance().unwrap();
            for i in 0..8 * 32 {
                let at = i as f64 / 32.;
                let mut original = before.expression_at(at);
                if (start..end).contains(&at) {
                    lane.set(&mut original, if at < points[1].beat { 43 } else { 115 });
                }
                assert_eq!(clip.expression_at(at), original);
            }
            for point in before
                .performance
                .iter()
                .filter(|p| !(start..end).contains(&p.beat))
            {
                assert!(clip.performance.contains(point));
            }
        }
    }
}

#[test]
fn range_clear_uses_midi_defaults_not_zero_and_removes_empty_snapshots() {
    let mut c = wheel();
    for key in [
        Controller::Bend,
        Controller::Modulation,
        Controller::Brightness,
        Controller::Expression,
        Controller::Pressure,
    ] {
        c.write_controller(key, 0., c.length, &[]).unwrap();
        assert_eq!(key.get(c.expression_at(1.)), key.get(Expression::default()));
    }
    assert!(c.performance.is_empty());
    c.write_controller(
        Controller::Bend,
        0.,
        4.,
        &[Point {
            beat: 0.,
            value: -8192.,
        }],
    )
    .unwrap();
    assert_eq!(c.expression_at(3.).bend, -8192);
    assert_eq!(c.expression_at(4.), Expression::default());
}

#[test]
fn illegal_steps_rejected_before_mutation() {
    let mut c = wheel();
    let p = |beat, value| Point { beat, value };
    for steps in [
        vec![p(0., 128.)],
        vec![p(0., -1.)],
        vec![p(0., 4.5)],
        vec![p(0.01, 20.)],
        vec![p(0., 42.), p(0., 30.)],
        vec![p(0., 42.), p(4., 30.)],
        vec![p(0., 42.), p(3., 30.), p(2., 20.)],
    ] {
        assert!(
            c.write_controller(Controller::Pressure, 0., 4., &steps)
                .is_err()
        );
    }
    for (a, b) in [(-1., 2.), (0., 9.), (2., 2.), (3., 2.)] {
        assert!(c.write_controller(Controller::Bend, a, b, &[]).is_err());
    }
    assert_eq!(c, wheel());
}

#[test]
fn switching_to_a_does_not_let_a_range_from_b_overwrite_the_original() {
    use crate::{Author, Edit, Session, Side};
    let mut session = Session::new(Project::blank("Wheels")).unwrap();
    let edits = vec![Edit::PerformanceRange {
        clip: 2,
        controller: Controller::Bend,
        start: 1.,
        end: 2.,
        points: vec![Point {
            beat: 1.,
            value: -4096.,
        }],
    }];
    session
        .propose("Bend", Author::Agent, edits.clone(), &[])
        .unwrap();
    let rev = session.revision();
    for side in [Side::B, Side::A] {
        session.compare(side).unwrap();
        assert!(session.stage(&edits, &[]).is_err());
        assert_eq!(session.variation().unwrap().side, side);
        assert_eq!(session.revision(), rev);
    }
    session.keep().unwrap();
    assert_eq!(
        session.project().clip(2).unwrap().1.expression_at(1.).bend,
        -4096
    );
    session.undo().unwrap();
    assert!(session.project().clip(2).unwrap().1.performance.is_empty());
}

#[test]
fn old_song_and_a_hundred_thousand_events_survive_a_local_correction() {
    let mut p = Project::blank("Old");
    let baseline = p.resources().score;
    let old = serde_json::to_string(&p).unwrap();
    assert!(!old.contains("performance"));
    let reopened: Project = serde_json::from_str(&old).unwrap();
    reopened.validate().unwrap();
    assert_eq!(reopened.resources().score, baseline);
    let n = 100_000;
    p.tracks[0].clips[0].performance = (0..n)
        .map(|i| PerformancePoint {
            beat: i as f64 / n as f64,
            state: Expression {
                bend: (i % 8192) as i16,
                ..Default::default()
            },
        })
        .collect();
    p.validate().unwrap();
    let old = p.tracks[0].clips[0].performance.clone();
    let c = &mut p.tracks[0].clips[0];
    c.write_controller(
        Controller::Pressure,
        0.5,
        0.6,
        &[Point {
            beat: 0.5,
            value: 95.,
        }],
    )
    .unwrap();
    assert_eq!(c.expression_at(0.59999).pressure, 95);
    assert_eq!(c.expression_at(0.6).pressure, 0);
    c.write_controller(Controller::Pressure, 0.5, 0.6, &[])
        .unwrap();
    assert_eq!(c.performance, old);
}
