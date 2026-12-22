use super::*;
use cadence_core::{Author, Instrument, Panel, Project, Session, Track};
use rune::{Env, Key, Runtime};

fn kit(notes: &[(f64, u8, f32)], snap: f64) -> Studio {
    let mut s = Studio::new();
    let mut track = Track {
        name: "Drums".into(),
        ..Default::default()
    };
    track.patch.instrument = Instrument::Kit;
    track.clips.push(Clip {
        name: "Groove".into(),
        length: 8.375,
        start: 8.,
        notes: notes
            .iter()
            .map(|&(start, pitch, velocity)| Note {
                id: 0,
                start,
                pitch,
                velocity,
                length: 0.097,
            })
            .collect(),
        ..Default::default()
    });
    let mut p = Project {
        tracks: vec![track],
        swing: 0.5,
        ..Default::default()
    };
    p.number_objects();
    s.session = Session::new(p).unwrap();
    s.select(Some(1), Some(2), Some(vec![]), Some(Panel::Notes))
        .unwrap();
    s.ui.grid = snap;
    s
}

#[test]
fn partial_and_compound_bars_drive_the_step_editor() {
    let mut s = kit(&[], 0.25);
    s.edit(
        "Mixed meter",
        vec![
            Edit::Meter {
                beat: 8.,
                numerator: 7,
                denominator: 8,
                from: None,
            },
            Edit::Meter {
                beat: 13.,
                numerator: 3,
                denominator: 4,
                from: None,
            },
        ],
    );
    let current = || Grid::new(&s, s.project().clip(2).unwrap().1, 850., 333.);
    let grid = current();
    assert_eq!(
        (grid.origin, grid.span, grid.group, grid.columns, grid.bars),
        (0., 3.5, 2, 14, 4)
    );
    assert_eq!(grid.column(3.5), None);
    s.ui.beat_editor.nav.borrow_mut().bar = 1;
    let pickup = current();
    assert_eq!((pickup.origin, pickup.span, pickup.columns), (3.5, 1.5, 6));
    assert_eq!(pickup.column(3.5), Some(0));
    s.ui.beat_editor.nav.borrow_mut().bar = 2;
    let quarter = current();
    assert_eq!(
        (quarter.origin, quarter.span, quarter.group, quarter.columns),
        (5., 3., 4, 12)
    );
    s.ui.beat_editor.nav.borrow_mut().bar = 3;
    assert_eq!(current().last(), 1);
}

#[test]
fn extreme_meter_keeps_one_pulse_per_pad_without_building_a_subpixel_grid() {
    let mut s = kit(&[], 1. / 16.);
    s.edit(
        "Whole note pulses",
        vec![Edit::Meter {
            beat: 8.,
            numerator: 255,
            denominator: 1,
            from: None,
        }],
    );
    let g = Grid::new(&s, s.project().clip(2).unwrap().1, 720., 240.);
    assert_eq!((g.group, g.columns, g.last()), (1, 255, 2));
    assert_eq!(g.beat(2), 8.);
}

fn open(s: Studio) -> Runtime<Studio> {
    let mut rt = Runtime::new(
        s,
        |s, _| view(s, 1061., 260.),
        (1061., 260.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    rt
}

fn point(rt: &Runtime<Studio>, step: f32, lane: f32) -> (f32, f32) {
    let g = rt.state.ui.beat_editor.lights.view.get();
    (g.keys + step * g.cell(), g.head + g.ruler + lane * g.row)
}

fn gesture(rt: &mut Runtime<Studio>, a: (f32, f32), b: (f32, f32)) {
    rt.pointer_down(a.0, a.1);
    rt.frame(0.02);
    rt.pointer_move(b.0, b.1);
    rt.frame(0.02);
    rt.pointer_up(b.0, b.1);
    rt.frame(0.02);
}

#[test]
fn sparse_pointer_events_paint_without_overwriting_live_hits() {
    let mut rt = open(kit(
        &[(0.493, 36, 0.231), (0.554, 36, 0.895), (4.07, 36, 0.72)],
        0.25,
    ));
    let before = rt.state.session.project().clone();
    let revision = rt.state.session.revision();
    let a = point(&rt, 0.5, 0.5);
    let b = point(&rt, 15.6, 1.8);
    rt.pointer_down(a.0, a.1);
    rt.pointer_move(b.0, b.1);
    rt.frame(0.02);
    assert_eq!(rt.state.session.revision(), revision);
    assert!(rt.state.preview.is_some());
    rt.pointer_up(b.0, b.1);
    rt.frame(0.02);
    let after = rt.state.session.project().clone();
    assert_eq!(rt.state.session.revision(), revision + 1);
    assert_eq!(rt.state.selection.notes.len(), 15);
    assert_eq!(rt.state.clip().unwrap().notes.len(), 18);
    let notes = &rt.state.clip().unwrap().notes;
    assert!(notes.iter().all(|n| n.pitch == 36));
    assert!(
        before
            .clip(2)
            .unwrap()
            .1
            .notes
            .iter()
            .all(|n| notes.contains(n))
    );
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &before);
    rt.state.act(Command::Redo);
    assert_eq!(rt.state.session.project(), &after);
}

#[test]
fn coarse_snap_and_erase_leave_stacked_flams_intact() {
    let mut rt = open(kit(
        &[(0.19, 36, 0.612), (0.256, 36, 0.383), (0.256, 36, 0.898)],
        1.,
    ));
    let before = rt.state.clip().unwrap().notes.clone();
    let a = point(&rt, 1.5, 0.5);
    rt.secondary_down(a.0, a.1);
    rt.secondary_up(a.0, a.1);
    rt.frame(0.02);
    assert_eq!(rt.state.clip().unwrap().notes, [before[0], before[2]]);
    rt.state.act(Command::Undo);
    rt.frame(0.02);
    let b = point(&rt, 1.85, 0.5);
    gesture(&mut rt, b, b);
    assert_eq!(rt.state.clip().unwrap().notes, [before[0], before[1]]);
    let a = point(&rt, 0.5, 0.5);
    let b = point(&rt, 15.5, 0.5);
    gesture(&mut rt, a, b);
    let notes = &rt.state.clip().unwrap().notes;
    assert_eq!(notes.len(), 6);
    assert!(notes.contains(&before[0]) && notes.contains(&before[1]));
    assert!(
        notes
            .iter()
            .filter(|n| n.id > 5)
            .all(|n| n.start.fract() == 0.)
    );
}

#[test]
fn shape_one_split_hit_or_interpolate_the_whole_lane() {
    let mut rt = open(kit(
        &[
            (0., 38, 0.431),
            (0.055, 38, 0.74),
            (1., 38, 0.71),
            (2., 38, 0.93),
        ],
        0.25,
    ));
    let before = rt.state.session.project().clone();
    let a = point(&rt, 0.8, 0.5);
    gesture(&mut rt, a, (a.0, a.1 - 13.));
    let mut expected = before.clip(2).unwrap().1.notes.clone();
    expected[1].velocity = 0.87;
    assert_eq!(rt.state.clip().unwrap().notes, expected);
    rt.click("beat-strength");
    rt.frame(0.02);
    let a = point(&rt, 0.2, 0.95);
    let b = point(&rt, 8.5, 0.05);
    gesture(&mut rt, a, b);
    let notes = &rt.state.clip().unwrap().notes;
    assert_eq!(notes[1], expected[1]);
    assert!(notes[0].velocity < 0.03 && notes[3].velocity > 0.97);
    assert!((notes[2].velocity - 0.5).abs() < 0.02);
    rt.state.act(Command::Undo);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &before);
}

#[test]
fn cancelled_erase_and_paint_restore_project_and_selection() {
    let mut s = kit(&[(0.25, 36, 0.64), (0.5, 36, 0.41)], 0.25);
    s.selection.notes = vec![4];
    let mut rt = open(s);
    let before = rt.state.session.project().clone();
    for col in [1.5, 0.5] {
        let a = point(&rt, col, 0.5);
        let b = point(&rt, 5.5, 0.5);
        rt.pointer_down(a.0, a.1);
        rt.pointer_move(b.0, b.1);
        rt.frame(0.02);
        assert!(rt.state.preview.is_some());
        rt.cancel_pointer();
        rt.frame(0.02);
        assert_eq!(rt.state.project(), before.as_ref());
        assert!(rt.state.preview.is_none());
        assert_eq!(rt.state.selection.notes, [4]);
        assert!(!rt.state.session.dirty());
    }
}

#[test]
fn pads_record_and_fills_respect_bar_boundaries_and_triplets() {
    let mut rt = open(kit(&[], 1. / 3.));
    rt.state.act(Command::Record { enabled: true });
    let pad = rt.find("beat-pad-42").unwrap();
    gesture(&mut rt, pad, pad);
    assert_eq!(rt.state.recording.as_ref().unwrap().notes[0].pitch, 42);
    assert!(rt.state.clip().unwrap().notes.is_empty());
    rt.state.act(Command::Record { enabled: false });
    rt.frame(0.02);
    assert_eq!(rt.state.clip().unwrap().notes.len(), 1);
    rt.click("beat-next");
    rt.frame(0.02);
    rt.click("beat-fill-12");
    rt.frame(0.02);
    let notes = &rt.state.clip().unwrap().notes;
    assert_eq!(notes.len(), 13);
    assert!(notes.iter().all(|n| n.pitch == 42));
    for (i, n) in notes[1..].iter().enumerate() {
        assert!((n.start - 4. - i as f64 / 3.).abs() < 1e-10);
    }
    rt.click("beat-next");
    rt.frame(0.02);
    rt.click("beat-fill-12");
    rt.frame(0.02);
    let notes = &rt.state.clip().unwrap().notes;
    assert_eq!(notes.len(), 15);
    assert!(notes.iter().all(|n| n.start + n.length <= 8.375));
}

#[test]
fn agent_take_selection_and_swing_aware_live_lights() {
    let mut s = kit(&[(0., 36, 0.84)], 0.25);
    let note = NoteInput {
        id: 0,
        pitch: 82,
        velocity: 0.66,
        start: 5.023,
        length: 0.13,
    };
    s.session
        .propose(
            "Reply",
            Author::Agent,
            vec![Edit::AddNotes {
                clip: 2,
                notes: vec![note],
            }],
            &[],
        )
        .unwrap();
    s.selection.notes = vec![4];
    let mut rt = open(s);
    let g = rt.state.ui.beat_editor.lights.view.get();
    assert_eq!(g.bar, 1);
    let observed = rt.state.session.project().clone();
    let a = point(&rt, 0.5, 0.5);
    gesture(&mut rt, a, a);
    assert_eq!(rt.state.session.project(), &observed);
    rt.state.act(Command::Compare { side: Side::A });
    gesture(&mut rt, a, a);
    assert!(rt.state.session.variation().is_some());
    rt.state.act(Command::Keep);
    assert_eq!(rt.state.session.project(), &observed);
    for (beat, col) in [(12.27, 0.), (12.326, 1.), (12.5, 2.)] {
        rt.state.status.beat = beat;
        update(&rt.state);
        let lights = &rt.state.ui.beat_editor.lights;
        assert_eq!(lights.step.get(), [g.cell() * col, 0.]);
        assert_eq!(
            lights.needle.get()[0],
            (((beat - 12.) / 4.) as f32 * g.width).round()
        );
    }
}

#[test]
fn grid_focus_arrows_enter_and_delete_edit_one_step() {
    let mut rt = open(kit(&[], 0.25));
    let a = point(&rt, 0.5, 0.5);
    gesture(&mut rt, a, a);
    for k in [Key::Right, Key::Down, Key::Enter, Key::Text("-".into())] {
        rt.key(k.into());
        rt.frame(0.02);
    }
    let n = rt.state.clip().unwrap().notes[1];
    assert_eq!((n.start, n.pitch), (0.25, 38));
    assert!((n.velocity - 0.79).abs() < 1e-6);
    rt.key(Key::Delete.into());
    rt.frame(0.02);
    assert_eq!(rt.state.clip().unwrap().notes.len(), 1);
}

#[test]
fn bar_follow_only_invalidates_at_boundaries_and_manual_browsing_stays_put() {
    let mut rt = open(kit(&[], 0.25));
    rt.state.status.playing = true;
    for i in 0..400 {
        rt.state.status.beat = 8. + i as f64 / 100.;
        assert!(!update(&rt.state));
    }
    rt.state.status.beat = 12.01;
    assert!(update(&rt.state));
    assert_eq!(rt.state.ui.beat_editor.nav.borrow().bar, 1);
    rt.click("beat-bar-0");
    rt.frame(0.02);
    rt.state.status.beat = 16.01;
    assert!(!update(&rt.state));
    assert_eq!(rt.state.ui.beat_editor.nav.borrow().bar, 0);
}

#[test]
fn bar_loop_cues_and_undo_restores_the_exact_song() {
    let mut rt = open(kit(&[], 0.25));
    let before = rt.state.session.project().clone();
    rt.click("beat-bar-2");
    rt.frame(0.02);
    rt.click("beat-loop");
    rt.frame(0.02);
    let p = rt.state.project();
    assert!(p.looping);
    assert_eq!((p.loop_start, p.loop_end), (16., 16.375));
    assert_eq!(rt.state.status.beat, 16.);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &before);
}

#[test]
fn custom_agent_snap_never_writes_rounded_grid_values_or_hidden_duplicates() {
    for snap in [
        4.,
        2.,
        1.,
        0.5,
        0.25,
        0.125,
        0.0625,
        4. / 3.,
        2. / 3.,
        1. / 3.,
        1. / 6.,
        1. / 12.,
        0.7,
        0.18,
        1. / 64.,
    ] {
        let s = kit(&[(0.255, 42, 0.211), (0.267, 42, 0.827)], snap);
        let clip = s.clip().unwrap();
        let g = Grid::new(&s, clip, 540., 118.);
        let mut count = 0;
        for i in 0..g.columns {
            if let Some(n) = g.new_hit(36, i, 0.84) {
                assert!((n.start / snap - (n.start / snap).round()).abs() < 1e-8);
                assert_eq!(g.column(n.start), Some(i));
                count += 1;
            }
        }
        if (4. / snap).fract() == 0. {
            assert_eq!(count, ((4. / snap) as usize).min(64));
        }
        assert_eq!(clip.notes.len(), 2);
        assert_eq!(clip.notes[0].start, 0.255);
    }
}

#[test]
fn changing_agent_view_mid_drag_cancels_the_transaction() {
    let mut s = kit(&[(0.255, 36, 0.6)], 0.25);
    s.selection.notes = vec![3];
    let mut rt = open(s);
    let before = rt.state.session.project().clone();
    let a = point(&rt, 0.5, 0.5);
    let b = point(&rt, 15.5, 0.5);
    rt.pointer_down(a.0, a.1);
    rt.frame(0.02);
    assert!(rt.state.preview.is_some());
    rt.state.act(Command::View {
        start: None,
        beats: None,
        track_offset: None,
        follow: None,
        grid: Some(0.0625),
        record_snap: None,
        param: None,
        octave: None,
    });
    rt.pointer_move(b.0, b.1);
    rt.pointer_up(b.0, b.1);
    rt.frame(0.02);
    assert!(rt.state.preview.is_none());
    assert_eq!(rt.state.session.project(), &before);
    assert_eq!(rt.state.selection.notes, [3]);
}
