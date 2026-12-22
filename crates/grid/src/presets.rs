use crate::{Channel, FilterMode, Graph, Id, Node, NoiseColor, ShapeMode, Source, Unit, Wave};
use Unit::*;
mod rhythm;

fn graph(name: &str, units: &[Unit], left: Id, right: Option<Id>) -> Graph {
    Graph {
        name: name.into(),
        nodes: units
            .iter()
            .enumerate()
            .map(|(i, &unit)| Node {
                id: i as Id + 1,
                unit,
            })
            .collect(),
        left,
        right,
    }
}

pub fn effect_presets() -> Vec<(String, Graph)> {
    let left = Input {
        channel: Channel::Left,
    };
    let right = Input {
        channel: Channel::Right,
    };
    let beat = |beats| Beat {
        wave: Wave::Sine,
        beats,
        offset: 0.,
    };
    let low = |input, hz, cutoff, octaves| Filter {
        input,
        mode: FilterMode::Lowpass,
        hz,
        resonance: 0.54,
        cutoff: Some(cutoff),
        octaves,
    };
    let color = |input| Shape {
        input,
        mode: ShapeMode::Soft,
        drive: 1.9,
    };
    let tide = graph(
        "Moon Tide",
        &[
            left,
            right,
            beat(4.),
            low(1, 1200., 3, 2.2),
            low(2, 1200., 3, -2.2),
        ],
        4,
        Some(5),
    );
    let honey = graph(
        "Hot Wax",
        &[
            left,
            right,
            Mix {
                a: 1,
                b: 2,
                balance: 0.5,
                modulation: None,
                depth: 1.,
            },
            Follower {
                input: 3,
                attack: 0.006,
                release: 0.125,
            },
            low(1, 460., 4, 9.),
            low(2, 460., 4, 9.),
            color(5),
            color(6),
            Scale {
                input: 7,
                gain: 0.68,
                bias: 0.,
            },
            Scale {
                input: 8,
                gain: 0.68,
                bias: 0.,
            },
        ],
        9,
        Some(10),
    );
    let side = graph(
        "Sidewinder",
        &[
            left,
            right,
            beat(2.),
            Scale {
                input: 3,
                gain: 0.58,
                bias: 0.84,
            },
            Scale {
                input: 3,
                gain: -0.58,
                bias: 0.84,
            },
            Multiply { a: 1, b: 4 },
            Multiply { a: 2, b: 5 },
        ],
        6,
        Some(7),
    );
    let through = graph("Straight Through", &[left, right], 1, Some(2));
    [tide, honey, side, through]
        .into_iter()
        .map(|g| (g.name.clone(), g))
        .collect()
}

fn osc(wave: Wave, ratio: f32, detune: f32) -> Unit {
    Osc {
        wave,
        ratio,
        detune,
        pitch: None,
        phase: None,
        index: 0.25,
        width: 0.5,
    }
}

fn envelope(decay: f32, sustain: f32) -> Unit {
    Envelope {
        attack: 0.001,
        decay,
        sustain,
        release: 0.4,
        gate: None,
    }
}

fn carrier(index: f32) -> Unit {
    Osc {
        wave: Wave::Sine,
        ratio: 1.,
        detune: 0.,
        pitch: None,
        phase: Some(6),
        index,
        width: 0.5,
    }
}

impl Default for Graph {
    fn default() -> Self {
        graph(
            "Sea Glass",
            &[
                osc(Wave::Sine, 2.008, 0.),
                envelope(1.18, 0.14),
                Multiply { a: 1, b: 2 },
                Control {
                    source: Source::Morph,
                },
                Scale {
                    input: 4,
                    gain: 0.8,
                    bias: 0.19,
                },
                Multiply { a: 3, b: 5 },
                carrier(0.32),
                carrier(0.52),
            ],
            7,
            Some(8),
        )
    }
}

pub fn presets() -> Vec<(String, Graph)> {
    let latchkey = graph(
        "Latchkey",
        &[
            osc(Wave::Triangle, 1., -3.),
            osc(Wave::Pulse, 2., 4.),
            Lfo {
                wave: Wave::Sine,
                hz: 0.41,
                offset: 0.,
            },
            Mix {
                a: 1,
                b: 2,
                balance: 0.39,
                modulation: Some(3),
                depth: 0.19,
            },
            envelope(0.56, 0.09),
            Filter {
                input: 4,
                mode: FilterMode::Lowpass,
                hz: 980.,
                resonance: 0.58,
                cutoff: Some(5),
                octaves: 2.6,
            },
            Shape {
                input: 6,
                mode: ShapeMode::Soft,
                drive: 1.45,
            },
        ],
        7,
        None,
    );
    let furnace = graph(
        "Furnace",
        &[
            osc(Wave::Triangle, 1., 0.),
            osc(Wave::Saw, 1., 3.),
            Shape {
                input: 1,
                mode: ShapeMode::Fold,
                drive: 2.72,
            },
            Control {
                source: Source::Motion,
            },
            Mix {
                a: 2,
                b: 3,
                balance: 0.21,
                modulation: Some(4),
                depth: 0.75,
            },
            envelope(0.44, 0.08),
            Filter {
                input: 5,
                mode: FilterMode::Lowpass,
                hz: 380.,
                resonance: 0.71,
                cutoff: Some(6),
                octaves: 3.85,
            },
            Mix {
                a: 1,
                b: 7,
                balance: 0.63,
                modulation: None,
                depth: 1.,
            },
            Shape {
                input: 8,
                mode: ShapeMode::Soft,
                drive: 1.62,
            },
        ],
        9,
        None,
    );
    let rain = graph(
        "After Rain",
        &[
            Noise {
                color: NoiseColor::White,
            },
            envelope(0.061, 0.095),
            Multiply { a: 1, b: 2 },
            Resonate {
                input: 3,
                ratio: 1.,
                decay: 2.85,
            },
            Resonate {
                input: 3,
                ratio: 2.019,
                decay: 1.62,
            },
            Resonate {
                input: 3,
                ratio: 3.987,
                decay: 0.82,
            },
            Mix {
                a: 4,
                b: 5,
                balance: 0.32,
                modulation: None,
                depth: 1.,
            },
            Mix {
                a: 4,
                b: 6,
                balance: 0.26,
                modulation: None,
                depth: 1.,
            },
            Scale {
                input: 7,
                gain: 12.,
                bias: 0.,
            },
            Scale {
                input: 8,
                gain: 12.,
                bias: 0.,
            },
        ],
        9,
        Some(10),
    );
    let fireflies = graph(
        "Fireflies",
        &[
            Steps {
                hz: 6.,
                values: [0., 12., 7., 19., 12., 7., 14., 7.],
            },
            Slew {
                input: 1,
                seconds: 0.002,
            },
            Osc {
                wave: Wave::Triangle,
                ratio: 1.,
                detune: 0.,
                pitch: Some(2),
                phase: None,
                index: 0.25,
                width: 0.5,
            },
            Lfo {
                wave: Wave::Pulse,
                hz: 6.,
                offset: 0.,
            },
            Envelope {
                attack: 0.006,
                decay: 0.23,
                sustain: 0.3,
                release: 0.17,
                gate: Some(4),
            },
            Multiply { a: 3, b: 5 },
            Shape {
                input: 6,
                mode: ShapeMode::Soft,
                drive: 2.1,
            },
        ],
        7,
        None,
    );
    [Graph::default(), latchkey, furnace, rain, fireflies]
        .into_iter()
        .chain(rhythm::devices())
        .map(|g| (g.name.clone(), g))
        .collect()
}
