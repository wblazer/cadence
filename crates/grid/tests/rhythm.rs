use cadence_grid::{Controls, Graph, Id, Performance, Program, VoiceState, pulse_hit};
use serde_json::{Value, json};

fn voice(nodes: Value, output: Id) -> (Program, VoiceState) {
    let graph = serde_json::from_value(json!({"nodes":nodes,"left":output})).unwrap();
    let p = Program::compile(&graph, 48000.).unwrap();
    let v = VoiceState::new(&p, 60., 1., 7);
    (p, v)
}

fn read(v: &mut VoiceState, p: &Program, at: Performance) -> f32 {
    v.tick_at(p, true, 1., Controls::default(), &at);
    v.signals(p).last().unwrap().1
}

#[test]
fn phase_clocks_are_random_access_and_keep_long_song_precision() {
    for (sync, expected) in [("song", 0.3125), ("bar", 0.5), ("note", 0.875)] {
        let (p, mut v) = voice(
            json!([
                {"id":1,"unit":{"kind":"phase","sync":sync,"cycles":3,"span":2,"offset":0.125}}
            ]),
            1,
        );
        let at = Performance {
            song: 1_000_000.125,
            bar: 300_000.25,
            note: 0.5,
            ..Default::default()
        };
        assert_eq!(read(&mut v, &p, at), expected);
        assert_eq!(read(&mut v, &p, Performance::default()), 0.125);
        assert_eq!(read(&mut v, &p, at), expected);
    }
}

#[test]
fn lane_wraps_interpolates_and_can_read_backwards() {
    for (mode, expected) in [("hold", [0., 7., 12., 7.]), ("slide", [2., 9.5, 6., 7.])] {
        let (p, mut v) = voice(
            json!([
                {"id":1,"unit":{"kind":"control","source":"bend"}},
                {"id":2,"unit":{"kind":"control","source":"wheel"}},
                {"id":3,"unit":{"kind":"lane","mode":mode,"phase":1,"shift":2,"length":4,"values":[0,4,7,12,17,21,-12,8]}}
            ]),
            3,
        );
        for ((bend, wheel), want) in [(1024, 0), (5120, 0), (-1024, 0), (2048, 127)]
            .into_iter()
            .zip(expected)
        {
            let at = Performance {
                bend,
                wheel,
                ..Default::default()
            };
            assert_eq!(read(&mut v, &p, at), want);
        }
    }
}

#[test]
fn balanced_rotations_and_latched_fill_cannot_fire_mid_step() {
    for steps in 1..=32 {
        for hits in 0..=steps {
            for rotate in 0..steps {
                assert_eq!(
                    (0..steps)
                        .filter(|&i| pulse_hit(i, steps, hits, rotate))
                        .count(),
                    hits as usize
                );
                assert_eq!(pulse_hit(rotate, steps, hits, rotate), hits > 0);
            }
        }
    }
    let (p, mut v) = voice(
        json!([
            {"id":1,"unit":{"kind":"phase"}},
            {"id":2,"unit":{"kind":"control","source":"pressure"}},
            {"id":3,"unit":{"kind":"pulse","phase":1,"fill":2,"steps":8,"hits":3,"width":0.5}}
        ]),
        3,
    );
    let mut sample = |step: f64, pressure| {
        read(
            &mut v,
            &p,
            Performance {
                song: step / 8.,
                pressure,
                ..Default::default()
            },
        )
    };
    let pattern: Vec<_> = (0..8).map(|i| sample(i as f64, 0)).collect();
    assert_eq!(pattern, [1., 0., 0., 1., 0., 0., 1., 0.]);
    assert_eq!(sample(9., 0), 0.);
    assert_eq!(sample(9.25, 127), 0.);
    assert_eq!(sample(10., 127), 1.);
    assert_eq!(sample(10.5, 127), 0.);
    v.tick_at(&p, false, 1., Controls::default(), &Performance::default());
    assert_eq!(v.signals(&p).last().unwrap().1, 0.);
}

#[test]
fn raw_controllers_are_independent_with_midi_defaults() {
    for (source, initial, played) in [
        ("wheel", 0., 1.),
        ("pressure", 0., 35. / 127.),
        ("expression", 1., 60. / 127.),
        ("brightness", 64. / 127., 0.),
        ("bend", 0., -1.),
    ] {
        let (p, mut v) = voice(
            json!([{"id":1,"unit":{"kind":"control","source":source}}]),
            1,
        );
        assert_eq!(read(&mut v, &p, Performance::default()), initial);
        let at = Performance {
            wheel: 127,
            pressure: 35,
            expression: 60,
            brightness: 0,
            bend: -8192,
            ..Default::default()
        };
        assert_eq!(read(&mut v, &p, at), played);
    }
}

#[test]
fn bad_rhythms_fail_even_when_parked_and_fx_rejects_per_voice_inputs() {
    let graph = |unit| {
        serde_json::from_value::<Graph>(json!({"nodes":[
        {"id":1,"unit":{"kind":"osc"}},{"id":2,"unit":unit}
    ],"left":1}))
        .unwrap()
    };
    for (field, unit) in [
        ("cycles", json!({"kind":"phase","cycles":0})),
        ("span", json!({"kind":"phase","span":33})),
        ("offset", json!({"kind":"phase","offset":1.1})),
        (
            "length",
            json!({"kind":"lane","phase":1,"length":9,"values":[1,2,3,4,5,6,7,8]}),
        ),
        (
            "values[7]",
            json!({"kind":"lane","phase":1,"length":3,"values":[1,2,3,4,5,6,7,-49]}),
        ),
        ("width", json!({"kind":"pulse","phase":1,"width":1})),
        ("steps", json!({"kind":"pulse","phase":1,"steps":0})),
        ("hits", json!({"kind":"pulse","phase":1,"steps":5,"hits":6})),
        ("rotate", json!({"kind":"pulse","phase":1,"rotate":8})),
        ("cycle", json!({"kind":"pulse","phase":1,"fill":2})),
    ] {
        let error = graph(unit).validate().unwrap_err().to_string();
        assert!(error.contains(field), "{error}");
    }
    for unit in [
        json!({"kind":"phase"}),
        json!({"kind":"pulse","phase":1}),
        json!({"kind":"lane","phase":1,"values":[1,2,3,4,5,6,7,8]}),
        json!({"kind":"control","source":"pressure"}),
    ] {
        let mut g = graph(unit);
        assert!(g.validate().is_ok());
        g.nodes[0].unit = cadence_grid::Unit::Input {
            channel: Default::default(),
        };
        assert!(g.validate_effect().is_err());
    }
}
