use super::*;
use crate::{LaneMode, PhaseSync};

fn clock(sync: PhaseSync, span: u8) -> Unit {
    Phase {
        sync,
        span,
        cycles: 1,
        offset: 0.,
    }
}

fn bank(phase: Id, length: u8, values: [f32; 8]) -> Unit {
    Lane {
        phase,
        length,
        values,
        mode: LaneMode::Hold,
        shift: None,
    }
}

fn string(index: f32, detune: f32) -> Unit {
    Osc {
        wave: Wave::Sine,
        ratio: 1.,
        detune,
        pitch: Some(2),
        phase: Some(11),
        index,
        width: 0.5,
    }
}

pub(super) fn devices() -> [Graph; 2] {
    let starling = graph(
        "Starling",
        &[
            clock(PhaseSync::Song, 2),
            bank(1, 8, [0., 12., 7., 15., 19., 7., 14., 10.]),
            Control {
                source: Source::Wheel,
            },
            Pulse {
                phase: 1,
                fill: Some(3),
                steps: 8,
                hits: 5,
                rotate: 0,
                width: 0.56,
            },
            Envelope {
                attack: 0.0025,
                decay: 0.22,
                sustain: 0.29,
                release: 0.12,
                gate: Some(4),
            },
            clock(PhaseSync::Bar, 1),
            bank(6, 5, [1., 0.58, 0.86, 0.52, 0.73, 0.64, 0.81, 0.6]),
            Hold { input: 7, clock: 4 },
            Multiply { a: 5, b: 8 },
            Osc {
                wave: Wave::Sine,
                ratio: 2.006,
                detune: 0.,
                pitch: Some(2),
                phase: None,
                index: 0.25,
                width: 0.5,
            },
            Multiply { a: 10, b: 9 },
            string(0.20, -2.1),
            string(0.34, 2.1),
            Multiply { a: 12, b: 9 },
            Multiply { a: 13, b: 9 },
        ],
        14,
        Some(15),
    );
    let undertow = graph(
        "Undertow",
        &[
            clock(PhaseSync::Note, 2),
            Lane {
                phase: 1,
                length: 6,
                values: [0., 12., 7., 10., 3., 7., 12., -5.],
                mode: LaneMode::Hold,
                shift: Some(3),
            },
            Control {
                source: Source::Wheel,
            },
            Control {
                source: Source::Pressure,
            },
            Pulse {
                phase: 1,
                fill: Some(4),
                steps: 6,
                hits: 4,
                rotate: 0,
                width: 0.68,
            },
            Envelope {
                attack: 0.003,
                decay: 0.34,
                sustain: 0.41,
                release: 0.15,
                gate: Some(5),
            },
            Osc {
                wave: Wave::Triangle,
                ratio: 0.5,
                detune: 0.,
                pitch: Some(2),
                phase: None,
                index: 0.25,
                width: 0.5,
            },
            Osc {
                wave: Wave::Pulse,
                ratio: 1.,
                detune: 4.,
                pitch: Some(2),
                phase: None,
                index: 0.25,
                width: 0.23,
            },
            Mix {
                a: 7,
                b: 8,
                balance: 0.25,
                modulation: Some(4),
                depth: 0.35,
            },
            Filter {
                input: 9,
                mode: FilterMode::Lowpass,
                hz: 280.,
                resonance: 0.53,
                cutoff: Some(6),
                octaves: 3.15,
            },
            Shape {
                input: 10,
                mode: ShapeMode::Soft,
                drive: 2.2,
            },
            Multiply { a: 11, b: 6 },
        ],
        12,
        None,
    );
    [starling, undertow]
}
