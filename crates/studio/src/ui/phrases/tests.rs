use super::*;
use crate::ui::view;
use rune::{Env, Runtime};
use serde_json::json;

fn score() -> Studio {
    let mut s = Studio::startup(true);
    let edits = serde_json::from_value(json!([
        {"op":"clip","clip":2,"start":2,"length":6},
        {"op":"add_notes","clip":2,"notes":[{"start":0,"length":4,"pitch":60}]},
        {"op":"add_track","id":10,"name":"Bass"},
        {"op":"add_track","id":11,"name":"Kit"},
        {"op":"add_track","id":12,"name":"Air"},
        {"op":"add_clip","track":11,"id":20,"start":3,"length":6,"notes":[
            {"start":0.5,"pitch":72,"length":5.25}]},
        {"op":"automate","track":11,"param":"gain","points":[
            {"beat":1,"value":0.2},{"beat":7,"value":0.9},{"beat":12,"value":0.3}]},
        {"op":"loop","start":4,"end":7,"enabled":true},
    ]))
    .unwrap();
    s.edit("Fixture", edits);
    s.act(Command::SelectClips {
        clips: vec![2, 20],
        anchor: Some(20),
    });
    assert_eq!(s.summary()["selection"]["clips"], json!([20, 2]));
    s
}

fn runtime(s: Studio, size: (f32, f32)) -> Runtime<Studio> {
    let mut rt = Runtime::new(s, view, size, Env::new(true, 1.));
    rt.frame(0.);
    rt
}

#[test]
fn selection_survives_group_undo_and_is_invalidated_by_note_focus() {
    let mut s = score();
    let before = s.session.project().clone();
    let revision = s.session.revision();
    s.duplicate();
    let ids = s.clip_ids();
    assert_eq!(ids.len(), 2);
    let copied = s.project().clip(ids[0]).unwrap();
    assert_eq!((copied.0.id, copied.1.start), (11, 10.));
    assert_eq!(s.session.revision(), revision + 1);
    s.act(Command::Undo);
    assert_eq!(s.clip_ids(), [20, 2]);
    assert_eq!(s.session.project(), &before);
    s.act(Command::Redo);
    assert_eq!(s.clip_ids(), ids);
    s.select(
        None,
        Some(2),
        Some(vec![before.clip(2).unwrap().1.notes[0].id]),
        None,
    )
    .unwrap();
    assert!(s.clip_ids().is_empty());
    assert!(!s.multiple_clips());
}

#[test]
fn editing_a_selected_member_moves_every_lane_once_and_cancel_restores() {
    let mut rt = runtime(score(), (1280., 800.));
    let before = rt.state.session.project().clone();
    let revision = rt.state.session.revision();
    let (x, y) = rt.find("clip-2").unwrap();
    let l = rt.state.ui.live.layout.get();
    let target = (x + l.timeline() / 8., y + l.track_h);
    for cancel in [true, false] {
        rt.pointer_down(x, y);
        rt.pointer_move(target.0, target.1);
        rt.frame(0.02);
        assert_eq!(rt.state.session.revision(), revision);
        assert_eq!(rt.state.project().clip(2).unwrap().0.id, 10);
        assert_eq!(rt.state.project().clip(20).unwrap().0.id, 12);
        assert_eq!(rt.state.project().clip(2).unwrap().1.start, 4.);
        if cancel {
            rt.cancel_pointer();
            rt.frame(0.02);
            assert_eq!(rt.state.project(), &*before);
        } else {
            rt.pointer_up(target.0, target.1);
            rt.frame(0.02);
            assert_eq!(rt.state.session.revision(), revision + 1);
            assert_eq!(rt.state.selection.track, Some(12));
        }
        assert_eq!(rt.state.clip_ids(), [20, 2]);
        assert!(!rt.state.hand_editing());
    }
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &before);
    assert_eq!(rt.state.selection.track, Some(11));
}

#[test]
fn isolate_selects_only_fragments_and_ripple_previews_in_b() {
    let mut s = score();
    let p = s.session.project().clone();
    s.isolate_loop();
    let ids = s.clip_ids();
    assert_eq!(ids.len(), 2);
    for id in ids {
        let c = s.project().clip(id).unwrap().1;
        assert_eq!((c.start, c.length), (4., 3.));
    }
    assert_eq!(s.project().tracks[2].automation, p.tracks[2].automation);
    s.act(Command::Undo);
    assert_eq!(s.session.project(), &p);
    for repeat in [false, true] {
        s.ripple_loop(repeat);
        let length = p.length + if repeat { 3. } else { -3. };
        assert_eq!(s.project().length, length);
        assert_eq!(s.session.original(), &p);
        assert_eq!(
            s.project().tracks[2].automation[0]
                .points
                .last()
                .unwrap()
                .beat,
            length
        );
        let revision = s.session.revision();
        s.act(Command::Compare { side: Side::A });
        s.mute_phrase();
        assert_eq!(s.session.revision(), revision);
        assert!(s.session.variation().is_some());
        s.act(Command::Keep);
        assert_eq!(s.project().length, length);
        s.act(Command::Undo);
        assert_eq!(s.session.project(), &p);
    }
}

#[test]
fn mapped_ripple_carries_clock_automation_and_expression_in_one_take() {
    let mut s = score();
    s.edit(
        "Mapped phrase",
        serde_json::from_value(json!([
            {"op":"tempo_point","beat":6,"bpm":174,"ramp":true},
            {"op":"tempo_point","beat":8,"bpm":81,"ramp":true},
            {"op":"meter","beat":5,"numerator":7,"denominator":8},
            {"op":"performance","clip":20,"points":[
                {"beat":0.5,"state":{"bend":2200}},{"beat":2.5,"state":{"bend":-1800}}]}
        ]))
        .unwrap(),
    );
    let original = s.session.project().clone();
    for repeat in [false, true] {
        s.ripple_loop(repeat);
        let b = s.project();
        let jump = if repeat { 7. } else { 4. };
        let delta = if repeat { 3. } else { -3. };
        assert_eq!(b.length, original.length + delta);
        for i in 0..80 {
            let beat = f64::from(i) / 8.;
            let from = if beat < jump { beat } else { beat - delta };
            assert!((b.bpm_at(beat) - original.bpm_at(from)).abs() < 1e-7);
            assert_eq!(b.measure(beat).numerator, original.measure(from).numerator);
            let x = b.tracks[2].value_at(Param::Gain, beat);
            let y = original.tracks[2].value_at(Param::Gain, from);
            assert!((x - y).abs() < 1e-5);
            if (3. ..9.).contains(&from) {
                let part = b.tracks[2]
                    .clips
                    .iter()
                    .find(|c| c.start <= beat && beat < c.start + c.length)
                    .unwrap();
                assert_eq!(
                    part.expression_at(beat - part.start),
                    original.clip(20).unwrap().1.expression_at(from - 3.)
                );
            }
        }
        s.act(Command::Keep);
        s.act(Command::Undo);
        assert_eq!(s.session.project(), &original);
    }
}

#[test]
fn phrase_menu_on_small_screen_and_selection_guard() {
    let mut rt = runtime(score(), (648., 488.));
    let first = rt.state.session.revision();
    rt.click("phrase-actions");
    rt.frame(0.02);
    assert!(rt.state.ui.editing_dialog());
    rt.click("arrange-mute");
    rt.frame(0.02);
    assert!(rt.state.ui.modal.is_none());
    assert!(rt.state.project().clip(20).unwrap().1.muted);
    assert!(rt.state.project().clip(2).unwrap().1.muted);
    assert_eq!(rt.state.session.revision(), first + 1);
    for (ids, anchor) in [
        (vec![2, 2], None),
        (vec![20], Some(2)),
        (vec![2, 999], None),
    ] {
        assert!(rt.state.select_clips(&ids, anchor).is_err());
        assert_eq!(rt.state.clip_ids(), [20, 2]);
    }
}

#[test]
fn cut_paste_uses_top_lane_without_losing_bottom_anchor() {
    let mut s = score();
    let before = s.session.project().clone();
    s.copy_phrase(true).unwrap();
    assert!(s.clip_ids().is_empty());
    s.seek(12.);
    s.paste_phrase().unwrap();
    let ids = s.clip_ids();
    assert_eq!(ids.len(), 2);
    let low = s.project().clip(ids[0]).unwrap();
    let high = s.project().clip(ids[1]).unwrap();
    assert_eq!(
        (low.0.id, low.1.start, high.0.id, high.1.start),
        (11, 13., 1, 12.)
    );
    s.act(Command::Undo);
    assert!(s.clip_ids().is_empty());
    s.act(Command::Undo);
    assert_eq!(s.session.project(), &before);
    assert_eq!(s.clip_ids(), [20, 2]);
}

#[test]
fn proposal_preserves_both_timeline_anchors_and_cannot_be_overwritten() {
    let mut s = score();
    let original = s.session.project().clone();
    s.act(Command::Propose {
        label: "Reply".into(),
        edits: vec![Edit::Arrange {
            clips: s.clip_ids(),
            action: ClipAction::Duplicate { beats: 8., rows: 1 },
        }],
    });
    let b = s.clip_ids();
    assert_eq!(b.len(), 2);
    assert_eq!(s.selection.track, Some(12));
    assert_eq!(s.project().clip(b[0]).unwrap().1.start, 11.);
    let rev = s.session.revision();
    for side in [Side::A, Side::B] {
        s.act(Command::Compare { side });
        if side == Side::A {
            assert_eq!(s.clip_ids(), [20, 2]);
        } else {
            assert_eq!(s.clip_ids(), b);
        }
        s.mute_phrase();
        s.isolate_loop();
        s.loop_phrase();
        s.duplicate_phrase();
        assert!(s.copy_phrase(true).is_err());
        assert_eq!(s.session.revision(), rev);
        assert_eq!(s.session.variation().unwrap().side, side);
    }
    s.act(Command::Discard);
    assert_eq!(s.session.project(), &original);
    assert_eq!(s.clip_ids(), [20, 2]);
}

#[test]
fn a_dragging_header_keeps_its_owner_when_virtualized_offscreen() {
    let mut s = score();
    s.ui.split = 0.45;
    s.ui.track_offset.set(0);
    let p = s.session.project().clone();
    let mut rt = runtime(s, (580., 432.));
    let l = rt.state.ui.live.layout.get();
    assert!(l.visible < 4);
    let y = l.top() + l.ruler + l.track_h * 0.5;
    rt.pointer_down(43., y);
    rt.pointer_move(43., y + l.tracks_h);
    rt.frame(0.02);
    rt.update(|s, _| s.ui.track_offset.set(4 - l.visible));
    rt.frame(0.02);
    assert!(rt.state.hand_editing());
    rt.pointer_up(43., y + l.tracks_h);
    rt.frame(0.02);
    assert_eq!(rt.state.project().tracks[3], p.tracks[0]);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &p);
}
