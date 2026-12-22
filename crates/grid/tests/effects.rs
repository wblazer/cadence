use cadence_grid::{Channel, Controls, Effect, Graph, Node, Program, Unit, effect_presets};
use serde_json::json;

fn at(index: usize) -> Graph {
    effect_presets().remove(index).1
}

#[test]
fn effect_paths_require_audio_on_both_sides_not_merely_a_parked_input() {
    let mut g = at(0);
    assert!(
        Program::compile(&g, 48000.)
            .unwrap_err()
            .to_string()
            .contains("fx_graph")
    );
    assert!(Graph::default().validate_effect().is_err());
    for unit in [
        Unit::Constant { value: 1. },
        Unit::Scale {
            input: 1,
            gain: 1.,
            bias: 0.1,
        },
        Unit::Add { a: 1, b: 3 },
        Unit::Mix {
            a: 1,
            b: 3,
            balance: 0.5,
            modulation: None,
            depth: 1.,
        },
    ] {
        g.nodes[4].unit = unit;
        let message = g.validate_effect().unwrap_err().to_string();
        assert!(message.contains("right output 5"), "{message}");
        assert_eq!(
            Effect::compile(&g, 48000.).unwrap_err().to_string(),
            message
        );
    }
    g.nodes[4].unit = Unit::Multiply { a: 2, b: 3 };
    g.validate_effect().unwrap();
    g.nodes.push(Node {
        id: 9,
        unit: Unit::Follower {
            input: 9,
            attack: 0.1,
            release: 0.2,
        },
    });
    assert!(
        g.validate_effect()
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
    g.nodes.last_mut().unwrap().unit = Unit::Follower {
        input: 1,
        attack: f32::NAN,
        release: 0.2,
    };
    assert!(
        g.validate_effect()
            .unwrap_err()
            .to_string()
            .contains("9.attack")
    );
    g.nodes.pop();
    if let Unit::Beat { beats, .. } = &mut g.nodes[2].unit {
        *beats = 0.;
    }
    assert!(
        g.validate_effect()
            .unwrap_err()
            .to_string()
            .contains("3.beats")
    );
}

#[test]
fn stereo_input_respects_the_wires_and_survives_serialization() {
    let graph: Graph = serde_json::from_value(json!({
        "nodes": [
            {"id": 71, "unit": {"kind":"input","channel":"right"}},
            {"id": 11, "unit": {"kind":"input","channel":"left"}}
        ], "left":71, "right":11
    }))
    .unwrap();
    let mut fx = Effect::compile(&graph, 44100.).unwrap();
    assert_eq!(
        fx.tick([0.25, -0.75], 0., Controls::default()),
        [-0.75, 0.25]
    );
    assert_eq!(
        fx.tick([f32::NAN, f32::INFINITY], 0., Controls::default()),
        [0., 0.]
    );
    let mut mono = graph.clone();
    mono.right = None;
    let mut fx = Effect::compile(&mono, 44100.).unwrap();
    assert_eq!(
        fx.tick([0.25, -0.75], 0., Controls::default()),
        [-0.75, -0.75]
    );
    for (_, g) in effect_presets() {
        let copy: Graph = serde_json::from_slice(&serde_json::to_vec(&g).unwrap()).unwrap();
        assert_eq!(g, copy);
        assert!(g.nodes.iter().any(|n| n.unit
            == Unit::Input {
                channel: Channel::Left
            }));
        assert!(g.nodes.iter().any(|n| n.unit
            == Unit::Input {
                channel: Channel::Right
            }));
        let mut fx = Effect::compile(&copy, 48000.).unwrap();
        for i in 0..1000 {
            let beat = i as f64 / 100.;
            assert_eq!(fx.tick([0.; 2], beat, Controls::default()), [0.; 2]);
        }
    }
}

#[test]
fn beat_phase_follows_transport_seeks_and_loop_points_not_a_free_running_clock() {
    let mut fx = Effect::compile(&at(2), 48000.).unwrap();
    let mut peek = |beat| fx.tick([0.5, 0.5], beat, Controls::default());
    let a = peek(0.5);
    assert!(a[0] > 0.67 && a[1] < 0.16);
    for i in 0..1440 {
        peek(1.1 + i as f64 / 12345.);
    }
    assert_eq!(peek(0.5), a);
    assert_eq!(peek(40000.5), a);
    assert_eq!(peek(1.5), [a[1], a[0]]);
}

#[test]
fn follower_opens_on_input_releases_and_inherits_through_live_edits() {
    let g = at(1);
    let mut a = Effect::compile(&g, 48000.).unwrap();
    let envelope = |fx: &Effect| fx.signals().find(|(id, _)| *id == 4).unwrap().1;
    assert_eq!(envelope(&a), 0.);
    for _ in 0..3000 {
        a.tick([0.6; 2], 0., Controls::default());
    }
    assert!(envelope(&a) > 0.59);
    let mut b = Effect::compile(&g, 48000.).unwrap();
    b.inherit(&a);
    for _ in 0..2400 {
        assert_eq!(
            a.tick([0.; 2], 0., Controls::default()),
            b.tick([0.; 2], 0., Controls::default())
        );
    }
    assert!((0.38..0.43).contains(&envelope(&a)));
    b.reset();
    assert_eq!(b.tick([0.; 2], 0., Controls::default()), [0.; 2]);
    assert_eq!(envelope(&b), 0.);
}
