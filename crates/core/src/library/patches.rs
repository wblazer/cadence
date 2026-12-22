use super::circuits;
use crate::{Instrument::*, Modulation, Patch, Source, Target, Wave};
use std::sync::Arc;

pub fn presets() -> Vec<(String, Patch)> {
    [
        ("Linen Tines", linen_tines()),
        ("Felt Piano", felt_piano()),
        ("Swell Organ", swell_organ()),
        ("Bent Tines", bent_tines()),
        ("Glass Mallets", glass_mallets()),
        ("Pocket Kit", pocket_kit()),
        ("Tack Box", tack_box()),
        ("Velvet Kit", velvet_kit()),
        ("Alley Kit", alley_kit()),
        ("Heel Click", heel_click()),
        ("Cellar Sub", cellar_sub()),
        ("Flatwound", flatwound()),
        ("Wax Bass", wax_bass()),
        ("Knock 808", knock()),
        ("Pylon", pylon()),
        ("Sugar Reed", sugar_reed()),
        ("Brass Section", brass_section()),
        ("Bamboo Flute", bamboo_flute()),
        ("Ribbon Lead", ribbon_lead()),
        ("Pinball", pinball()),
        ("Ferry Horn", ferry_horn()),
        ("Apricot Vox", apricot_vox()),
        ("Silk Wire", silk_wire()),
        ("Nylon Study", nylon_study()),
        ("Cork Marimba", cork_marimba()),
        ("Music Box", music_box()),
        ("Wind Chime", wind_chime()),
        ("Half Light", half_light()),
        ("Bowed Linen", bowed_linen()),
        ("Paper Choir", paper_choir()),
        ("Ripple Chord", ripple_chord()),
        ("Clock Moth", clock_moth()),
        ("Bare Wire", bare_wire()),
        ("Broken Radio", broken_radio()),
        ("Sub Drop", sub_drop()),
        ("Long Fuse", long_fuse()),
        ("Sea Spray", sea_spray()),
    ]
    .into_iter()
    .map(|(name, patch)| (name.into(), patch))
    .chain(super::collection::presets())
    .collect()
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
    Modulation {
        source,
        target,
        amount,
    }
}

fn voice(instrument: crate::Instrument, tone: f32, morph: f32, env: [f32; 4]) -> Patch {
    let [attack, decay, sustain, release] = env;
    Patch {
        instrument,
        tone,
        morph,
        attack,
        decay,
        sustain,
        release,
        ..Patch::default()
    }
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
            routing(Source::Lfo, Target::Pan, 0.20),
            routing(Source::Random, Target::Pan, 0.21),
        ],
        ..voice(Keys, 0.58, 0.24, [0.003, 0.58, 0.26, 0.28])
    }
}

pub(super) fn pocket_kit() -> Patch {
    Patch {
        width: 0.52,
        motion: 0.32,
        ..voice(Kit, 0.62, 0.17, [0., 0.16, 0., 0.05])
    }
}

pub(super) fn tack_box() -> Patch {
    Patch {
        width: 0.66,
        motion: 0.45,
        mods: vec![
            routing(Source::Random, Target::Pan, 0.54),
            routing(Source::Velocity, Target::Tone, 0.22),
        ],
        ..voice(Kit, 0.55, 0.41, [0., 0.16, 0., 0.05])
    }
}

pub(super) fn heel_click() -> Patch {
    Patch {
        layer: Some(Sub),
        layer_mix: 0.17,
        width: 0.,
        detune: 2.,
        motion: 0.,
        fm: 0.035,
        resonance: 0.22,
        mods: vec![
            routing(Source::Envelope, Target::Tone, 0.37),
            routing(Source::Velocity, Target::Morph, 0.26),
        ],
        ..voice(Bass, 0.33, 0.39, [0.021, 0.15, 0.68, 0.068])
    }
}

pub(super) fn sugar_reed() -> Patch {
    Patch {
        layer: Some(Pluck),
        layer_mix: 0.22,
        layer_semitones: 12,
        wave_a: Wave::Triangle,
        wave_b: Wave::Pulse,
        detune: 5.,
        fm: 0.055,
        resonance: 0.17,
        motion: 0.11,
        width: 0.51,
        lfo_rate: 5.6,
        mods: vec![
            routing(Source::Envelope, Target::Tone, 0.27),
            routing(Source::Velocity, Target::Morph, 0.25),
        ],
        ..voice(Lead, 0.48, 0.26, [0.008, 0.21, 0.62, 0.15])
    }
}

pub(super) fn apricot_vox() -> Patch {
    Patch {
        sample: Some(super::vox::vowel()),
        width: 0.53,
        motion: 0.,
        resonance: 0.,
        mods: vec![routing(Source::Random, Target::Pan, 0.27)],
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
        layer_mix: 0.26,
        layer_semitones: 12,
        wave_a: Wave::Saw,
        wave_b: Wave::Sine,
        detune: 14.,
        fm: 0.03,
        width: 0.34,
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

pub(super) fn felt_piano() -> Patch {
    Patch {
        layer: Some(Pluck),
        layer_mix: 0.21,
        width: 0.34,
        motion: 0.,
        fm: 0.045,
        mods: vec![
            routing(Source::Velocity, Target::Tone, 0.43),
            routing(Source::Key, Target::Pan, 0.74),
            routing(Source::Random, Target::Tune, 0.002),
        ],
        ..voice(Keys, 0.12, 0.08, [0.008, 2.1, 0.19, 0.73])
    }
}

fn swell_organ() -> Patch {
    Patch {
        wave_a: Wave::Sine,
        wave_b: Wave::Sine,
        interval: 19,
        detune: 0.,
        layer: Some(Synth),
        layer_semitones: 12,
        layer_mix: 0.25,
        fm: 0.,
        motion: 0.19,
        lfo_rate: 5.8,
        mods: vec![
            routing(Source::Lfo, Target::Pan, 0.49),
            routing(Source::Lfo, Target::Amplitude, 0.14),
        ],
        ..voice(Synth, 0.65, 0.22, [0.028, 0.11, 0.88, 0.19])
    }
}

fn bent_tines() -> Patch {
    Patch {
        layer: Some(Keys),
        layer_semitones: -12,
        layer_mix: 0.18,
        fm: 0.33,
        motion: 0.38,
        lfo_rate: 0.46,
        mods: vec![
            routing(Source::Lfo, Target::Tune, 0.009),
            routing(Source::Velocity, Target::Morph, 0.52),
            routing(Source::Random, Target::Pan, 0.24),
        ],
        ..voice(Keys, 0.49, 0.16, [0.003, 0.75, 0.43, 0.44])
    }
}

pub(super) fn glass_mallets() -> Patch {
    Patch {
        graph: Some(Arc::new(cadence_grid::Graph::default())),
        layer: Some(Pluck),
        layer_semitones: 12,
        layer_mix: 0.14,
        width: 0.55,
        mods: vec![
            routing(Source::Velocity, Target::Morph, 0.53),
            routing(Source::Key, Target::Pan, 0.6),
        ],
        ..voice(Synth, 0.68, 0.08, [0.003, 1.32, 0.035, 0.76])
    }
}

pub(super) fn velvet_kit() -> Patch {
    Patch {
        width: 0.42,
        motion: 0.14,
        mods: vec![routing(Source::Velocity, Target::Tone, 0.18)],
        ..voice(Kit, 0.23, 0.64, [0., 0.2, 0., 0.12])
    }
}

pub(super) fn alley_kit() -> Patch {
    Patch {
        layer: Some(Synth),
        layer_mix: 0.12,
        wave_a: Wave::Triangle,
        wave_b: Wave::Noise,
        fm: 0.12,
        motion: 0.23,
        mods: vec![routing(Source::Envelope, Target::Tune, 0.03)],
        ..voice(Kit, 0.78, 0.09, [0.001, 0.08, 0., 0.035])
    }
}

pub(super) fn flatwound() -> Patch {
    Patch {
        layer: Some(Sub),
        layer_mix: 0.39,
        width: 0.06,
        motion: 0.,
        fm: 0.26,
        mods: vec![
            routing(Source::Velocity, Target::Tone, 0.39),
            routing(Source::Envelope, Target::Tune, 0.0035),
        ],
        ..voice(Pluck, 0.08, 0.14, [0.004, 0.54, 0.57, 0.125])
    }
}

fn wax_bass() -> Patch {
    Patch {
        layer: Some(Synth),
        layer_mix: 0.25,
        wave_a: Wave::Pulse,
        wave_b: Wave::Saw,
        interval: 12,
        detune: -3.,
        resonance: 0.68,
        motion: 0.21,
        fm: 0.07,
        width: 0.08,
        mods: vec![
            routing(Source::Envelope, Target::Tone, 0.66),
            routing(Source::Lfo, Target::Morph, 0.36),
        ],
        ..voice(Bass, 0.03, 0.63, [0.004, 0.28, 0.36, 0.06])
    }
}

pub(super) fn knock() -> Patch {
    Patch {
        graph: Some(circuits::knock()),
        width: 0.,
        motion: 0.,
        mods: vec![routing(Source::Velocity, Target::Tone, 0.27)],
        ..voice(Sub, 0.49, 0.51, [0.001, 1.45, 0.24, 0.32])
    }
}

pub(super) fn pylon() -> Patch {
    Patch {
        graph: Some(circuits::pylon()),
        layer: Some(Sub),
        layer_mix: 0.19,
        width: 0.,
        motion: 0.78,
        fm: 0.,
        resonance: 0.29,
        mods: vec![routing(Source::Envelope, Target::Tone, 0.33)],
        ..voice(Synth, 0.33, 0.39, [0.006, 0.19, 0.71, 0.096])
    }
}

pub(super) fn bamboo_flute() -> Patch {
    Patch {
        graph: Some(circuits::bamboo()),
        motion: 0.07,
        resonance: 0.14,
        mods: vec![
            routing(Source::Velocity, Target::Tone, 0.33),
            routing(Source::Random, Target::Tune, 0.003),
        ],
        ..voice(Synth, 0.36, 0., [0.018, 0.41, 0.66, 0.23])
    }
}

fn ribbon_lead() -> Patch {
    Patch {
        layer: Some(Synth),
        layer_mix: 0.33,
        wave_a: Wave::Saw,
        wave_b: Wave::Saw,
        detune: -16.,
        motion: 0.31,
        lfo_rate: 4.86,
        fm: 0.,
        width: 0.66,
        mods: vec![
            routing(Source::Lfo, Target::Morph, 0.23),
            routing(Source::Velocity, Target::Tone, 0.29),
        ],
        ..voice(Lead, 0.44, 0.69, [0.019, 0.42, 0.72, 0.3])
    }
}

pub(super) fn pinball() -> Patch {
    Patch {
        wave_a: Wave::Pulse,
        wave_b: Wave::Triangle,
        interval: 12,
        detune: 0.,
        fm: 0.,
        motion: 0.81,
        lfo_rate: 5.4,
        mods: vec![routing(Source::Envelope, Target::Morph, -0.42)],
        ..voice(Synth, 0.67, 0.74, [0.001, 0.14, 0.4, 0.035])
    }
}

pub(super) fn ferry_horn() -> Patch {
    Patch {
        layer: Some(Lead),
        layer_semitones: 7,
        layer_mix: 0.27,
        fm: 0.06,
        motion: 0.23,
        lfo_rate: 1.4,
        mods: vec![
            routing(Source::Envelope, Target::Tone, 0.41),
            routing(Source::Lfo, Target::Amplitude, 0.13),
        ],
        ..voice(Lead, 0.11, 0.63, [0.16, 0.55, 0.58, 0.6])
    }
}

pub(super) fn nylon_study() -> Patch {
    Patch {
        layer: Some(Keys),
        layer_mix: 0.22,
        fm: 0.18,
        resonance: 0.1,
        motion: 0.07,
        mods: vec![
            routing(Source::Velocity, Target::Tone, 0.34),
            routing(Source::Key, Target::Pan, 0.45),
            routing(Source::Random, Target::Tune, 0.003),
        ],
        ..voice(Pluck, 0.19, 0.13, [0.002, 0.98, 0.32, 0.34])
    }
}

fn cork_marimba() -> Patch {
    Patch {
        wave_a: Wave::Sine,
        wave_b: Wave::Sine,
        interval: 24,
        detune: 1.,
        fm: 0.23,
        motion: 0.,
        mods: vec![
            routing(Source::Envelope, Target::Morph, 0.16),
            routing(Source::Key, Target::Pan, 0.78),
        ],
        ..voice(Synth, 0.54, 0.04, [0.001, 0.31, 0.008, 0.19])
    }
}

pub(super) fn music_box() -> Patch {
    Patch {
        layer: Some(Keys),
        layer_mix: 0.16,
        layer_semitones: 12,
        fm: 0.08,
        motion: 0.,
        width: 0.43,
        mods: vec![
            routing(Source::Random, Target::Tune, 0.003),
            routing(Source::Key, Target::Pan, 0.66),
        ],
        ..voice(Bell, 0.57, 0.055, [0.003, 2.36, 0.03, 1.4])
    }
}

pub(super) fn bowed_linen() -> Patch {
    Patch {
        layer: Some(Synth),
        layer_mix: 0.28,
        wave_a: Wave::Saw,
        wave_b: Wave::Saw,
        detune: 8.,
        fm: 0.,
        motion: 0.19,
        width: 0.43,
        lfo_rate: 4.9,
        mods: vec![
            routing(Source::Lfo, Target::Tune, 0.005),
            routing(Source::Velocity, Target::Tone, 0.32),
            routing(Source::Random, Target::Pan, 0.27),
        ],
        ..voice(Pad, 0.24, 0.19, [0.176, 1.3, 0.73, 0.76])
    }
}

pub(super) fn paper_choir() -> Patch {
    Patch {
        graph: Some(circuits::choir()),
        layer: Some(Pad),
        layer_mix: 0.21,
        width: 0.72,
        motion: 0.34,
        lfo_rate: 0.2,
        mods: vec![
            routing(Source::Lfo, Target::Morph, 0.19),
            routing(Source::Random, Target::Pan, 0.51),
        ],
        ..voice(Synth, 0.62, 0.48, [0.54, 1.9, 0.78, 1.64])
    }
}

fn ripple_chord() -> Patch {
    Patch {
        layer: Some(Pluck),
        layer_semitones: 7,
        layer_mix: 0.27,
        motion: 0.44,
        width: 0.48,
        lfo_rate: 4.,
        mods: vec![
            routing(Source::Lfo, Target::Amplitude, 0.67),
            routing(Source::Lfo, Target::Tone, 0.31),
            routing(Source::Random, Target::Pan, 0.37),
        ],
        ..voice(Pad, 0.48, 0.72, [0.051, 0.71, 0.68, 1.4])
    }
}

pub(super) fn clock_moth() -> Patch {
    Patch {
        graph: Some(circuits::moth()),
        lfo_rate: 2. / 3.,
        motion: 0.11,
        mods: vec![routing(Source::Lfo, Target::Pan, 0.61)],
        ..voice(Synth, 0.49, 0., [0.002, 0.39, 0.85, 0.18])
    }
}

fn bare_wire() -> Patch {
    Patch {
        wave_a: Wave::Saw,
        wave_b: Wave::Saw,
        detune: -9.,
        fm: 0.,
        motion: 0.,
        width: 0.78,
        resonance: 0.12,
        ..voice(Synth, 0.69, 0.5, [0.006, 0.25, 0.65, 0.24])
    }
}

pub(super) fn broken_radio() -> Patch {
    Patch {
        wave_a: Wave::Sine,
        wave_b: Wave::Noise,
        fm: 0.28,
        motion: 0.91,
        lfo_rate: 7.1,
        resonance: 0.58,
        mods: vec![
            routing(Source::Lfo, Target::Morph, 0.26),
            routing(Source::Random, Target::Pan, 0.63),
            routing(Source::Envelope, Target::Tone, 0.32),
        ],
        ..voice(Synth, 0.29, 0.34, [0.006, 0.27, 0.18, 0.13])
    }
}

fn sub_drop() -> Patch {
    Patch {
        width: 0.,
        fm: 0.,
        motion: 0.,
        mods: vec![routing(Source::Envelope, Target::Tune, 1.)],
        ..voice(Sub, 0.37, 0.28, [0.002, 2.67, 0., 0.37])
    }
}

pub(super) fn long_fuse() -> Patch {
    Patch {
        wave_a: Wave::Saw,
        wave_b: Wave::Noise,
        motion: 0.2,
        fm: 0.,
        resonance: 0.46,
        mods: vec![
            routing(Source::Envelope, Target::Tune, 1.),
            routing(Source::Envelope, Target::Tone, 0.81),
            routing(Source::Envelope, Target::Morph, 0.42),
        ],
        ..voice(Synth, 0.04, 0.25, [3.8, 0.1, 0.89, 0.21])
    }
}
