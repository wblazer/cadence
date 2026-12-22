use super::*;
use cadence_core::{Author, Instrument, Panel, Request, Side};
use rune::{Env, Runtime};

fn open(blank: bool) -> Studio {
    let mut s = Studio::startup(blank);
    s.open(Modal::Chords);
    s
}

fn type_key(s: &mut Studio, t: &str, down: bool) {
    let event = KeyEvent {
        key: Key::Text(t.into()),
        mods: Default::default(),
    };
    assert!(key(s, &event, down));
}

#[test]
fn keyboard_picks_are_polyphonic_but_do_not_latch_or_repeat() {
    let mut s = open(true);
    let rev = s.session.revision();
    type_key(&mut s, "4", true);
    type_key(&mut s, "4", true);
    assert_eq!(s.held.len(), 3);
    assert_eq!(current(&s).unwrap().cursor, 1);
    type_key(&mut s, "7", true);
    type_key(&mut s, "4", false);
    assert_eq!(s.held.len(), 3);
    assert_eq!(current(&s).unwrap().degrees, [4, 7, 4, 5]);
    type_key(&mut s, "7", false);
    assert!(s.held.is_empty() && s.preview.is_none());
    undo(&mut s);
    assert_eq!(current(&s).unwrap().degrees, [4, 6, 4, 5]);
    assert_eq!(current(&s).unwrap().cursor, 1);
    s.release_all();
    assert!(poll(&mut s));
    assert!(!poll(&mut s));
    assert!(s.preview.is_none());
    assert_eq!(rev, s.session.revision());
    assert!(s.session.variation().is_none() && !s.session.dirty());
}

#[test]
fn hear_loop_is_transient_and_the_kept_notes_match() {
    let mut s = open(false);
    let rev = s.session.revision();
    let original = s.session.project().clone();
    let call = s.selection.clip;
    s.seek(7.25);
    toggle(&mut s);
    assert!(s.status.playing);
    assert!(looping(&s));
    assert!(!s.ui.follow);
    transpose(&mut s, 1, true);
    feel(&mut s, Feel::Ripple);
    pick(&mut s, 5, Press::Tap);
    assert_eq!(current(&s).unwrap().degrees[0], 5);
    let heard = s.project().tracks.last().unwrap().clone();
    assert_eq!(s.session.project(), &original);
    assert_eq!(s.session.revision(), rev);
    assert_eq!(s.selection.clip, call);
    toggle(&mut s);
    assert!(s.preview.is_none() && !s.status.playing && s.ui.follow);
    assert_eq!(s.status.beat, 7.25);
    propose(&mut s);
    assert!(s.ui.modal.is_none());
    assert_eq!(s.session.revision(), rev + 1);
    assert_eq!(s.track(), Some(&heard));
    assert_eq!(s.selection.panel, Panel::Notes);
    assert_ne!(s.selection.clip, call);
    s.act(Command::Compare { side: Side::A });
    assert_eq!(s.selection.clip, call);
    s.act(Command::Keep);
    assert_eq!(s.track(), Some(&heard));
    s.act(Command::Undo);
    assert_eq!(s.session.project(), &original);
}

#[test]
fn a_looping_draft_cues_b_without_editing_the_song_loop() {
    let mut s = Studio::startup(true);
    s.edit(
        "Loop elsewhere",
        vec![Edit::Loop {
            start: Some(24.),
            end: Some(28.),
            enabled: Some(true),
        }],
    );
    s.seek(26.);
    s.open(Modal::Chords);
    toggle(&mut s);
    propose(&mut s);
    assert!(s.status.playing);
    assert_eq!(
        (
            s.playback_document().loop_start,
            s.playback_document().loop_end
        ),
        (0., 16.)
    );
    assert_eq!(
        (s.session.project().loop_start, s.session.project().loop_end),
        (24., 28.)
    );
    s.act(Command::Compare { side: Side::A });
    assert_eq!(s.playback_document().loop_start, 0.);
    s.act(Command::Keep);
    assert!(!s.status.playing);
    assert_eq!(s.status.beat, 26.);
    assert_eq!((s.project().loop_start, s.project().loop_end), (24., 28.));
}

#[test]
fn dismiss_focus_and_modal_changes_cancel_only_the_audition() {
    let mut s = open(true);
    let initial = s.session.revision();
    pick(&mut s, 3, Press::Pointer);
    release(&mut s, Press::Pointer, true);
    assert!(s.held.is_empty() && s.preview.is_none());
    type_key(&mut s, "2", true);
    stop(&mut s);
    assert!(s.held.is_empty() && s.preview.is_none());
    type_key(&mut s, "2", true);
    assert_eq!(s.held.len(), 3);
    s.dismiss();
    assert!(s.held.is_empty() && s.preview.is_none());
    s.open(Modal::Chords);
    toggle(&mut s);
    s.open(Modal::Help);
    assert!(poll(&mut s));
    assert!(s.preview.is_none() && !s.status.playing);
    assert_eq!(initial, s.session.revision());
    s.open(Modal::Chords);
    s.seek(3.);
    s.play();
    toggle(&mut s);
    stop(&mut s);
    assert!(s.status.playing && s.ui.follow);
    assert_eq!(s.status.beat, 3.);
}

#[test]
fn stale_draft_and_pending_takes_cannot_write() {
    let mut s = open(true);
    let request = Request {
        if_revision: Some(s.session.revision()),
        command: Command::Chords {
            clip: Some(2),
            key: None,
            degrees: vec![1],
            feel: Feel::Hold,
        },
    };
    assert!(request.command.requires_revision());
    s.act(Command::Edit {
        label: None,
        edits: vec![Edit::Tempo { bpm: 72. }],
    });
    assert!(s.session.check_revision(&request).is_err());
    propose(&mut s);
    assert!(s.session.variation().is_none());
    assert!(current(&s).is_err());
    reset(&mut s);
    s.session
        .propose(
            "Other take",
            Author::Agent,
            vec![Edit::Tempo { bpm: 102. }],
            presets(),
        )
        .unwrap();
    pick(&mut s, 2, Press::Tap);
    propose(&mut s);
    assert!(s.preview.is_none() && s.held.is_empty());
    assert_eq!(s.session.variation().unwrap().entry.label, "Other take");
}

#[test]
fn reaching_chords_from_steps_never_revoices_the_drums() {
    let mut s = Studio::new();
    let kit = s
        .project()
        .tracks
        .iter()
        .find(|t| t.patch.instrument == Instrument::Kit)
        .unwrap()
        .clone();
    s.select(
        Some(kit.id),
        Some(kit.clips[0].id),
        None,
        Some(Panel::Notes),
    )
    .unwrap();
    assert!(s.using_steps());
    s.open(Modal::Chords);
    pick(&mut s, 5, Press::Tap);
    assert!(s.held.keys().all(|&(t, _)| t != kit.id));
    propose(&mut s);
    assert!(!s.using_steps());
    assert!(s.held.is_empty());
    assert_eq!(s.project().track(kit.id), Some(&kit));
    s.act(Command::Discard);
    assert!(s.using_steps());
    s.open(Modal::Chords);
    assert_eq!(current(&s).unwrap().degrees[0], 5);
}

#[test]
fn gestures_in_a_small_tile_leave_the_phrase_untouched() {
    let s = open(true);
    let original = s.session.project().clone();
    let mut layout = s.ui.live.layout.get();
    layout.h = 420.;
    s.ui.live.layout.set(layout);
    let mut rt = Runtime::new(s, |s, _| view(s, 472.), (472., 312.), Env::new(true, 1.));
    rt.frame(0.);
    rt.pointer_down(236., 115.);
    rt.frame(0.02);
    assert_eq!(rt.state.held.len(), 3);
    assert_eq!(current(&rt.state).unwrap().degrees[0], 4);
    rt.pointer_up(236., 115.);
    rt.frame(0.02);
    stop(&mut rt.state);
    assert!(rt.state.held.is_empty());
    assert_eq!(rt.state.session.project(), &original);
    assert!(!rt.state.session.dirty());
}
