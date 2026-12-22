use super::*;
use rune::{Env, Runtime};

#[test]
fn draft_and_channel_controls_leave_project_master_and_revision_untouched() {
    let mut s = Studio::startup(true);
    s.start_engine();
    s.silent = false;
    s.open(Modal::AudioSetup);
    let project = s.session.project().clone();
    let revision = s.session.revision();
    let mut rt = Runtime::new(s, crate::ui::view, (930., 715.), Env::new(true, 1.));
    rt.frame(0.);
    let mut click = |key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
        rt.state.audio.draft.clone()
    };
    assert_eq!(click("profile-128").output.profile, Profile::Live);
    assert_eq!(click("rate-44.1").output.rate, Some(44100));
    assert_eq!(click("ch-mono").input.channels, Channels::Mono(1));
    assert_eq!(click("ch-more").input.channels, Channels::Mono(2));
    assert_eq!(click("ch-stereo").input.channels, Channels::Stereo(2));
    assert_eq!(click("ch-less").input.channels, Channels::Stereo(1));
    assert_eq!(click("audio-revert"), rt.state.audio.active);
    assert_eq!(rt.state.session.revision(), revision);
    assert!(std::sync::Arc::ptr_eq(rt.state.session.project(), &project));
    assert_eq!(rt.state.project().master, project.master);
    assert!(!rt.state.audio.opening() && !rt.state.audio.checking());
}

#[test]
fn compact_panel_switches_sections_without_starting_a_microphone() {
    let mut s = Studio::startup(true);
    s.start_engine();
    s.silent = false;
    s.open(Modal::AudioSetup);
    assert!(s.ui.editing_dialog());
    let mut rt = Runtime::new(s, crate::ui::view, (480., 360.), Env::new(true, 1.));
    rt.frame(0.);
    assert!(rt.find("output-device").is_some());
    let (x, y) = rt.find("audio-in-tab").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
    for key in [
        "input-device",
        "ch-auto",
        "ch-mono",
        "ch-stereo",
        "audio-check",
        "audio-done",
    ] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            (0. ..480.).contains(&x) && (0. ..360.).contains(&y),
            "{key}: {x} {y}"
        );
    }
    assert!(rt.state.input.take.is_none());
    assert!(!rt.state.audio.checking() && !rt.state.audio.scanning());
}
