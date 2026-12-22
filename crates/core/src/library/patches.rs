use crate::{Instrument::*, Modulation, Patch, Source, Target, Wave};

pub fn presets() -> Vec<(String, Patch)> {
    [
        ("Linen Tines", linen_tines()),
        ("Pocket Kit", pocket_kit()),
        ("Heel Click", heel_click()),
        ("Sugar Reed", sugar_reed()),
        ("Apricot Vox", apricot_vox()),
        ("Silk Wire", silk_wire()),
        ("Half Light", half_light()),
        ("Wind Chime", wind_chime()),
        ("Cellar Sub", cellar_sub()),
        ("Brass Section", brass_section()),
        ("Sea Spray", sea_spray()),
    ].into_iter().map(|(name, patch)| (name.into(), patch)).collect()
}

pub(super) fn sea_spray() -> Patch {
    Patch {
        wave_a: Wave::Noise,
        wave_b: Wave::Noise,
        fm: 0.,
        resonance: 0.28,
        motion: 0.23,
        lfo_rate: 0.27,
        mods: vec![
            routing(Source::Lfo, Target::Pan, 0.56),
            routing(Source::Envelope, Target::Tone, 0.17),
        ],
        ..voice(Synth, 0.36, 0., [2.95, 0.7, 0.4, 1.4])
    }
}

fn routing(source: Source, target: Target, amount: f32) -> Modulation {
    Modulation { source, target, amount }
}

fn voice(instrument: crate::Instrument, tone: f32, morph: f32, env: [f32; 4]) -> Patch {
    let [attack, decay, sustain, release] = env;
    Patch { instrument, tone, morph, attack, decay, sustain, release, ..Patch::default() }
}

pub(super) fn linen_tines() -> Patch {
    Patch {
        layer: Some(Bell),
        layer_mix: 0.11,
        fm: 0.19,
        motion: 0.09,
        width: 0.63,
        lfo_rate: 3.8,
        mods: vec![
            routing(Source::Velocity, Target::Morph, 0.33),
            routing(Source::Lfo, Target::Pan, 0.12),
        ],
        ..voice(Keys, 0.58, 0.24, [0.003, 0.58, 0.26, 0.28])
    }
}

pub(super) fn pocket_kit() -> Patch {
    Patch {
        width: 0.52,
        motion: 0.32,
        ..voice(Kit, 0.66, 0.24, [0., 0.16, 0., 0.05])
    }
}

pub(super) fn heel_click() -> Patch {
    Patch {
        layer: Some(Sub),
        layer_mix: 0.36,
        width: 0.,
        detune: 2.,
        motion: 0.,
        fm: 0.035,
        resonance: 0.22,
        mods: vec![
            routing(Source::Envelope, Target::Tone, 0.37),
            routing(Source::Velocity, Target::Morph, 0.26),
        ],
        ..voice(Bass, 0.31, 0.29, [0.002, 0.13, 0.62, 0.055])
    }
}

pub(super) fn sugar_reed() -> Patch {
    Patch {
        layer: Some(Pluck),
        layer_mix: 0.32,
        layer_semitones: 12,
        wave_a: Wave::Triangle,
        wave_b: Wave::Pulse,
        detune: 5.,
        fm: 0.055,
        resonance: 0.17,
        motion: 0.11,
        width: 0.38,
        lfo_rate: 5.6,
        mods: vec![
            routing(Source::Envelope, Target::Tone, 0.27),
            routing(Source::Velocity, Target::Morph, 0.25),
        ],
        ..voice(Lead, 0.51, 0.32, [0.008, 0.21, 0.51, 0.115])
    }
}

pub(super) fn apricot_vox() -> Patch {
    Patch {
        sample: Some(super::vox::vowel()),
        width: 0.85,
        motion: 0.,
        resonance: 0.,
        mods: vec![routing(Source::Random, Target::Pan, 0.16)],
        ..voice(Sampler, 0.92, 0.1, [0.001, 0.56, 0.88, 0.085])
    }
}

pub(super) fn silk_wire() -> Patch {
    Patch {
        wave_a: Wave::Triangle,
        wave_b: Wave::Sine,
        interval: 12,
        detune: 2.,
        fm: 0.15,
        width: 0.36,
        motion: 0.1,
        mods: vec![routing(Source::Envelope, Target::Tone, 0.38)],
        ..voice(Pluck, 0.51, 0.42, [0.001, 0.22, 0.03, 0.14])
    }
}

pub(super) fn half_light() -> Patch {
    Patch {
        layer: Some(Keys),
        layer_mix: 0.18,
        layer_semitones: 12,
        wave_a: Wave::Saw,
        wave_b: Wave::Sine,
        detune: 14.,
        fm: 0.03,
        width: 0.89,
        motion: 0.41,
        lfo_rate: 0.21,
        mods: vec![
            routing(Source::Lfo, Target::Tone, 0.25),
            routing(Source::Random, Target::Pan, 0.39),
        ],
        ..voice(Pad, 0.46, 0.32, [0.33, 1.8, 0.73, 1.15])
    }
}

pub(super) fn wind_chime() -> Patch {
    Patch {
        layer: Some(Bell),
        layer_mix: 0.17,
        layer_semitones: 19,
        width: 0.66,
        motion: 0.24,
        fm: 0.29,
        mods: vec![routing(Source::Random, Target::Pan, 0.68)],
        ..voice(Bell, 0.67, 0.24, [0.002, 1.2, 0.04, 0.93])
    }
}

pub(super) fn cellar_sub() -> Patch {
    Patch {
        detune: 0.,
        width: 0.,
        motion: 0.,
        fm: 0.,
        mods: vec![routing(Source::Velocity, Target::Tone, 0.27)],
        ..voice(Sub, 0.36, 0.25, [0.008, 0.44, 0.76, 0.10])
    }
}

pub(super) fn brass_section() -> Patch {
    Patch {
        layer: Some(Lead),
        layer_mix: 0.21,
        layer_semitones: -12,
        wave_a: Wave::Saw,
        wave_b: Wave::Pulse,
        detune: 12.,
        width: 0.58,
        motion: 0.24,
        fm: 0.,
        resonance: 0.16,
        mods: vec![
            routing(Source::Envelope, Target::Tone, 0.58),
            routing(Source::Velocity, Target::Morph, 0.44),
        ],
        ..voice(Synth, 0.27, 0.22, [0.029, 0.24, 0.55, 0.13])
    }
}
