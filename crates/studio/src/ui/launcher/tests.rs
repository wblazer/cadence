use super::*;
use rune::{Env, Runtime};

#[test]
fn songbook_launcher_shares_the_toolbar_at_both_window_sizes() {
    for size in [(480., 360.), (1280., 800.)] {
        let mut s = Studio::new();
        s.start_engine();
        s.open(crate::ui::Modal::Songbook);
        let revision = s.session.revision();
        let mut rt = Runtime::new(s, crate::ui::view, size, Env::new(true, 1.));
        rt.frame(0.);
        let mut last = 0.;
        let y = rt.find("new-song").unwrap().1;
        for key in [
            "new-song",
            "choose-import",
            "song-launch",
            "song-input",
            "song-options",
            "save-as",
        ] {
            let (x, row) = rt.find(key).unwrap();
            assert_eq!(row, y);
            assert!(last < x && x < size.0);
            last = x;
        }
        rt.click("song-launch");
        rt.frame(0.02);
        assert!(rt.state.launcher.active());
        assert!(!rt.state.status.playing);
        assert_eq!(rt.state.session.revision(), revision);
    }
}

#[test]
fn launcher_and_an_automation_drag_cannot_replace_each_others_edits() {
    use cadence_core::{Edit, Param, Point};
    let mut s = Studio::new();
    s.start_engine();
    let revision = s.session.revision();
    let mut rt = Runtime::new(
        s,
        |_: &Studio, _: &mut rune::Cx<Studio>| {
            el().size(300., 100.).on_drag(|s: &mut Studio, d, _| {
                if d.phase == rune::Phase::Up {
                    s.end_trial("Ride", d);
                } else if d.phase == rune::Phase::Move {
                    s.trial(&[Edit::Automate {
                        track: s.selection.track.unwrap(),
                        param: Param::Gain,
                        points: vec![Point {
                            beat: 0.,
                            value: d.x / 300.,
                        }],
                    }]);
                }
            })
        },
        (300., 100.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    rt.pointer_down(20., 50.);
    rt.pointer_move(120., 50.);
    rt.frame(0.02);
    assert!(rt.state.preview.is_some());
    rt.state.open_launcher();
    assert!(!rt.state.launcher.active());
    rt.pointer_up(120., 50.);
    rt.frame(0.02);
    assert!(rt.state.session.revision() > revision);
    let saved = rt.state.session.project().clone();
    rt.state.open_launcher();
    assert!(rt.state.launcher.active());
    for x in [150., 180.] {
        rt.pointer_down(20., 50.);
        rt.pointer_move(x, 50.);
        rt.frame(0.02);
        rt.pointer_up(x, 50.);
        rt.frame(0.02);
        assert!(!rt.state.hand_editing());
        assert_eq!(rt.state.session.project(), &saved);
        if !rt.state.status.playing {
            scene(&mut rt.state, 0, false);
            for _ in 0..200 {
                rt.state.pump();
                if rt.state.status.playing {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(rt.state.status.playing);
    }
    rt.state.perform(Act::Back { discard: true });
}

#[test]
fn launcher_runtime_click_pad_keyboard_and_cancel_exit_in_a_tile() {
    let mut s = Studio::new();
    s.start_engine();
    s.open_launcher();
    let mut rt = Runtime::new(s, crate::ui::view, (480., 360.), Env::new(true, 1.));
    rt.hooks.on_key_capture = Some(crate::ui::key_down);
    rt.frame(0.);
    let id = rt.state.selection.track.unwrap();
    rt.click(&format!("pad-{id}-0"));
    for _ in 0..200 {
        rt.state.pump();
        if rt.state.status.playing {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(rt.state.status.playing);
    rt.key(Key::Text("q".into()).into());
    rt.frame(0.02);
    assert_eq!(rt.state.launcher.jam.as_ref().unwrap().grid, Grid::TwoBars);
    rt.key(Key::Text("2".into()).into());
    rt.frame(0.02);
    rt.key(Key::Escape.into());
    rt.frame(0.02);
    assert!(rt.find("launch-discard").is_some());
    rt.click("launch-stay");
    rt.frame(0.02);
    assert!(rt.state.launcher.active());
    rt.click("launch-timeline");
    rt.frame(0.02);
    rt.click("launch-discard");
    rt.frame(0.02);
    assert!(!rt.state.launcher.active());
    assert!(rt.find("launch-page").is_none());
}
