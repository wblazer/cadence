use super::*;
use cadence_core::{
    Edit, Request, Side,
    ideas::{IdeaKind, IdeaStyle},
};
use rune::{Env, Runtime};

fn song() -> Studio {
    let mut s = Studio::startup(true);
    s.act(Command::Idea {
        kind: IdeaKind::Start,
        style: IdeaStyle::Pocket,
        seed: 22,
        clip: None,
    });
    s.act(Command::Keep);
    s.open(Modal::Form);
    s
}

fn press(s: &mut Studio, code: Key, shift: bool) {
    let mut event: KeyEvent = code.into();
    event.mods.shift = shift;
    assert!(key(s, &event, true));
    key(s, &event, false);
}

#[test]
fn preview_is_a_temporary_score_and_keep_creates_one_edit() {
    let mut s = song();
    let original = s.session.project().clone();
    let revision = s.session.revision();
    s.seek(6.375);
    press(&mut s, Key::Right, false);
    press(&mut s, Key::Text(" ".into()), false);
    assert_eq!(s.status.beat, 16.);
    assert!(s.status.playing && !s.ui.follow);
    assert_eq!(s.project().length, 112.);
    assert_eq!(s.session.project(), &original);
    press(&mut s, Key::Command('d'), false);
    assert_eq!(s.project().length, 128.);
    assert_eq!(s.status.beat, 32.);
    press(&mut s, Key::Right, true);
    assert_eq!(current(&s).unwrap().order.slots[3].name, "Groove");
    press(&mut s, Key::Delete, false);
    assert_eq!(s.project().length, 112.);
    press(&mut s, Key::Command('z'), false);
    assert_eq!(s.project().length, 128.);
    let preview = s.preview.clone().unwrap();
    assert_eq!(s.session.revision(), revision);
    s.dismiss();
    assert!(!s.status.playing && s.ui.follow && s.preview.is_none());
    assert_eq!(s.status.beat, 6.375);
    s.open(Modal::Form);
    propose(&mut s);
    assert_eq!(s.session.project(), &preview);
    assert_eq!(s.session.original(), &original);
    assert!(!s.status.playing && s.ui.modal.is_none());
    s.act(Command::Compare { side: Side::A });
    s.act(Command::Discard);
    assert_eq!(s.session.project(), &original);
    s.open(Modal::Form);
    propose(&mut s);
    s.act(Command::Keep);
    assert_eq!(s.session.project(), &preview);
    s.act(Command::Undo);
    assert_eq!(s.session.project(), &original);
}

#[test]
fn a_late_section_compares_on_the_same_beat_and_returns_on_discard() {
    let mut s = song();
    s.seek(9.875);
    press(&mut s, Key::End, false);
    toggle(&mut s);
    s.seek(100.25);
    propose(&mut s);
    assert!(s.status.playing && s.cue.as_ref().unwrap().active());
    assert_eq!(s.status.beat, 100.25);
    s.act(Command::Compare { side: Side::A });
    assert!(s.playback_document().length > 100.25);
    assert_eq!(s.status.beat, 100.25);
    assert_eq!(s.session.project().length, 16.);
    s.act(Command::Compare { side: Side::B });
    assert_eq!(s.status.beat, 100.25);
    s.act(Command::Discard);
    assert_eq!(s.status.beat, 9.875);
    assert!(!s.status.playing && s.cue.is_none());
}

#[test]
fn the_score_opens_on_a_sounding_phrase_in_the_section_we_just_heard() {
    let mut s = song();
    let original = s.selection.clip;
    propose(&mut s);
    let intro = s.clip().unwrap();
    assert_eq!(intro.start, 0.);
    assert!(!intro.muted && !intro.notes.is_empty());
    s.act(Command::Discard);
    assert_eq!(s.selection.clip, original);
    s.open(Modal::Form);
    press(&mut s, Key::End, false);
    toggle(&mut s);
    s.seek(100.25);
    propose(&mut s);
    let coda = s.clip().unwrap();
    assert_eq!(coda.start, 96.);
    assert!(!coda.muted && !coda.notes.is_empty());
    let focus = coda.id;
    s.act(Command::Compare { side: Side::A });
    assert_eq!(s.selection.clip, original);
    s.act(Command::Compare { side: Side::B });
    assert_eq!(s.selection.clip, Some(focus));
    s.act(Command::Keep);
    assert_eq!(s.selection.clip, Some(focus));
}

#[test]
fn stale_requests_and_conflicting_auditions_cannot_write() {
    let mut s = song();
    let cmd = Command::Form {
        order: current(&s).unwrap().order.blocks(),
    };
    let first = s.session.revision();
    assert!(cmd.requires_revision());
    assert!(!Command::FormChart { bars: None }.requires_revision());
    s.edit("Slower", vec![Edit::Tempo { bpm: 93. }]);
    let request = Request {
        if_revision: Some(first),
        command: cmd,
    };
    assert!(s.session.check_revision(&request).is_err());
    assert!(current(&s).is_err());
    propose(&mut s);
    toggle(&mut s);
    assert!(s.session.variation().is_none() && s.preview.is_none());
    reset(&mut s);
    s.act(Command::Propose {
        label: "Other take".into(),
        edits: vec![Edit::Tempo { bpm: 94. }],
    });
    propose(&mut s);
    assert_eq!(s.session.variation().unwrap().entry.label, "Other take");
    assert!(current(&s).is_err());
}

#[test]
fn original_is_playable_but_not_a_proposal() {
    let mut s = Studio::startup(false);
    s.open(Modal::Form);
    let p = s.session.project().clone();
    let rev = s.session.revision();
    propose(&mut s);
    assert!(s.session.variation().is_none());
    s.seek(13.25);
    s.play();
    toggle(&mut s);
    assert!(s.project().looping);
    assert_eq!(s.session.project(), &p);
    press(&mut s, Key::Right, false);
    press(&mut s, Key::Down, false);
    press(&mut s, Key::Right, true);
    assert_eq!(s.project().length, p.length);
    s.open(Modal::Help);
    assert!(poll(&mut s));
    assert!(s.preview.is_none() && s.status.playing);
    assert_eq!(s.status.beat, 13.25);
    assert_eq!(s.session.revision(), rev);
}

#[test]
fn keyboard_and_pointer_changes_are_local_at_minimum_size() {
    let s = song();
    let initial = s.session.revision();
    let mut l = s.ui.live.layout.get();
    l.h = 420.;
    s.ui.live.layout.set(l);
    let mut rt = Runtime::new(s, |s, _| view(s, 472.), (472., 312.), Env::new(true, 1.));
    rt.frame(0.);
    rt.pointer_down(229., 80.);
    rt.pointer_up(229., 80.);
    rt.frame(0.02);
    assert_eq!(current(&rt.state).unwrap().order.selected, 2);
    rt.pointer_down(229., 118.);
    rt.pointer_up(229., 118.);
    rt.frame(0.02);
    let o = &current(&rt.state).unwrap().order;
    assert_eq!(o.slots[2].mute, [rt.state.project().tracks[0].id]);
    assert_eq!(initial, rt.state.session.revision());
    assert!(rt.state.session.variation().is_none());
}
