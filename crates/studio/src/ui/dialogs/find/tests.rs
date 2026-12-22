use super::*;
use rune::{Env, Runtime};

#[test]
fn bar_lookup_honors_meter_changes_and_rejects_positions_outside_the_bar() {
    let mut p = Project::blank("Short pickup");
    p.conductor = Conductor::new(
        vec![],
        vec![MeterPoint {
            beat: 3.,
            numerator: 6,
            denominator: 8,
        }],
    )
    .unwrap();
    assert_eq!(position(&p, "2"), Some(3.));
    assert_eq!(position(&p, "bar 2.5.2"), Some(5.125));
    assert_eq!(position(&p, "3.1"), Some(6.));
    for invalid in ["0", "1.4", "2.7", "2.3.5", "2.0", "2.4.3.5", "2000"] {
        assert!(position(&p, invalid).is_none(), "{invalid}");
    }
}

#[test]
fn arrow_and_enter_use_the_highlighted_result_even_for_identical_clip_names() {
    let s = Studio::new();
    let mut rt = Runtime::new(s, crate::ui::view, (720., 560.), Env::new(true, 1.));
    rt.frame(0.);
    rt.click("find");
    rt.frame(0.02);
    assert_eq!(rt.state.ui.modal, Some(Modal::Find));
    for c in "walk down".chars() {
        rt.key(Key::Text(c.to_string()).into());
        rt.frame(0.02);
    }
    let results = matches(&rt.state);
    let [Hit::Clip(_), Hit::Clip(id)] = results[..] else {
        panic!("expected two clips")
    };
    rt.key(Key::Down.into());
    rt.frame(0.02);
    assert_eq!(selection(&rt.state).index, 1);
    rt.key(Key::Enter.into());
    rt.frame(0.02);
    assert_eq!(rt.state.ui.modal, None);
    assert_eq!(rt.state.selection.clip, Some(id));
    assert!(!rt.state.session.dirty());
    assert!(!rt.state.ui.follow);
}
