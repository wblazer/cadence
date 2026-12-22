use cadence_grid::{Controls, Graph, MAX_NODES, Node, Program, Unit, VoiceState, presets};
use serde_json::{Value, json};

fn graph(nodes: Value, left: u16) -> Graph {
    serde_json::from_value(json!({"nodes": nodes, "left": left})).unwrap()
}

fn failure(g: &Graph, contains: &str) {
    let message = g.validate().unwrap_err().to_string();
    assert!(message.contains(contains), "{message}");
    assert_eq!(
        message,
        Program::compile(g, 48000.).unwrap_err().to_string()
    );
}

#[test]
fn agent_schema_serialization_and_error_paths() {
    let schema = serde_json::to_value(schemars::schema_for!(Graph)).unwrap();
    assert_eq!(schema["properties"]["nodes"]["maxItems"], MAX_NODES);
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["$defs"]["Unit"]["oneOf"].as_array().unwrap().len(),
        19
    );
    let g = graph(
        json!([
            {"id": 1, "unit": {"kind":"osc","wave":"sine","ratio":2}},
            {"id": 2, "unit": {"kind":"osc","wave":"sine","phase":1,"index":0.18}}
        ]),
        2,
    );
    g.validate().unwrap();
    assert!(matches!(
        g.nodes[1].unit,
        Unit::Osc {
            ratio: 1.,
            phase: Some(1),
            ..
        }
    ));
    for (_, g) in presets() {
        let copy = serde_json::from_slice::<Graph>(&serde_json::to_vec(&g).unwrap()).unwrap();
        assert_eq!(g, copy);
    }
    for bad in [
        json!({"kind":"osc","detunes":7}),
        json!({"kind":"nothing"}),
        json!({"kind":"mix","b":1}),
        json!({"kind":"hold","clock":-1,"input":2}),
        json!({"kind":"steps","hz":5,"values":[1,2,3,4]}),
    ] {
        assert!(serde_json::from_value::<Unit>(bad).is_err());
    }
}

#[test]
fn bounded_ids_cables_outputs_and_cycles_including_parked_nodes() {
    let mut g = graph(json!([]), 1);
    failure(&g, "1–32");
    g.nodes = vec![Node {
        id: 0,
        unit: Unit::Constant { value: 0. },
    }];
    failure(&g, "positive");
    g.nodes[0].id = 1;
    g.nodes.push(g.nodes[0]);
    failure(&g, "duplicate id");
    g.nodes[1].id = 65535;
    g.right = Some(2);
    failure(&g, "right output: node 2");
    g.left = 2;
    failure(&g, "left output: node 2");
    g.left = 1;
    g.right = None;
    g.nodes[1].unit = Unit::Add { a: 1, b: 42 };
    failure(&g, "65535.b: source 42");
    g.nodes[1].unit = Unit::Add { a: 1, b: 65535 };
    failure(&g, "cycle 65535 → 65535");
    let g = graph(
        json!([
            {"id":8,"unit":{"kind":"osc","phase":6}},
            {"id":6,"unit":{"kind":"filter","input":2}},
            {"id":2,"unit":{"kind":"slew","input":8,"seconds":0.1}}
        ]),
        8,
    );
    failure(&g, "2.input: cycle 8 → 6 → 2 → 8");
    let mut g = graph(json!([{"id":1,"unit":{"kind":"osc"}}]), MAX_NODES as u16);
    for id in 2..=MAX_NODES as u16 {
        g.nodes.push(Node {
            id,
            unit: Unit::Multiply {
                a: id - 1,
                b: id - 1,
            },
        });
    }
    assert_eq!(
        Program::compile(&g, 44100.).unwrap().active_nodes(),
        MAX_NODES
    );
    g.nodes.push(g.nodes[0]);
    failure(&g, "got 33");
}

#[test]
fn out_of_domain_numbers_never_hit_the_callback() {
    let mut g = Graph::default();
    for sr in [f32::NAN, 0., 7999., f32::INFINITY, 1e7] {
        assert!(Program::compile(&g, sr).is_err());
    }
    for unit in [
        Unit::Constant { value: f32::NAN },
        Unit::Scale {
            input: 2,
            gain: 1.,
            bias: f32::NEG_INFINITY,
        },
        Unit::Steps {
            hz: 2.,
            values: [49.; 8],
        },
        Unit::Slew {
            input: 2,
            seconds: 0.,
        },
        serde_json::from_value(json!({"kind":"filter","input":2,"resonance":1.001})).unwrap(),
        serde_json::from_value(json!({"kind":"osc","ratio":0})).unwrap(),
        serde_json::from_value(json!({"kind":"shape","input":2,"drive":17})).unwrap(),
    ] {
        g.nodes[0].unit = unit;
        failure(&g, "Grid node 1.");
    }
}

#[test]
fn schedule_is_stable_and_dead_branches_are_free() {
    let mut g = Graph::default();
    let p = Program::compile(&g, 48000.).unwrap();
    assert_eq!(p.active_nodes(), g.nodes.len());
    g.nodes.reverse();
    g.nodes.push(Node {
        id: 65,
        unit: Unit::Constant { value: 4. },
    });
    g.name = "Different title".into();
    assert_eq!(p, Program::compile(&g, 48000.).unwrap());
    g.right = Some(65);
    let p2 = Program::compile(&g, 48000.).unwrap();
    assert_ne!(p.fingerprint(), p2.fingerprint());
    let mut a = VoiceState::new(&p, 60., 1., 7);
    let mut b = VoiceState::new(&p2, 60., 1., 7);
    let mut difference = 0.;
    for _ in 0..4096 {
        let v = a.tick(&p, true, 1., Controls::default());
        let w = b.tick(&p2, true, 1., Controls::default());
        assert_eq!(v[0], w[0]);
        difference += (v[1] - w[1]).abs();
    }
    assert!(difference > 100.);
}
