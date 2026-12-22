use super::*;

#[test]
fn tiny_clip_window_has_nonempty_pitches_and_time() {
    let mut s = Studio::startup(true);
    s.edit(
        "Miniature",
        vec![crate::ui::controls::clip_move(
            2,
            None,
            None,
            Some(MIN_BEAT),
        )],
    );
    let r = Roll::new(&s, s.clip().unwrap(), 540., 100.);
    assert_eq!(r.span, MIN_BEAT);
    assert!(r.height() > 0. && r.rows.count > 0.);
}

use rune::{Env, MagnifyEvent, Mods, PhysicalInput, PointerButton, Runtime, WheelEvent};

fn roll(s: &Studio) -> Roll {
    let l = s.ui.live.layout.get();
    Roll::new(s, s.clip().unwrap(), l.w - l.rack_w(), l.dock_body())
}

fn open(s: Studio, size: (f32, f32)) -> Runtime<Studio> {
    let mut rt = Runtime::new(s, crate::ui::view, size, Env::new(true, 1.));
    rt.frame(0.);
    rt
}

fn point(rt: &Runtime<Studio>, time: f64, pitch: u8) -> (f32, f32) {
    let (x, y) = rt.find("note-grid").unwrap();
    let r = roll(&rt.state);
    (
        x - r.width() * 0.5 + r.x(time),
        y - r.height() * 0.5 + r.y(pitch).unwrap() + r.row() * 0.5,
    )
}

fn stem(rt: &Runtime<Studio>, time: f64, value: f32) -> (f32, f32) {
    let (x, y) = rt.find("velocity").unwrap();
    let r = roll(&rt.state);
    (
        x - r.width() * 0.5 + r.x(time) + 2.,
        y - r.velocities * 0.5 + r.velocity_y(value),
    )
}

fn drag(rt: &mut Runtime<Studio>, a: (f32, f32), b: (f32, f32), mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.frame(0.02);
    rt.pointer_down(a.0, a.1);
    rt.frame(0.02);
    rt.pointer_move(b.0, b.1);
    rt.frame(0.02);
    rt.pointer_up(b.0, b.1);
    rt.frame(0.02);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    rt.frame(0.02);
}

fn part() -> Studio {
    let mut s = Studio::startup(true);
    s.edit(
        "Phrase",
        vec![Edit::AddNotes {
            clip: 2,
            notes: [(1., 60, 0.6), (2., 62, 0.5), (3., 64, 0.8), (4., 65, 0.3)]
                .into_iter()
                .map(|(start, pitch, velocity)| NoteInput {
                    id: 0,
                    start,
                    pitch,
                    velocity,
                    length: 0.5,
                })
                .collect(),
        }],
    );
    s.selection.notes.clear();
    s
}

#[test]
fn first_click_drag_reversed_cancel_and_off_grid() {
    let mut rt = open(Studio::startup(true), (1280., 800.));
    let click = (290., 684.);
    drag(&mut rt, click, click, Mods::NONE);
    let original = rt.state.clip().unwrap().notes[0];
    assert_eq!(
        (original.start, original.length, original.pitch),
        (0.25, 0.25, 60)
    );
    let first = point(&rt, 3.1, 65);
    let end = point(&rt, 1.55, 65);
    drag(&mut rt, first, end, Mods::NONE);
    let n = rt.state.clip().unwrap().notes[1];
    assert_eq!((n.start, n.length, n.pitch), (1.5, 1.75, 65));
    let at = point(&rt, 6.061, 62);
    drag(
        &mut rt,
        at,
        at,
        Mods {
            ctrl: true,
            cmd: true,
            ..Mods::NONE
        },
    );
    let n = rt.state.clip().unwrap().notes[2];
    assert!((n.start - 6.061).abs() < 0.0001);
    let before = rt.state.session.revision();
    let p = point(&rt, 1.7, 65);
    rt.pointer_down(p.0, p.1);
    rt.frame(0.02);
    rt.pointer_move(p.0 + 140., p.1 + 16.);
    rt.frame(0.02);
    assert!(rt.state.preview.is_some() && rt.state.hand_editing());
    rt.cancel_pointer();
    rt.frame(0.02);
    assert_eq!(before, rt.state.session.revision());
    assert_eq!(rt.state.selection.notes, [n.id]);
    assert!(!rt.state.hand_editing());
}

#[test]
fn marquee_move_trim_duplicate_and_single_undo_preserve_ids_and_microtiming() {
    let mut rt = open(part(), (1280., 800.));
    let a = point(&rt, 0.8, 59);
    let b = point(&rt, 2.3, 63);
    drag(&mut rt, a, b, Mods::SHIFT);
    assert_eq!(rt.state.selection.notes, [3, 4]);
    let before = rt.state.session.project().clone();
    let a = point(&rt, 1.18, 60);
    let b = point(&rt, 1.4, 61);
    drag(
        &mut rt,
        a,
        b,
        Mods {
            ctrl: true,
            cmd: true,
            ..Mods::NONE
        },
    );
    let c = rt.state.clip().unwrap();
    for (i, n) in c.notes.iter().take(2).enumerate() {
        assert_eq!(n.pitch, 61 + 2 * i as u8);
        assert!((n.start - i as f64 - 1.22).abs() < 0.0001);
    }
    let a = point(&rt, 1.69, 61);
    let b = point(&rt, 2.19, 61);
    drag(&mut rt, a, b, Mods::NONE);
    let c = rt.state.clip().unwrap();
    assert_eq!((c.notes[0].length, c.notes[1].length), (1., 1.));
    let revision = rt.state.session.revision();
    let a = point(&rt, 1.43, 61);
    let b = point(&rt, 6.43, 61);
    drag(
        &mut rt,
        a,
        b,
        Mods {
            alt: true,
            ..Mods::NONE
        },
    );
    assert_eq!(rt.state.selection.notes, [7, 8]);
    assert_eq!(rt.state.session.revision(), revision + 1);
    assert_eq!(rt.state.clip().unwrap().notes.len(), 6);
    for _ in 0..3 {
        rt.state.act(Command::Undo);
    }
    assert_eq!(rt.state.session.project(), &before);
}

#[test]
fn no_distant_velocity_hits_and_ramps_respect_selection() {
    let mut rt = open(part(), (1280., 800.));
    let original = rt.state.session.project().clone();
    let rev = rt.state.session.revision();
    let gap = stem(&rt, 8., 0.4);
    drag(&mut rt, gap, gap, Mods::NONE);
    assert_eq!(rt.state.session.revision(), rev);
    assert!(rt.state.selection.notes.is_empty());
    rt.click("velocity-size");
    assert!(rt.state.ui.roll.large_velocity);
    rt.state.selection.notes = vec![3, 4, 5];
    let a = stem(&rt, 1., 0.6);
    let b = stem(&rt, 1., 0.7);
    drag(&mut rt, a, b, Mods::NONE);
    let c = rt.state.clip().unwrap();
    for (n, v) in c.notes.iter().zip([0.7, 0.6, 0.9, 0.3]) {
        assert!((n.velocity - v).abs() < 0.001);
    }
    let a = stem(&rt, 4., 0.2);
    let b = stem(&rt, 1., 0.8);
    drag(&mut rt, a, b, Mods::SHIFT);
    let c = rt.state.clip().unwrap();
    for (n, v) in c.notes.iter().zip([0.8, 0.6, 0.4, 0.3]) {
        assert!((n.velocity - v).abs() < 0.001);
    }
    assert_eq!(rt.state.session.revision(), rev + 2);
    rt.state.act(Command::Undo);
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.session.project(), &original);
}

#[test]
fn pointer_anchored_zoom_precise_wheels_pan_cancel_and_fit_never_move_arrangement() {
    let mut s = part();
    s.edit(
        "Long",
        vec![crate::ui::controls::clip_move(
            2,
            None,
            Some(3.25),
            Some(208.),
        )],
    );
    let before = (
        s.ui.start,
        s.ui.beats,
        s.ui.follow,
        s.session.revision(),
        s.status.beat,
    );
    let mut rt = open(s, (1280., 800.));
    let (x, y) = point(&rt, 5., 63);
    let r = roll(&rt.state);
    rt.wheel_event(WheelEvent::new(0., -40.).at(x, y));
    rt.frame(0.02);
    let start = rt.state.ui.note_start;
    assert!(start > 0. && !rt.state.ui.roll.follow);
    let mut trackpad = WheelEvent::new(-2.25, 0.35).at(x, y);
    trackpad.precise = true;
    for _ in 0..4 {
        rt.wheel_event(trackpad);
        rt.frame(0.02);
    }
    let p = roll(&rt.state);
    assert!((p.start - start - 9. * r.span / r.width() as f64).abs() < 0.00001);
    assert!((p.rows.top - r.rows.top + 1.4 / r.row()).abs() < 0.0001);
    let mut pinch = MagnifyEvent::default();
    pinch.x = x;
    pinch.y = y;
    pinch.delta = 1.;
    rt.magnify_event(pinch);
    rt.frame(0.02);
    let z = roll(&rt.state);
    assert_eq!(z.pitch(-40.), z.pitch(0.));
    assert_eq!(z.pitch(z.height() + 40.), z.pitch(z.height() - 0.01));
    assert!((z.span - 8.).abs() < 0.001);
    assert!((z.start + 2.5 - p.start - 5.).abs() < 0.0001);
    let (kx, ky) = rt.find("keys").unwrap();
    let mut zoom = WheelEvent::new(0., 40.).at(kx, ky - z.height() / 4.);
    zoom.mods.ctrl = true;
    rt.wheel_event(zoom);
    rt.frame(0.02);
    let rows = roll(&rt.state).rows;
    assert!(rows.count < z.rows.count);
    assert!((rows.top + rows.count / 4. - z.rows.top - z.rows.count / 4.).abs() < 0.001);
    for name in ["note-grid", "keys", "velocity", "note-ruler"] {
        let (x, y) = rt.find(name).unwrap();
        rt.button_down(x, y, PointerButton::Middle);
        rt.frame(0.02);
        rt.pointer_move(x - 60., y - 20.);
        rt.frame(0.02);
        assert!(rt.state.hand_editing());
        assert!(rt.state.ui.note_start > z.start, "{name}");
        assert!(roll(&rt.state).rows.top > rows.top);
        rt.cancel_pointer();
        rt.frame(0.02);
        assert_eq!(rt.state.ui.note_start, z.start);
        assert_eq!(roll(&rt.state).rows, rows);
        assert!(!rt.state.hand_editing());
    }
    rt.click("pitch-fit");
    assert_eq!(rt.state.ui.note_beats, 208.);
    rt.click("pitch-fit");
    assert_eq!(rt.state.ui.note_start, z.start);
    assert_eq!(roll(&rt.state).rows, rows);
    let s = &rt.state;
    assert_eq!(
        (
            s.ui.start,
            s.ui.beats,
            s.ui.follow,
            s.session.revision(),
            s.status.beat
        ),
        before
    );
}

#[test]
fn meter_offset_reference_and_playhead_match_project_time() {
    let mut s = part();
    s.edit(
        "Sync",
        vec![
            crate::ui::controls::clip_move(2, None, Some(3.25), Some(48.)),
            Edit::Meter {
                beat: 0.,
                numerator: 7,
                denominator: 8,
                from: None,
            },
            Edit::TempoPoint {
                beat: 24.,
                bpm: 180.,
                ramp: Some(true),
                from: None,
            },
            Edit::AddTrack {
                id: Some(20),
                name: Some("Reference".into()),
                instrument: None,
                color: Some(2),
            },
            Edit::AddClip {
                track: 20,
                id: Some(21),
                name: None,
                start: 2.,
                length: 54.,
                notes: vec![
                    NoteInput {
                        id: 0,
                        start: 0.5,
                        length: 1.,
                        pitch: 60,
                        velocity: 0.75,
                    },
                    NoteInput {
                        id: 0,
                        start: 5.,
                        length: 2.,
                        pitch: 61,
                        velocity: 0.75,
                    },
                    NoteInput {
                        id: 0,
                        start: 48.,
                        length: 3.,
                        pitch: 64,
                        velocity: 0.75,
                    },
                ],
            },
        ],
    );
    s.select(None, Some(2), Some(vec![]), Some(Panel::Notes))
        .unwrap();
    let before = s.session.revision();
    let mut rt = open(s, (1280., 800.));
    rt.click("roll-guides");
    assert_eq!(rt.state.ui.modal, Some(Modal::Roll));
    rt.click("reference-20");
    rt.click("tonic-0");
    rt.click("quality-Major");
    rt.click("scale-Fold");
    rt.click("audition-1");
    assert_eq!(rt.state.held.len(), 3);
    assert!(
        rt.state
            .held
            .keys()
            .all(|(_, pitch)| matches!(pitch % 12, 0 | 4 | 7))
    );
    let guide = rt.state.ui.roll.guide;
    assert_eq!(guide.name().as_deref(), Some("C"));
    assert!(guide.folded());
    assert_eq!(
        guide
            .ghosts(&rt.state, rt.state.clip().unwrap())
            .map(|n| (n.start, n.length))
            .collect::<Vec<_>>(),
        [(0., 0.25), (3.75, 2.), (46.75, 1.25)]
    );
    rt.click("guides-done");
    let r = roll(&rt.state);
    assert!(r.index(61).is_none());
    let (x, y) = rt.find("note-ruler").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
    assert!((rt.state.status.beat - 11.25).abs() < 0.001);
    assert_eq!(rt.state.ui.live.piano.get()[0], (r.width() * 0.5).round());
    rt.state.status.playing = true;
    rt.state.status.beat = 42.;
    assert!(follow(&mut rt.state));
    assert_eq!(rt.state.ui.note_start, 32.);
    assert_eq!(rt.state.session.revision(), before);
}

#[test]
fn tiny_tiles_keep_tools_and_full_pitch_fit_accessible() {
    for size in [
        (540., 420.),
        (719., 468.),
        (720., 540.),
        (910., 650.),
        (1720., 1080.),
    ] {
        let mut s = part();
        s.edit(
            "Extremes",
            vec![Edit::AddNotes {
                clip: 2,
                notes: [0, 127]
                    .map(|pitch| NoteInput {
                        id: 0,
                        pitch,
                        start: 5.,
                        length: 0.5,
                        velocity: 0.5,
                    })
                    .into(),
            }],
        );
        let mut rt = open(s, size);
        assert!(rt.find("roll-guides").is_some(), "{size:?}");
        rt.click("pitch-fit");
        let r = roll(&rt.state);
        assert!(r.y(0).is_some() && r.y(127).is_some());
        rt.click("velocity-size");
        assert!(roll(&rt.state).height() > 0.);
        rt.click("roll-guides");
        assert!(rt.find("guides-done").is_some());
        rt.click("guides-done");
        assert!(rt.state.ui.modal.is_none());
    }
}

#[test]
fn duplicate_extends_by_local_meter_and_reveals_result_in_one_undo() {
    let mut s = part();
    s.edit(
        "Bar",
        vec![
            Edit::Meter {
                beat: 0.,
                numerator: 7,
                denominator: 8,
                from: None,
            },
            crate::ui::controls::clip_move(2, None, Some(0.75), Some(4.5)),
        ],
    );
    s.selection.notes = vec![5, 6];
    s.ui.note_beats = 1.;
    let before = s.session.project().clone();
    s.duplicate();
    assert_eq!(s.clip().unwrap().length, 7.);
    assert_eq!(s.selection.notes.len(), 2);
    assert!(s.selection.notes.iter().all(|id| *id > 6));
    assert!(s.ui.note_start >= 4.);
    s.act(Command::Undo);
    assert_eq!(s.session.project(), &before);
}

#[test]
fn crossing_the_grid_edge_continues_a_drag_and_escape_restores_the_view() {
    let mut s = part();
    s.edit(
        "Long",
        vec![crate::ui::controls::clip_move(2, None, None, Some(256.))],
    );
    let mut rt = open(s, (1280., 800.));
    let before = rt.state.session.project().clone();
    let a = point(&rt, 1.08, 60);
    let b = point(&rt, 15.96, 60);
    rt.pointer_down(a.0, a.1);
    rt.frame(0.02);
    rt.pointer_move(b.0, b.1);
    rt.frame(0.02);
    for _ in 0..6 {
        let (d, _) = rt.state.ui.roll.edge.unwrap();
        assert!(roll(&rt.state).scroll_drag(&mut rt.state, &d));
    }
    assert!(rt.state.ui.note_start > 0.);
    assert!(
        rt.state
            .clip()
            .unwrap()
            .notes
            .iter()
            .find(|n| n.id == 3)
            .unwrap()
            .start
            > 16.
    );
    rt.cancel_pointer();
    rt.frame(0.02);
    assert!(rt.state.ui.roll.edge.is_none());
    assert_eq!(rt.state.ui.note_start, 0.);
    assert!(rt.state.ui.roll.follow);
    assert_eq!(rt.state.session.project(), &before);
}

#[test]
fn key_rows_shift_select_and_nonmatching_velocity_stems_stay_independent() {
    let mut s = part();
    s.edit(
        "Shared beat",
        vec![Edit::AddNotes {
            clip: 2,
            notes: vec![NoteInput {
                id: 0,
                start: 1.,
                length: 0.5,
                pitch: 62,
                velocity: 0.2,
            }],
        }],
    );
    s.selection.notes.clear();
    let mut rt = open(s, (1280., 800.));
    let (x, _) = rt.find("keys").unwrap();
    let (_, y) = point(&rt, 1., 62);
    drag(&mut rt, (x, y), (x, y), Mods::SHIFT);
    assert_eq!(rt.state.selection.notes, [7, 4]);
    let high = stem(&rt, 1., 0.6);
    let to = stem(&rt, 1., 0.8);
    drag(&mut rt, high, to, Mods::NONE);
    let notes = &rt.state.clip().unwrap().notes;
    assert!((notes[0].velocity - 0.8).abs() < 0.001);
    assert_eq!(notes[1].velocity, 0.2);
    assert_eq!(notes[2].velocity, 0.5);
}

#[test]
fn group_bounds_keep_intervals_and_short_notes_intact() {
    let mut s = part();
    s.edit(
        "Edge",
        vec![Edit::Note {
            clip: 2,
            note: 3,
            start: Some(0.02),
            length: Some(0.035),
            pitch: Some(126),
            velocity: None,
        }],
    );
    let c = s.clip().unwrap();
    let ids = HashSet::from([3, 4]);
    let (move_edit, delta, shift) = shifted(c, &ids, -2., 12, false, false);
    assert_eq!(delta, -0.02);
    assert_eq!(shift, 1);
    let preview = s.session.stage(&[move_edit], &[]).unwrap().project;
    let moved = &preview.clip(2).unwrap().1.notes;
    assert_eq!(moved[0].pitch, 127);
    assert_eq!(moved[1].pitch, 63);
    assert_eq!(moved[1].start, 1.98);
    let (resize, delta, _) = shifted(c, &ids, -1., 0, true, false);
    assert!((delta - (MIN_BEAT - 0.035)).abs() < 1e-8);
    let preview = s.session.stage(&[resize], &[]).unwrap().project;
    let sized = &preview.clip(2).unwrap().1.notes;
    assert!(sized[0].length >= MIN_BEAT && (sized[1].length - (0.5 + delta)).abs() < 1e-8);
}

#[test]
fn take_b_view_only_and_dragging_prevents_follow_until_release() {
    let mut s = part();
    s.session
        .propose(
            "Second voice",
            Author::Agent,
            vec![Edit::Transpose {
                clip: 2,
                notes: None,
                semitones: 1,
            }],
            &[],
        )
        .unwrap();
    let mut rt = open(s, (1280., 800.));
    let before = rt.state.session.revision();
    let p = point(&rt, 1., 62);
    drag(&mut rt, p, p, Mods::NONE);
    assert_eq!(rt.state.session.revision(), before);
    assert!(rt.state.session.variation().is_some());
    assert!(!rt.state.hand_editing());
    rt.state.act(Command::Discard);
    let (x, y) = point(&rt, 1.05, 60);
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.state.status.playing = true;
    rt.state.status.beat = 12.;
    rt.state.ui.note_beats = 4.;
    assert!(!follow(&mut rt.state));
    rt.cancel_pointer();
    rt.frame(0.02);
    assert!(follow(&mut rt.state));
}

#[test]
fn focusing_notes_frames_disjoint_locations_and_reverts() {
    let mut s = part();
    s.edit(
        "Late",
        vec![
            crate::ui::controls::clip_move(2, None, None, Some(8192.)),
            Edit::AddNotes {
                clip: 2,
                notes: vec![NoteInput {
                    id: 0,
                    start: 8000.5,
                    pitch: 108,
                    length: 3.,
                    velocity: 0.63,
                }],
            },
        ],
    );
    let mut rt = open(s, (540., 420.));
    let (old_start, old_span) = (rt.state.ui.note_start, rt.state.ui.note_beats);
    rt.state.focus_notes();
    assert!(
        rt.state.ui.note_start < 8000.5 && rt.state.ui.note_start + rt.state.ui.note_beats > 8003.5
    );
    assert!(roll(&rt.state).y(108).is_some());
    rt.state.fit_roll();
    assert_eq!(
        (rt.state.ui.note_start, rt.state.ui.note_beats),
        (old_start, old_span)
    );
}

#[test]
fn fine_velocity_and_absolute_group_level_are_distinct() {
    let mut s = part();
    s.selection.notes = vec![3, 4];
    let mut rt = open(s, (1280., 800.));
    let a = stem(&rt, 1., 0.6);
    let b = (a.0, a.1 - 5.);
    drag(
        &mut rt,
        a,
        b,
        Mods {
            ctrl: true,
            cmd: true,
            ..Mods::NONE
        },
    );
    let c = rt.state.clip().unwrap();
    assert!((c.notes[0].velocity - 0.61).abs() < 0.001);
    assert!((c.notes[1].velocity - 0.51).abs() < 0.001);
    let end = stem(&rt, 1., 0.3);
    drag(
        &mut rt,
        a,
        end,
        Mods {
            alt: true,
            ..Mods::NONE
        },
    );
    let notes = &rt.state.clip().unwrap().notes;
    assert!((notes[0].velocity - 0.3).abs() < 0.001);
    assert_eq!(notes[0].velocity, notes[1].velocity);
    assert_eq!(notes[2].velocity, 0.8);
}
