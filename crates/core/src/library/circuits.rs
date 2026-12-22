use cadence_grid::{
    FilterMode, Graph, Id, Node, NoiseColor, ShapeMode, Source, Unit, Unit::*, Wave,
};
use std::sync::Arc;

fn circuit(name: &str, units: &[Unit]) -> Arc<Graph> {
    Arc::new(Graph {
        name: name.into(),
        nodes: units
            .iter()
            .enumerate()
            .map(|(i, &unit)| Node {
                id: i as Id + 1,
                unit,
            })
            .collect(),
        left: units.len() as Id,
        right: None,
    })
}

fn osc(wave: Wave, detune: f32, pitch: Option<Id>) -> Unit {
    Osc {
        wave,
        ratio: 1.,
        detune,
        pitch,
        phase: None,
        index: 0.,
        width: 0.43,
    }
}

fn blend(a: Id, b: Id, balance: f32) -> Unit {
    Mix {
        a,
        b,
        balance,
        modulation: None,
        depth: 0.,
    }
}

fn band(input: Id, hz: f32, cutoff: Id, octaves: f32) -> Unit {
    Filter {
        input,
        mode: FilterMode::Bandpass,
        hz,
        resonance: 0.82,
        cutoff: Some(cutoff),
        octaves,
    }
}

#[rustfmt::skip]
pub(super) fn knock() -> Arc<Graph> {
    circuit("Knock 808", &[
        Envelope { attack: 0., decay: 0.089, sustain: 0., release: 0.036, gate: None },
        Scale { input: 1, gain: 23., bias: 0. },
        osc(Wave::Sine, 0., Some(2)),
        Shape { input: 3, mode: ShapeMode::Soft, drive: 1.98 },
    ])
}

#[rustfmt::skip]
pub(super) fn bamboo() -> Arc<Graph> {
    circuit("Bamboo Flute", &[
        Lfo { wave: Wave::Sine, hz: 5.35, offset: 0. },
        Envelope { attack: 0.31, decay: 0.48, sustain: 0.69, release: 0.13, gate: None },
        Multiply { a: 1, b: 2 },
        Scale { input: 3, gain: 0.125, bias: 0. },
        Envelope { attack: 0.001, decay: 0.12, sustain: 0., release: 0.2, gate: None },
        Scale { input: 5, gain: -0.78, bias: 0. },
        Add { a: 4, b: 6 },
        Osc { wave: Wave::Sine, ratio: 2., detune: 0., pitch: Some(7), phase: None, index: 0., width: 0.5 },
        Osc { wave: Wave::Sine, ratio: 1., detune: 0., pitch: Some(7), phase: Some(8), index: 0.041, width: 0.5 },
        Noise { color: NoiseColor::White },
        Control { source: Source::Key },
        band(10, 1600., 11, 0.82),
        Mix { a: 9, b: 12, balance: 0.075, modulation: Some(5), depth: 0.53 },
        Shape { input: 13, mode: ShapeMode::Soft, drive: 1.16 },
    ])
}

#[rustfmt::skip]
pub(super) fn pylon() -> Arc<Graph> {
    circuit("Pylon", &[
        osc(Wave::Saw, -12., None),
        osc(Wave::Saw, 12., None),
        blend(1, 2, 0.5),
        Scale { input: 3, gain: -1., bias: 0. },
        Lfo { wave: Wave::Sine, hz: 2.8, offset: 0. },
        Control { source: Source::Motion },
        Multiply { a: 5, b: 6 },
        Filter { input: 4, mode: FilterMode::Lowpass, hz: 570., resonance: 0.65, cutoff: Some(7), octaves: 3.4 },
        Shape { input: 8, mode: ShapeMode::Fold, drive: 2.46 },
        osc(Wave::Sine, 0., None),
        blend(9, 10, 0.42),
        Shape { input: 11, mode: ShapeMode::Soft, drive: 1.68 },
    ])
}

#[rustfmt::skip]
pub(super) fn choir() -> Arc<Graph> {
    circuit("Paper Choir", &[
        osc(Wave::Saw, -5., None),
        osc(Wave::Pulse, 4., None),
        Scale { input: 2, gain: -0.72, bias: 0. },
        blend(1, 3, 0.42),
        Control { source: Source::Morph },
        band(4, 415., 5, 0.91),
        band(4, 960., 5, 0.63),
        band(4, 2550., 5, 0.23),
        blend(6, 7, 0.37),
        blend(9, 8, 0.16),
        Shape { input: 10, mode: ShapeMode::Soft, drive: 1.6 },
    ])
}

#[rustfmt::skip]
pub(super) fn moth() -> Arc<Graph> {
    let hz = 16. / 3.;
    circuit("Clock Moth", &[
        Steps { hz, values: [0., 7., 12., 7., 14., 12., 19., 7.] },
        Slew { input: 1, seconds: 0.001 },
        osc(Wave::Triangle, 0., Some(2)),
        Lfo { wave: Wave::Pulse, hz, offset: 0. },
        Envelope { attack: 0.007, decay: 0.19, sustain: 0.55, release: 0.10, gate: Some(4) },
        Steps { hz, values: [1., 0.46, 0.75, 0.28, 0.79, 0.50, 0.37, 0.55] },
        Multiply { a: 5, b: 6 },
        Multiply { a: 3, b: 7 },
        Shape { input: 8, mode: ShapeMode::Soft, drive: 1.55 },
    ])
}
