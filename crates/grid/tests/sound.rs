use cadence_grid::{Controls, Graph, MAX_NODES, Node, Program, Unit, VoiceState, presets};
use serde_json::{Value, json};
use std::mem::size_of;

fn program(nodes: Value, left: u16) -> Program {
    let graph = serde_json::from_value(json!({"nodes":nodes,"left":left})).unwrap();
    Program::compile(&graph, 48000.).unwrap()
}

fn controls() -> Controls {
    Controls {
        morph: 0.3,
        motion: 0.15,
        tone: 0.65,
        resonance: 0.12,
        width: 0.35,
    }
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
}

fn render(p: &Program, note: f32, pitch: f32, n: usize) -> Vec<f32> {
    let mut state = VoiceState::new(p, note, 0.8, 123);
    (0..n)
        .map(|_| state.tick(p, true, pitch, controls())[0])
        .collect()
}

#[test]
fn small_copyable_voice_and_shared_program() {
    fn share<T: Send + Sync>() {}
    fn copy<T: Copy>() {}
    share::<Program>();
    share::<VoiceState>();
    copy::<VoiceState>();
    assert!(size_of::<VoiceState>() <= 2048);
    println!("voice state: {} bytes", size_of::<VoiceState>());
}

#[test]
fn probes_expose_live_node_ids_and_raw_cable_values() {
    let p = program(
        json!([
            {"id":41,"unit":{"kind":"constant","value":12}},
            {"id":10,"unit":{"kind":"control","source":"motion"}},
            {"id":7,"unit":{"kind":"multiply","a":41,"b":10}},
            {"id":100,"unit":{"kind":"noise"}}
        ]),
        7,
    );
    let mut voice = VoiceState::new(&p, 60., 0.8, 0);
    for motion in [0.0, 0.2, 1.0, 0.71] {
        voice.tick(
            &p,
            true,
            1.,
            Controls {
                motion,
                ..controls()
            },
        );
        assert_eq!(
            voice.signals(&p).collect::<Vec<_>>(),
            vec![(41, 12.), (10, motion), (7, 12. * motion)]
        );
    }
}

#[test]
fn factory_graphs_sound_on_their_own_and_keep_stereo_promises() {
    for (name, graph) in presets() {
        assert_eq!(name, graph.name);
        let p = Program::compile(&graph, 48000.).unwrap();
        assert_eq!(p.active_nodes(), graph.nodes.len());
        let mut voice = VoiceState::new(&p, 60., 0.8, 123);
        let mut buffer = Vec::new();
        let mut side = Vec::new();
        for _ in 0..48000 {
            let frame = voice.tick(&p, true, 1., controls());
            assert!(frame.iter().all(|x| x.abs() <= 1.));
            buffer.push(frame[0]);
            side.push(frame[1] - frame[0]);
        }
        let level = rms(&buffer);
        let peak = buffer.iter().copied().map(f32::abs).fold(0_f32, f32::max);
        println!(
            "{name}: peak {peak:.3} rms {level:.3} side {:.3}",
            rms(&side)
        );
        assert!((0.025..0.8).contains(&level), "{name}: {level}");
        assert_eq!(rms(&side) > 0.01, graph.right.is_some(), "{name}");
        assert_eq!(buffer, render(&p, 60., 1., 48000));
    }
}

#[test]
fn key_tracking_pitch_ratio_and_cv_are_musical_intervals() {
    let p = program(json!([{"id":1,"unit":{"kind":"osc"}}]), 1);
    let cv = program(
        json!([
            {"id":1,"unit":{"kind":"osc","pitch":2}},
            {"id":2,"unit":{"kind":"constant","value":12}}
        ]),
        1,
    );
    for (prog, note, pitch, hz) in [
        (&p, 69., 1., 440),
        (&p, 57., 1., 220),
        (&p, 69., 1.5, 660),
        (&cv, 69., 1., 880),
    ] {
        let audio = render(prog, note, pitch, 48000);
        let rising = audio.windows(2).filter(|x| x[0] <= 0. && x[1] > 0.).count();
        assert!(rising.abs_diff(hz) <= 1, "{rising} not {hz}");
    }
}

#[test]
fn macros_and_live_wiring_change_the_samples() {
    let g = Graph::default();
    let p = Program::compile(&g, 48000.).unwrap();
    let mut a = VoiceState::new(&p, 62., 0.9, 7);
    let mut b = a;
    let mut difference = 0.;
    for i in 0..4800 {
        let x = a.tick(&p, true, 1., controls());
        let y = b.tick(
            &p,
            true,
            1.,
            Controls {
                morph: if i < 512 { 0.3 } else { 1. },
                ..controls()
            },
        );
        if i < 512 {
            assert_eq!(x, y);
        }
        difference += (x[0] - y[0]).abs();
    }
    assert!(difference > 1000.);
    let mut swapped = g;
    swapped.nodes[5].unit = Unit::Multiply { a: 1, b: 5 };
    let changed = Program::compile(&swapped, 48000.).unwrap();
    assert_ne!(p.fingerprint(), changed.fingerprint());
    assert_ne!(render(&p, 60., 1., 480), render(&changed, 60., 1., 480));
}

#[test]
fn release_retrigger_and_hold_act_on_edges() {
    let p = program(
        json!([
            {"id":1,"unit":{"kind":"osc"}},
            {"id":2,"unit":{"kind":"envelope","attack":0,"decay":0,"sustain":1,"release":0.01}},
            {"id":3,"unit":{"kind":"multiply","a":1,"b":2}}
        ]),
        3,
    );
    let mut v = VoiceState::new(&p, 60., 1., 9);
    let mut section = |gate| {
        let audio: Vec<_> = (0..4800)
            .map(|_| v.tick(&p, gate, 1., controls())[0])
            .collect();
        rms(&audio[2400..])
    };
    assert!(section(true) > 0.5);
    assert!(section(false) < 0.001);
    assert!(section(true) > 0.5);
    let p = program(
        json!([
            {"id":1,"unit":{"kind":"control","source":"gate"}},
            {"id":2,"unit":{"kind":"control","source":"motion"}},
            {"id":3,"unit":{"kind":"hold","input":2,"clock":1}}
        ]),
        3,
    );
    let mut v = VoiceState::new(&p, 60., 1., 9);
    let mut held = |gate, motion| {
        v.tick(
            &p,
            gate,
            1.,
            Controls {
                motion,
                ..controls()
            },
        )[0]
    };
    assert_eq!(held(true, 0.2), 0.2);
    assert!(held(true, 0.7) < 0.21);
    assert!(held(false, 0.9) < 0.21);
    assert!(held(true, 0.7) > 0.69);
}

#[test]
fn filter_bands_and_noise_seeds_are_distinct() {
    let mut levels = Vec::new();
    for mode in ["lowpass", "highpass", "bandpass", "notch"] {
        let p = program(
            json!([
                {"id":1,"unit":{"kind":"osc"}},
                {"id":2,"unit":{"kind":"filter","input":1,"hz":120,"mode":mode}}
            ]),
            2,
        );
        let audio = render(&p, 81., 1., 4800);
        levels.push(rms(&audio[1000..]));
    }
    let [lp, hp, bp, notch] = levels[..] else {
        unreachable!()
    };
    assert!(lp < 0.02 && hp > 0.5 && bp > lp && bp < 0.2 && notch > 0.5);
    for color in ["white", "pink", "brown"] {
        let p = program(json!([{"id":1,"unit":{"kind":"noise","color":color}}]), 1);
        let mut a = VoiceState::new(&p, 60., 1., 0);
        let mut b = VoiceState::new(&p, 60., 1., u32::MAX);
        let mut clone = a;
        let mut difference = 0.;
        for _ in 0..4096 {
            let frame = a.tick(&p, true, 1., controls());
            assert_eq!(frame, clone.tick(&p, true, 1., controls()));
            difference += (frame[0] - b.tick(&p, true, 1., controls())[0]).abs();
        }
        assert!(difference > 1.);
    }
}

#[test]
fn extreme_inputs_and_hot_non_linear_chains_stay_finite() {
    let mut g: Graph = serde_json::from_value(json!({"left":MAX_NODES,"nodes":[
        {"id":1,"unit":{"kind":"control","source":"morph"}},
        {"id":2,"unit":{"kind":"noise","color":"pink"}},
        {"id":3,"unit":{"kind":"filter","input":2,"hz":24000,"cutoff":2,"octaves":10,"resonance":1}},
        {"id":4,"unit":{"kind":"resonate","input":3,"decay":12,"ratio":32}},
        {"id":5,"unit":{"kind":"scale","input":4,"bias":64,"gain":64}},
        {"id":6,"unit":{"kind":"add","a":5,"b":1}},
        {"id":7,"unit":{"kind":"shape","input":6,"mode":"crush","drive":16}},
        {"id":8,"unit":{"kind":"shape","input":7,"mode":"clip","drive":16}}
    ]})).unwrap();
    for id in 9..=MAX_NODES as u16 {
        g.nodes.push(Node {
            id,
            unit: Unit::Multiply { a: id - 1, b: 6 },
        });
    }
    for sr in [8000., 44100., 192000., 384000.] {
        let p = Program::compile(&g, sr).unwrap();
        let mut voice = VoiceState::new(&p, f32::NAN, f32::INFINITY, 0);
        for i in 0..8000 {
            let pitch = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1e20, 1., 1e20][i % 6];
            let frame = voice.tick(
                &p,
                i % 2 == 0,
                pitch,
                Controls {
                    morph: pitch,
                    ..controls()
                },
            );
            assert!(frame.iter().all(|x| x.abs() <= 1.));
        }
    }
}
