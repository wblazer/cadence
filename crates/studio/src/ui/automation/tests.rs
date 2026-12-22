use super::*;
use rune::{Env, Mods, PhysicalInput, PointerButton, Runtime, WheelEvent};

fn studio() -> Studio {
    let mut s = Studio::startup(true);
    s.edit(
        "Wheels",
        vec![Edit::Performance {
            clip: 2,
            points: (0..2048)
                .map(|i| PerformancePoint {
                    beat: i as f64 / 128.,
                    state: Expression {
                        bend: [0, 1024, 0, -1024][i / 64 % 4],
                        pressure: (i % 83) as u8,
                        expression: (127 - i % 65) as u8,
                        brightness: (i % 77) as u8,
                        modulation: (i % 119) as u8,
                    },
                })
                .collect(),
        }],
    );
    assert_eq!(s.clip().unwrap().performance.len(), 2048);
    s
}

fn open(s: Studio, size: (f32, f32)) -> Runtime<Studio> {
    let mut rt = Runtime::new(s, crate::ui::view, size, Env::new(true, 1.));
    rt.frame(0.);
    rt
}

#[test]
fn small_tile_keeps_the_midi_tools_separate_from_pressure_and_clear() {
    for w in [480., 539., 540., 690.] {
        let mut rt = open(studio(), (w, 360.));
        let revision = rt.state.session.revision();
        rt.click("midi-lane-5");
        assert_eq!(rt.state.ui.roll.controller, Some(Controller::Pressure));
        let mut last = rt.find("midi-lane-5").unwrap().0;
        for button in [
            "curve-Draw",
            "curve-Line",
            "curve-Point",
            "curve-Erase",
            "curve-snap",
            "curve-clear",
        ] {
            let (x, _) = rt.find(button).unwrap();
            assert!(x - last >= 34. && x < w - 10., "{button} at {x} in {w}");
            last = x;
        }
        rt.click("midi-lane-0");
        assert_eq!(rt.state.ui.roll.controller, None);
        assert_eq!(rt.state.session.revision(), revision);
    }
}

#[test]
#[ignore = "native curve preview and frame timing"]
fn dense_drag() {
    for n in [637, 12288, 81920] {
        let mut s = Studio::startup(true);
        s.edit(
            "Take",
            vec![Edit::Performance {
                clip: 2,
                points: (0..n)
                    .map(|i| PerformancePoint {
                        beat: 16. * i as f64 / n as f64,
                        state: Expression {
                            bend: (i % 1000) as i16 * 10 - 5000,
                            expression: (i % 127) as u8,
                            ..Default::default()
                        },
                    })
                    .collect(),
            }],
        );
        let mut rt = open(s, (1280., 800.));
        rt.click("midi-lane-1");
        let (x, y) = rt.find("performance").unwrap();
        let rev = rt.state.session.revision();
        let mut times = vec![];
        rt.pointer_down(x - 400., y);
        rt.frame(0.01);
        for i in 1..=100 {
            let t = std::time::Instant::now();
            rt.pointer_move(x - 400. + 8. * i as f32, y + 32. * (i as f32 * 0.25).sin());
            rt.frame(0.01);
            times.push(t.elapsed().as_micros());
        }
        rt.pointer_up(x + 400., y);
        rt.frame(0.01);
        assert_eq!(rt.state.session.revision(), rev + 1);
        times.sort_unstable();
        eprintln!(
            "{n} snapshots · 100 pointer_move + frame (µs): median {} p95 {} max {}",
            times[49], times[94], times[99]
        );
    }
}

fn drag(rt: &mut Runtime<Studio>, points: &[(f32, f32)], mods: Mods, button: PointerButton) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.frame(0.01);
    rt.button_down(points[0].0, points[0].1, button);
    rt.frame(0.01);
    for &(x, y) in &points[1..] {
        rt.pointer_move(x, y);
        rt.frame(0.01);
    }
    let (x, y) = points[points.len() - 1];
    rt.button_up(x, y, button);
    rt.frame(0.01);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    rt.frame(0.01);
}

#[test]
fn backwards_ramp_draw_over_retrace_and_undo_keep_unrelated_steps() {
    let mut rt = open(studio(), (1280., 800.));
    rt.click("midi-lane-1");
    let (x, y) = rt.find("performance").unwrap();
    let before = rt.state.session.project().clone();
    let r = rt.state.session.revision();
    drag(
        &mut rt,
        &[(x + 126., y - 32.), (x - 126., y + 32.)],
        Mods::SHIFT,
        PointerButton::Primary,
    );
    assert_eq!(rt.state.session.revision(), r + 1);
    let c = rt.state.clip().unwrap();
    let old = before.clip(2).unwrap().1;
    assert!(c.expression_at(6.5).bend < -1500);
    assert!(c.expression_at(9.5).bend > 1500);
    for i in 0..4096 {
        let t = i as f64 / 256.;
        let mut state = c.expression_at(t);
        if (6. ..10.).contains(&t) {
            state.bend = old.expression_at(t).bend;
        }
        assert_eq!(state, old.expression_at(t));
    }
    let ramp = c.performance.clone();
    drag(
        &mut rt,
        &[
            (x, y - 23.),
            (x + 155., y + 20.),
            (x + 63., y - 16.),
            (x - 100., y + 41.),
        ],
        Mods::NONE,
        PointerButton::Primary,
    );
    assert_eq!(rt.state.session.revision(), r + 2);
    let c = rt.state.clip().unwrap();
    assert!(c.expression_at(8.).bend < 0);
    assert!(c.expression_at(9.).bend > 0);
    assert!(c.expression_at(10.3).bend < 0);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.clip().unwrap().performance, ramp);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &before);
}

#[test]
fn time_locked_one_unit_tune_and_secondary_remove_follow_real_changes_not_snapshots() {
    let mut rt = open(studio(), (1280., 800.));
    rt.click("midi-lane-1");
    let (x, y) = rt.find("performance").unwrap();
    let mods = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    drag(
        &mut rt,
        &[(x, y), (x + 25., y - 3.)],
        mods,
        PointerButton::Primary,
    );
    let c = rt.state.clip().unwrap();
    assert_eq!(c.expression_at(7.99).bend, -1024);
    assert_eq!(c.expression_at(8.).bend, 3);
    assert_eq!(c.expression_at(8.49).bend, 3);
    assert_eq!(c.expression_at(8.5).bend, 1024);
    drag(&mut rt, &[(x, y)], Mods::NONE, PointerButton::Secondary);
    let c = rt.state.clip().unwrap();
    assert_eq!(c.expression_at(8.).bend, -1024);
    assert_eq!(c.expression_at(8.49).bend, -1024);
    assert_eq!(c.expression_at(8.5).bend, 1024);
    drag(
        &mut rt,
        &[(x - 64., y), (x + 64., y)],
        Mods::NONE,
        PointerButton::Secondary,
    );
    let c = rt.state.clip().unwrap();
    assert_eq!(c.expression_at(6.99).bend, 1024);
    assert_eq!(c.expression_at(7.5).bend, 0);
    assert_eq!(c.expression_at(8.5).bend, 0);
    assert_eq!(c.expression_at(9.5).bend, -1024);
}

#[test]
fn stale_cancel_and_comparison_on_either_side_do_not_commit_or_lose_take() {
    let mut rt = open(studio(), (540., 420.));
    rt.click("midi-lane-4");
    let (x, y) = rt.find("performance").unwrap();
    let before = rt.state.session.project().clone();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 90., y + 8.);
    rt.frame(0.02);
    assert!(rt.state.hand_editing() && rt.state.preview.is_some());
    rt.cancel_pointer();
    rt.frame(0.02);
    assert!(!rt.state.hand_editing());
    assert_eq!(rt.state.project(), before.as_ref());
    rt.pointer_down(x, y);
    rt.frame(0.02);
    let change = rt
        .state
        .session
        .stage(&[Edit::Master { gain: 0.53 }], &[])
        .unwrap();
    rt.state
        .session
        .commit("Other", Author::Agent, change.project)
        .unwrap();
    rt.pointer_up(x + 60., y + 10.);
    rt.frame(0.02);
    assert!(!rt.state.hand_editing());
    assert_eq!(rt.state.project().master, 0.53);
    assert_eq!(rt.state.clip().unwrap(), before.clip(2).unwrap().1);
    rt.state.act(Command::Propose {
        label: "Agent".into(),
        edits: vec![Edit::Master { gain: 0.75 }],
    });
    for side in [Side::B, Side::A] {
        rt.state.act(Command::Compare { side });
        rt.frame(0.02);
        assert_eq!(rt.state.ui.roll.controller, Some(Controller::Brightness));
        let (x, y) = rt.find("performance").unwrap();
        drag(
            &mut rt,
            &[(x, y), (x + 60., y + 4.)],
            Mods::NONE,
            PointerButton::Primary,
        );
        rt.click("curve-clear");
        assert!(!rt.state.hand_editing());
        assert_eq!(rt.state.session.variation().unwrap().side, side);
        assert_eq!(rt.state.clip().unwrap(), before.clip(2).unwrap().1);
    }
}

#[test]
fn track_brush_keeps_original_interpolation_outside_and_pans_the_actual_arrangement() {
    let mut s = Studio::startup(true);
    s.edit(
        "Ride",
        vec![Edit::Automate {
            track: 1,
            param: Param::Gain,
            points: vec![
                Point {
                    beat: 0.,
                    value: 1.,
                },
                Point {
                    beat: 6.,
                    value: 0.3,
                },
                Point {
                    beat: 14.,
                    value: 1.8,
                },
            ],
        }],
    );
    s.show_panel(Panel::Automation);
    s.ui.beats = 8.;
    let mut rt = open(s, (1280., 800.));
    let before = rt.state.session.project().clone();
    rt.click("curve-Line");
    let (x, y) = rt.find("automation-canvas").unwrap();
    drag(
        &mut rt,
        &[(x + 263., y - 55.), (x - 263., y + 30.)],
        Mods::NONE,
        PointerButton::Primary,
    );
    let t = rt.state.track().unwrap();
    for i in 0..=512 {
        let at = i as f64 / 32.;
        if !(2. ..=6.).contains(&at) {
            assert!(
                (t.value_at(Param::Gain, at) - before.tracks[0].value_at(Param::Gain, at)).abs()
                    < 0.000001
            );
        }
    }
    assert!(t.value_at(Param::Gain, 5.9) > 1.2);
    assert!(t.value_at(Param::Gain, 2.1) < 0.9);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &before);
    rt.wheel_event(WheelEvent::new(-50., 0.).at(x, y));
    rt.frame(0.02);
    assert!(rt.state.ui.start > 0. && !rt.state.ui.follow);
    let mut wheel = WheelEvent::new(0., 40.).at(x, y);
    wheel.mods.ctrl = true;
    rt.wheel_event(wheel);
    rt.frame(0.02);
    assert!(rt.state.ui.beats < 8.);
    let prior = rt.state.ui.start;
    rt.button_down(x, y, PointerButton::Middle);
    rt.pointer_move(x - 100., y);
    rt.frame(0.02);
    assert!(rt.state.ui.start > prior);
    rt.cancel_pointer();
    rt.frame(0.02);
    assert_eq!(rt.state.ui.start, prior);
}
