use super::*;
use crate::ui::view;
use rune::{Env, MagnifyEvent, Runtime};

fn studio(s: Studio, size: (f32, f32)) -> Runtime<Studio> {
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.));
    rt.frame(0.);
    rt
}

fn move_middle(rt: &mut Runtime<Studio>, x: f32, y: f32, dx: f32, dy: f32) {
    rt.button_down(x, y, PointerButton::Middle);
    rt.frame(0.02);
    assert!(rt.state.panning());
    rt.pointer_move(x + dx, y + dy);
    rt.frame(0.02);
}

#[test]
fn back_zooms_in_when_the_old_view_is_longer_than_the_song() {
    let mut s = Studio::startup(true);
    s.ui.beats = s.project().length;
    s.ui.navigation.restore = Some((50., 128.));
    assert!(s.pan_hint().contains("whole song"));
    s.toggle_fit();
    assert!(s.ui.beats < s.project().length);
    assert_eq!(s.ui.start, 0.);
    assert!(s.pan_hint().contains("start"));
    s.ui.start = s.project().length - s.ui.beats;
    assert!(s.pan_hint().contains("end"));
}

#[test]
fn drag_pans_from_clips_headers_and_ruler_without_touching_music() {
    let mut rt = studio(Studio::new(), (1280., 800.));
    let before = rt.state.session.revision();
    let clip = rt.state.selection.clip;
    let l = rt.state.ui.live.layout.get();
    let (x, y) = rt.find("clip-2").unwrap();
    move_middle(&mut rt, x, y, -l.timeline() / 4., -l.track_h);
    assert!((rt.state.ui.start - 16.).abs() < 0.001);
    assert_eq!(l.offset(&rt.state), 1);
    assert!(!rt.state.ui.follow);
    rt.button_up(x - l.timeline() / 4., y - l.track_h, PointerButton::Middle);
    rt.frame(0.02);
    assert!(!rt.state.hand_editing());
    let row_y = l.top() + l.ruler + l.track_h * 0.5;
    move_middle(&mut rt, 45., row_y, l.timeline() / 8., l.track_h);
    assert_eq!(l.offset(&rt.state), 0);
    rt.button_up(
        45. + l.timeline() / 8.,
        row_y + l.track_h,
        PointerButton::Middle,
    );
    rt.frame(0.02);
    assert!((rt.state.ui.start - 8.).abs() < 0.001);
    let (x, y) = rt.find("ruler").unwrap();
    move_middle(&mut rt, x, y, 400., 0.);
    rt.button_up(x + 400., y, PointerButton::Middle);
    rt.frame(0.02);
    assert_eq!(rt.state.ui.start, 0.);
    assert_eq!(rt.state.selection.clip, clip);
    assert_eq!(rt.state.session.revision(), before);
    assert_eq!(rt.state.status.beat, 0.);
}

#[test]
fn cancelling_a_pan_restores_the_view_and_follow() {
    let mut rt = studio(Studio::new(), (1280., 800.));
    let (x, y) = rt.find("clips").unwrap();
    move_middle(&mut rt, x, y, -140., -100.);
    assert!(rt.state.ui.start > 0.);
    rt.cancel_pointer();
    rt.frame(0.02);
    assert!(!rt.state.hand_editing());
    assert!(rt.state.ui.follow);
    assert_eq!((rt.state.ui.start, rt.state.ui.track_offset.get()), (0., 0));
}

#[test]
fn undo_cancels_a_grab_instead_of_undoing_the_previous_edit() {
    let mut rt = studio(Studio::new(), (1280., 800.));
    rt.hooks.on_key_capture = Some(crate::ui::key_down);
    rt.click("mute-1");
    let before = rt.state.session.revision();
    let gain = rt.state.project().master;
    let (x, y) = rt.find("master-volume").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x - 12., y);
    rt.frame(0.02);
    assert!(rt.state.hand_editing());
    rt.key(Key::Command('p').into());
    rt.frame(0.02);
    assert!(rt.state.ui.modal.is_none());
    rt.key(Key::Command('z').into());
    rt.frame(0.02);
    assert!(!rt.state.hand_editing());
    rt.pointer_up(x - 16., y);
    rt.frame(0.02);
    assert_eq!(rt.state.session.revision(), before);
    assert_eq!(rt.state.project().master, gain);
    assert!(rt.state.project().tracks[0].muted);
    rt.key(Key::Command('z').into());
    rt.frame(0.02);
    assert!(!rt.state.project().tracks[0].muted);
}

#[test]
fn shrinking_the_track_stack_keeps_visible_selection_but_respects_manual_pan() {
    let mut rt = studio(Studio::new(), (1720., 1100.));
    let last = rt.state.project().tracks.last().unwrap().id;
    rt.click(&format!("track-{last}"));
    rt.set_viewport((720., 540.), 1.);
    rt.frame(0.02);
    assert!(rt.find(&format!("track-{last}")).is_some());
    let first = rt.state.project().tracks.first().unwrap().id;
    rt.click("track-page");
    assert!(rt.find(&format!("track-{last}")).is_none());
    rt.click("track-page");
    rt.set_viewport((540., 420.), 1.);
    rt.frame(0.02);
    assert!(rt.find(&format!("track-{first}")).is_some());
    assert_eq!(rt.state.selection.track, Some(last));
}

#[test]
fn wheel_zoom_and_trackpad_pan_at_actual_pointer_coordinates() {
    let mut rt = studio(Studio::new(), (1280., 800.));
    let (x, y) = rt.find("clip-2").unwrap();
    let l = rt.state.ui.live.layout.get();
    let span = rt.state.ui.beats;
    rt.wheel_event(WheelEvent::new(0., -60.).at(x, y));
    rt.frame(0.02);
    let start = rt.state.ui.start;
    assert!(start > 0.);
    assert_eq!(l.offset(&rt.state), 0);
    let (hx, hy) = rt.find("mute-1").unwrap();
    rt.wheel_event(WheelEvent::new(0., -40.).at(hx, hy));
    rt.frame(0.02);
    assert_eq!(l.offset(&rt.state), 1);
    assert_eq!(rt.state.ui.start, start);
    let mut e = WheelEvent::new(-8., -l.track_h / 4.).at(x, y);
    e.precise = true;
    for _ in 0..4 {
        rt.wheel_event(e);
        rt.frame(0.02);
    }
    let after = rt.state.ui.start;
    assert!((after - start - 32. * span / l.timeline() as f64).abs() < 0.001);
    assert_eq!(l.offset(&rt.state), 2);
    let mut pinch = MagnifyEvent::default();
    pinch.x = x;
    pinch.y = y;
    pinch.delta = 1.;
    rt.magnify_event(pinch);
    rt.frame(0.02);
    assert!((rt.state.ui.beats - span * 0.5).abs() < 0.001);
    let beat = after + span * anchor(x, l);
    assert!((rt.state.ui.start + rt.state.ui.beats * anchor(x, l) - beat).abs() < 0.001);
    let previous = (rt.state.ui.start, rt.state.ui.beats);
    rt.click("range-fit");
    assert_eq!(rt.state.ui.beats, rt.state.timeline().length);
    rt.click("range-fit");
    assert_eq!((rt.state.ui.start, rt.state.ui.beats), previous);
    rt.click("follow");
    assert!(rt.state.ui.follow);
    assert_eq!(rt.state.ui.start, 0.);
}

#[test]
fn header_gaps_select_without_jumping_and_mute_is_independent() {
    let mut s = Studio::new();
    s.ui.start = 92.;
    let mut rt = studio(s, (1280., 800.));
    let id = rt.state.project().tracks[1].id;
    let (x, y) = rt.find(&format!("mute-{id}")).unwrap();
    rt.pointer_down(x, y - 17.);
    rt.pointer_up(x, y - 17.);
    rt.frame(0.02);
    assert_eq!(rt.state.selection.track, Some(id));
    assert_eq!(rt.state.ui.start, 92.);
    assert!(!rt.state.session.dirty());
    rt.click("mute-1");
    assert!(rt.state.project().tracks[0].muted);
    assert_eq!(rt.state.selection.track, Some(id));
}

#[test]
fn dial_gutters_and_output_meters_do_not_scrub() {
    let mut s = Studio::new();
    s.selection.panel = Panel::Sound;
    let mut rt = studio(s, (1720., 1030.));
    let (dx, dy) = rt.find("source-0").unwrap();
    for (x, y) in [(dx + 62., dy), rt.find("master-meter").unwrap()] {
        rt.pointer_down(x, y);
        rt.pointer_move(x + 18., y - 20.);
        rt.frame(0.02);
        rt.pointer_up(x + 18., y - 20.);
        rt.frame(0.02);
        assert!(!rt.state.session.dirty());
    }
    let gain = rt.state.project().master;
    let (x, y) = rt.find("master-volume").unwrap();
    rt.pointer_down(x, y - 9.);
    rt.pointer_move(x - 12., y - 9.);
    rt.frame(0.02);
    rt.pointer_up(x - 12., y - 9.);
    rt.frame(0.02);
    assert!(rt.state.project().master < gain);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.project().master, gain);
}
