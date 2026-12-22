use super::*;
use cadence_core::Command;
use rune::{Env, Runtime};

#[test]
fn small_tile_reaches_the_rhythm_without_panning_the_board() {
    let mut state = Studio::new();
    state.act(Command::New { name: None });
    let mut rt = Runtime::new(
        state,
        |s, _| view(s, [540., 360.]),
        (540., 360.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    for target in ["grid.presets", "grid.preset.5", "grid.try"] {
        rt.click(target);
        rt.frame(0.02);
    }
    assert!(in_take(&rt.state));
    assert_eq!(current(&rt.state).unwrap().name, "Starling");
    assert!(rt.find("grid.count.1.Cycles").is_none());
    rt.state.act(Command::Keep);
    rt.frame(0.02);
    rt.click("grid.jump.4");
    rt.frame(0.02);
    rt.click("grid.count.4.Hits.+");
    rt.frame(0.02);
    assert!(matches!(
        current(&rt.state).unwrap().node(4).unwrap().unit,
        Unit::Pulse { hits: 6, .. }
    ));
    rt.click("grid.dismiss");
    rt.frame(0.02);
    rt.click("grid.jump.3");
    rt.frame(0.02);
    rt.click("grid.choice.3.Pressure");
    rt.frame(0.02);
    assert!(matches!(
        current(&rt.state).unwrap().node(3).unwrap().unit,
        Unit::Control {
            source: cadence_grid::Source::Pressure
        }
    ));
}

#[test]
fn synced_instrument_handles_count_gestures_and_phase_swaps_in_one_undo() {
    let mut rt = editor();
    rt.click("grid.presets");
    rt.frame(0.02);
    rt.click("grid.preset.5");
    rt.frame(0.02);
    let g = current(&rt.state).unwrap().clone();
    assert_eq!(g.name, "Starling");
    rt.click("grid.node.4");
    rt.frame(0.02);
    let rev = rt.state.session.revision();
    let (x, y) = rt.find("grid.count.4.Steps").unwrap();
    rt.pointer_down(x, y);
    for dx in [-66., -47., -60.] {
        rt.pointer_move(x + dx, y);
        rt.frame(0.02);
        assert_eq!(rt.state.session.revision(), rev);
        current(&rt.state).unwrap().validate().unwrap();
    }
    rt.pointer_up(x - 60., y);
    rt.frame(0.02);
    assert_eq!(rt.state.session.revision(), rev + 1);
    assert!(
        matches!(current(&rt.state).unwrap().node(4).unwrap().unit,Unit::Pulse{steps,hits,..} if steps<8 && hits<=steps)
    );
    rt.state.act(Command::Undo);
    rt.frame(0.02);
    assert_eq!(current(&rt.state), Some(&g));
    rt.click("grid.rotate.4.3");
    rt.frame(0.02);
    assert!(matches!(
        current(&rt.state).unwrap().node(4).unwrap().unit,
        Unit::Pulse { rotate: 3, .. }
    ));
    rt.click("grid.node.1");
    rt.frame(0.02);
    rt.click("grid.choice.1.Note");
    rt.frame(0.02);
    rt.click("grid.count.1.Beats.+");
    rt.frame(0.02);
    assert!(matches!(
        current(&rt.state).unwrap().node(1).unwrap().unit,
        Unit::Phase {
            sync: cadence_grid::PhaseSync::Note,
            span: 3,
            ..
        }
    ));
    rt.click("grid.node.2");
    rt.frame(0.02);
    rt.click("grid.choice.2.Slide");
    rt.frame(0.02);
    rt.click("grid.count.2.Length.−");
    rt.frame(0.02);
    assert!(matches!(
        current(&rt.state).unwrap().node(2).unwrap().unit,
        Unit::Lane {
            mode: cadence_grid::LaneMode::Slide,
            length: 7,
            ..
        }
    ));
    let (x, y) = rt.find("grid.param.2.step_3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x, y - 27.);
    rt.frame(0.02);
    rt.pointer_up(x, y - 27.);
    rt.frame(0.02);
    assert!(
        matches!(current(&rt.state).unwrap().node(2).unwrap().unit,Unit::Lane{values,..} if values[2]>7. && values[1]==12.)
    );
}

#[test]
fn adding_clocks_and_fanning_out_does_not_replace_a_sibling_cable() {
    let g = Graph::default();
    let (clock, phase) = patch::add(&g, 1, patch::rhythm(1)[0]).unwrap();
    let [_, lane, pulse] = patch::rhythm(phase);
    let (with_lane, lane) = patch::add(&clock, phase, lane).unwrap();
    let (mut g, pulse) = patch::add(&with_lane, phase, pulse).unwrap();
    assert_eq!(patch::consumers(&g, phase).len(), 2);
    g = connect(&g, Jack::Input(7, "pitch"), Some(lane)).unwrap();
    g = connect(&g, Jack::Input(2, "gate"), Some(pulse)).unwrap();
    g = connect(&g, Jack::Input(pulse, "fill"), Some(4)).unwrap();
    g = connect(&g, Jack::Input(lane, "shift"), Some(4)).unwrap();
    assert!(connect(&g, Jack::Input(lane, "phase"), Some(7)).is_err());
    assert!(connect(&g, Jack::Input(pulse, "phase"), None).is_err());
    assert_eq!(
        cadence_grid::Program::compile(&g, 48000.)
            .unwrap()
            .active_nodes(),
        g.nodes.len()
    );
}

#[test]
fn opt_in_steps_conversion_preserves_notes_and_wiring() {
    let mut rt = editor();
    rt.update(|s, _| install(s, 4));
    rt.frame(0.02);
    let old = current(&rt.state).unwrap().clone();
    let Unit::Steps { values, .. } = old.node(1).unwrap().unit else {
        panic!()
    };
    rt.click("grid.node.1");
    rt.frame(0.02);
    rt.click("grid.sync");
    rt.frame(0.02);
    let synced = current(&rt.state).unwrap();
    assert!(
        matches!(synced.node(1).unwrap().unit,Unit::Lane{phase:8,values:now,..} if now==values)
    );
    assert_eq!(patch::consumers(synced, 1), patch::consumers(&old, 1));
    rt.state.act(Command::Undo);
    assert_eq!(current(&rt.state), Some(&old));
}

fn editor() -> Runtime<Studio> {
    let mut state = Studio::new();
    if current(&state).is_some() {
        state.set_graph(None, "Original sound");
    }
    let revision = state.session.revision();
    let mut rt = Runtime::new(
        state,
        |s, _| view(s, [1200., 620.]),
        (1200., 620.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    assert_eq!(rt.state.session.revision(), revision);
    rt.click("grid.install");
    rt.frame(0.02);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
    rt
}

#[test]
fn splice_then_remove_in_the_live_editor() {
    let mut rt = editor();
    rt.click("grid.node.6");
    rt.frame(0.02);
    rt.click("grid.add");
    rt.frame(0.02);
    rt.click("grid.add.Filter");
    rt.frame(0.02);
    let graph = current(&rt.state).unwrap();
    assert_eq!(graph.nodes.len(), 9);
    assert_eq!(Jack::Input(7, "phase").source(graph), Some(9));
    assert_eq!(Jack::Input(8, "phase").source(graph), Some(9));
    rt.click("grid.remove");
    rt.frame(0.02);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
}

#[test]
fn cable_drag_and_two_taps_commit_only_legal_connections() {
    let mut rt = editor();
    let start = rt.find("grid.jack.out.7").unwrap();
    let end = rt.find("grid.jack.in.8.phase").unwrap();
    rt.pointer_down(start.0, start.1);
    rt.pointer_move(end.0, end.1);
    rt.frame(0.02);
    rt.pointer_up(end.0, end.1);
    rt.frame(0.02);
    assert_eq!(
        Jack::Input(8, "phase").source(current(&rt.state).unwrap()),
        Some(7)
    );
    let before = rt.state.session.revision();
    rt.click("grid.jack.out.8");
    rt.frame(0.02);
    rt.click("grid.jack.in.7.phase");
    rt.frame(0.02);
    assert_eq!(rt.state.session.revision(), before);
    rt.click("grid.jack.in.8.phase");
    rt.frame(0.02);
    rt.click("grid.jack.out.6");
    rt.frame(0.02);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
}

#[test]
fn a_cable_cannot_jump_tracks_or_survive_a_change_to_its_source() {
    let mut rt = editor();
    let a = rt.state.selection.track.unwrap();
    let b = rt
        .state
        .project()
        .tracks
        .iter()
        .find(|t| t.id != a)
        .unwrap()
        .id;
    rt.update(move |s, _| {
        s.select(Some(b), None, None, None).unwrap();
        s.set_graph(Some(Graph::default()), "Second voice");
        s.select(Some(a), None, None, None).unwrap();
    });
    rt.frame(0.02);
    let rev = rt.state.session.revision();
    let (x, y) = rt.find("grid.jack.out.7").unwrap();
    let (u, v) = rt.find("grid.jack.in.8.phase").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.02);
    assert!(rt.state.hand_editing());
    rt.pointer_move(u, v);
    rt.frame(0.02);
    rt.update(move |s, _| s.select(Some(b), None, None, None).unwrap());
    rt.pointer_up(u, v);
    rt.frame(0.02);
    assert!(!rt.state.hand_editing());
    assert_eq!(rt.state.session.revision(), rev);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
    rt.click("grid.jack.out.7");
    rt.frame(0.02);
    assert!(!rt.state.hand_editing());
    assert_eq!(rt.state.grid.wire, Some(Jack::Send(7)));
    rt.update(move |s, _| s.select(Some(a), None, None, None).unwrap());
    rt.click("grid.jack.in.8.phase");
    rt.frame(0.02);
    assert_eq!(rt.state.session.revision(), rev);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
    rt.update(|s, _| s.act(Command::Undo));
    assert!(rt.state.grid.wire.is_none());
}

#[test]
fn parameter_gesture_is_one_undoable_change() {
    let mut rt = editor();
    let rev = rt.state.session.revision();
    let (x, y) = rt.find("grid.param.7.detune").unwrap();
    rt.pointer_down(x, y);
    for dx in [8., 30., 60.] {
        rt.pointer_move(x + dx, y);
        rt.frame(0.02);
        assert_eq!(rt.state.session.revision(), rev);
        let g = current(&rt.state).unwrap();
        assert!(matches!(g.node(7).unwrap().unit, Unit::Osc { detune, .. } if detune > 0.));
    }
    rt.pointer_up(x + 60., y);
    rt.frame(0.02);
    assert!(rt.state.preview.is_none());
    assert_eq!(rt.state.session.revision(), rev + 1);
    rt.state.act(Command::Undo);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
}

#[test]
fn twists_are_composed_from_editable_modules_and_keep_undo_atomic() {
    for (_, graph) in cadence_grid::presets() {
        for twist in [patch::Twist::Tide, patch::Twist::Chime, patch::Twist::Skip] {
            let b = twist.apply(&graph, 120.).unwrap();
            let p = cadence_grid::Program::compile(&b, 48000.).unwrap();
            assert!(b.nodes.starts_with(&graph.nodes));
            assert_eq!(b.nodes.len(), p.active_nodes());
            assert!(p.active_nodes() > graph.nodes.len());
        }
    }
    let mut rt = editor();
    rt.click("grid.twist");
    rt.frame(0.02);
    rt.click("grid.twist.tide");
    rt.frame(0.02);
    assert!(in_take(&rt.state));
    let b = current(&rt.state).unwrap().clone();
    assert_eq!(b.nodes.len(), 11);
    rt.state.act(Command::Compare { side: Side::A });
    assert_eq!(current(&rt.state), Some(&Graph::default()));
    rt.state.act(Command::Compare { side: Side::B });
    assert_eq!(current(&rt.state), Some(&b));
    rt.state.act(Command::Keep);
    assert_eq!(current(&rt.state), Some(&b));
    rt.state.act(Command::Undo);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
}

#[test]
fn step_bank_edits_values_and_rates_from_the_song_tempo() {
    let mut rt = editor();
    rt.click("grid.presets");
    rt.frame(0.02);
    rt.click("grid.preset.4");
    rt.frame(0.02);
    rt.click("grid.node.1");
    rt.frame(0.02);
    rt.click("grid.rate.1.2");
    rt.frame(0.02);
    let (x, y) = rt.find("grid.param.1.step_3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x, y - 38.);
    rt.frame(0.02);
    rt.pointer_up(x, y - 38.);
    rt.frame(0.02);
    let g = current(&rt.state).unwrap();
    let Unit::Steps { hz, values } = g.node(1).unwrap().unit else {
        unreachable!()
    };
    assert_eq!(hz, rt.state.project().bpm as f32 / 30.);
    assert!(values[2] > 10.);
    assert_eq!(values[1], 12.);
}

#[test]
fn macro_edit_changes_the_host_patch_without_rewiring() {
    let mut rt = editor();
    rt.state.act(Command::New { name: None });
    rt.frame(0.02);
    rt.click("grid.install");
    rt.frame(0.02);
    rt.click("grid.node.4");
    rt.frame(0.02);
    let before = rt.state.track().unwrap().patch.morph;
    let (x, y) = rt.find("grid.param.4.morph").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 62., y);
    rt.frame(0.02);
    rt.pointer_up(x + 62., y);
    rt.frame(0.02);
    assert!(rt.state.track().unwrap().patch.morph > 0.65);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
    rt.state.act(Command::Undo);
    assert_eq!(rt.state.track().unwrap().patch.morph, before);
}

#[test]
fn comparison_shows_changes_without_edit_controls() {
    let mut rt = editor();
    let a = current(&rt.state).unwrap().clone();
    let b = connect(&a, Jack::Input(8, "phase"), Some(7)).unwrap();
    assert_eq!(delta(&a, b.node(8).unwrap()), Some("Rewired"));
    assert_eq!(delta(&a, b.node(7).unwrap()), None);
    rt.update(|s, _| propose(s, b, "Change phase".into()));
    rt.frame(0.02);
    rt.click("grid.node.8");
    rt.frame(0.02);
    assert_eq!(rt.state.grid.selected, Some(8));
    for key in [
        "grid.param.8.ratio",
        "grid.remove",
        "grid.output",
        "grid.jack.out.7",
        "grid.route",
    ] {
        assert!(rt.find(key).is_none(), "{key}");
    }
    rt.update(|s, _| s.act(Command::Keep));
    rt.frame(0.02);
    assert!(rt.find("grid.param.8.ratio").is_some());
    rt.update(|s, _| {
        s.act(Command::Propose {
            label: "Remove instrument".into(),
            edits: vec![Edit::Patch {
                track: s.selection.track.unwrap(),
                patch: PatchUpdate {
                    clear_graph: Some(true),
                    ..Default::default()
                },
            }],
        })
    });
    rt.frame(0.02);
    assert!(in_take(&rt.state));
    assert!(rt.find("grid.install").is_none());
    assert!(rt.find("grid.viewport").is_none());
    assert!(rt.find("grid.back").is_some());
}

#[test]
fn a_pulse_twist_can_be_redrawn_in_fractions_after_keep() {
    let mut rt = editor();
    rt.click("grid.twist");
    rt.frame(0.02);
    rt.click("grid.twist.skip");
    rt.frame(0.02);
    rt.update(|s, _| s.act(Command::Keep));
    rt.frame(0.02);
    rt.click("grid.node.9");
    rt.frame(0.02);
    let rev = rt.state.session.revision();
    for _ in 0..2 {
        rt.click("grid.step_range");
        rt.frame(0.02);
        assert_eq!(rev, rt.state.session.revision());
    }
    let (x, y) = rt.find("grid.param.9.step_2").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x, y - 25.);
    rt.frame(0.02);
    rt.pointer_up(x, y - 25.);
    rt.frame(0.02);
    let Unit::Steps { values, .. } = current(&rt.state).unwrap().node(9).unwrap().unit else {
        unreachable!()
    };
    assert!((0.5..0.9).contains(&values[1]), "{values:?}");
    assert_eq!(values[2], 0.66);
    assert_eq!(rev + 1, rt.state.session.revision());
}

#[test]
fn effect_take_does_not_replace_instrument_and_one_wire_undo_is_precise() {
    let mut rt = editor();
    let rev = rt.state.session.revision();
    rt.click("grid.effect");
    rt.frame(0.02);
    assert!(rt.state.grid.is_effect());
    assert!(current(&rt.state).is_none());
    assert_eq!(rt.state.session.revision(), rev);
    rt.click("grid.try");
    rt.frame(0.02);
    assert!(in_take(&rt.state));
    let first = factory(true)[0].1.clone();
    assert_eq!(current(&rt.state), Some(&first));
    assert!(rt.find("grid.fx.wet").is_none());
    assert!(rt.find("grid.jack.out.2").is_none());
    rt.update(|s, _| s.act(Command::Compare { side: Side::A }));
    rt.frame(0.02);
    assert!(current(&rt.state).is_none());
    rt.update(|s, _| s.act(Command::Compare { side: Side::B }));
    rt.update(|s, _| s.act(Command::Keep));
    rt.frame(0.02);
    assert!(rt.find("grid.fx.wet").is_some());
    rt.click("grid.jack.out.2");
    rt.frame(0.02);
    rt.click("grid.jack.in.4.input");
    rt.frame(0.02);
    assert_eq!(
        Jack::Input(4, "input").source(current(&rt.state).unwrap()),
        Some(2)
    );
    rt.update(|s, _| s.act(Command::Undo));
    rt.frame(0.02);
    assert_eq!(current(&rt.state), Some(&first));
    rt.click("grid.instrument");
    rt.frame(0.02);
    assert_eq!(current(&rt.state), Some(&Graph::default()));
    rt.click("grid.effect");
    rt.frame(0.02);
    assert_eq!(current(&rt.state), Some(&first));
}

#[test]
fn wet_level_makes_one_undo_and_bypass_recalls_the_blend() {
    let mut rt = editor();
    rt.click("grid.effect");
    rt.frame(0.02);
    rt.click("grid.install");
    rt.frame(0.02);
    let rev = rt.state.session.revision();
    let (x, y) = rt.find("grid.fx.wet").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x - 15., y);
    rt.frame(0.02);
    assert_eq!(rt.state.session.revision(), rev);
    rt.pointer_up(x - 15., y);
    rt.frame(0.02);
    let wet = rt.state.track().unwrap().patch.fx_wet;
    assert!((0.25..0.5).contains(&wet), "{wet}");
    assert_eq!(rt.state.session.revision(), rev + 1);
    rt.click("grid.fx.bypass");
    rt.frame(0.02);
    assert_eq!(rt.state.track().unwrap().patch.fx_wet, 0.);
    rt.click("grid.fx.bypass");
    rt.frame(0.02);
    assert_eq!(rt.state.track().unwrap().patch.fx_wet, wet);
    for _ in 0..3 {
        rt.update(|s, _| s.act(Command::Undo));
    }
    rt.frame(0.02);
    assert_eq!(rt.state.track().unwrap().patch.fx_wet, 1.);
    rt.click("grid.node.3");
    rt.frame(0.02);
    rt.click("grid.beat.3.2");
    rt.frame(0.02);
    assert!(matches!(
        current(&rt.state).unwrap().node(3).unwrap().unit,
        Unit::Beat { beats: 2., .. }
    ));
    rt.click("grid.presets");
    rt.frame(0.02);
    rt.click("grid.clear");
    rt.frame(0.02);
    assert!(current(&rt.state).is_none());
    assert_eq!(
        rt.state.track().unwrap().patch.graph.as_deref(),
        Some(&Graph::default())
    );
}

#[test]
fn effect_palette_taps_a_follower_without_interrupting_audio() {
    let mut rt = editor();
    for key in [
        "grid.effect",
        "grid.install",
        "grid.node.1",
        "grid.add",
        "grid.add.Follower",
    ] {
        rt.click(key);
        rt.frame(0.02);
    }
    assert_eq!(rt.state.grid.wire, Some(Jack::Send(6)));
    let g = current(&rt.state).unwrap();
    assert_eq!(Jack::Input(4, "input").source(g), Some(1));
    assert!(connect(g, Jack::Left, Some(6)).is_err());
    rt.click("grid.jack.in.4.cutoff");
    rt.frame(0.02);
    let g = current(&rt.state).unwrap();
    g.validate_effect().unwrap();
    assert_eq!(Jack::Input(4, "cutoff").source(g), Some(6));
}
