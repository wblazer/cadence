use super::*;
use rune::{Env, Runtime};

#[test]
fn navigation_queries_show_the_gestures_before_the_mixer_or_follow() {
    let mut s = Studio::new();
    for query in ["pan", "scroll", "pan time", "scroll tracks"] {
        s.ui.dialog.input = TextEdit::new(query.to_owned());
        let hits = matches(&s);
        assert!(matches!(
            hits[0],
            Hit::Command(Action {
                target: Target::Open(Modal::Help),
                ..
            })
        ));
        assert!(
            !hits
                .iter()
                .any(|h| matches!(h, Hit::Command(a) if a.name == "Stop stuck notes"))
        );
    }
    s.ui.dialog.input = TextEdit::new("pan".to_owned());
    assert!(
        matches(&s)
            .iter()
            .any(|h| matches!(h, Hit::Command(a) if a.name == "Mixer"))
    );
}

#[test]
fn tiny_songbook_gives_mouse_access_to_devices_search_and_navigation() {
    for (key, modal) in [
        ("book-audio", Modal::AudioSetup),
        ("book-midi", Modal::Midi),
        ("book-find", Modal::Find),
        ("book-help", Modal::Help),
    ] {
        let mut s = Studio::new();
        s.silent = true;
        let rev = s.session.revision();
        s.toggle_fit();
        let mut rt = Runtime::new(s, crate::ui::view, (480., 360.), Env::new(true, 1.));
        rt.frame(0.);
        rt.click("songbook");
        rt.frame(0.02);
        rt.click(key);
        rt.frame(0.02);
        assert_eq!(rt.state.ui.modal, Some(modal));
        if modal == Modal::Help {
            rt.click("help-fit");
            rt.frame(0.02);
            assert!(rt.state.ui.modal.is_none());
            assert_eq!(rt.state.ui.beats, 64.);
        }
        assert_eq!(rt.state.session.revision(), rev);
        assert!(!rt.state.status.playing);
    }
}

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
fn track_rows_and_stable_agent_ids_reach_the_same_result() {
    let mut s = Studio::new();
    let track = &s.project().tracks[6];
    let id = track.id;
    let clip = track.clips[0].id;
    for query in ["track 7".to_owned(), format!("Track #{id}")] {
        s.ui.dialog.input = TextEdit::new(query);
        assert!(matches!(matches(&s)[..], [Hit::Track(found)] if found == id));
    }
    s.ui.dialog.input = TextEdit::new(format!("clip #{clip}"));
    assert!(matches!(matches(&s)[..], [Hit::Clip(found)] if found == clip));
    for query in ["track 0", "track 99999999999999999999999999", "clip #0"] {
        s.ui.dialog.input = TextEdit::new(query.to_owned());
        assert!(matches(&s).is_empty());
    }
}

#[test]
fn clock_selects_the_position_and_never_runs_a_matching_command() {
    let mut rt = Runtime::new(
        Studio::new(),
        crate::ui::view,
        (1280., 800.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    rt.click("time");
    rt.frame(0.02);
    assert!(rt.state.ui.dialog.position_only);
    rt.key(Key::Text("mixer".into()).into());
    rt.frame(0.02);
    rt.key(Key::Enter.into());
    rt.frame(0.02);
    assert_eq!(rt.state.ui.modal, Some(Modal::Find));
    assert!(matches(&rt.state).is_empty());
    rt.click("dialog-close");
    rt.click("time");
    rt.frame(0.02);
    rt.key(Key::Text("17.3.4".into()).into());
    rt.frame(0.02);
    rt.key(Key::Enter.into());
    rt.frame(0.02);
    assert!(rt.state.ui.modal.is_none());
    assert_eq!(rt.state.status.beat, 66.75);
    assert_eq!(rt.state.ui.start, 64.);
    assert!(!rt.state.session.dirty());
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
