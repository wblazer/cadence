use super::*;

pub(super) fn slap(mut b: Board) -> Patch {
    let pop = b.control(Control::Morph);
    let slap = b.env(0., 0.073, 0.);
    let pull = b.mul(slap, pop);
    let whip = b.scale(pull, 6., 0.);
    let bridge = b.bend(Sine, 7.019, whip);
    let brightness = b.env(0., 0.54, 0.05);
    let harmonic = b.mul(brightness, bridge);
    let scrape = b.mul(harmonic, pop);
    let string = b.pm(1., Some(whip), scrape, 0.27);
    let fret = b.add(Unit::Noise { color: White });
    let clack = b.filter(fret, Bandpass, 1860., 0.77, None, 0.);
    let pickup = b.fade(string, clack, 0., pull, 0.83);
    let out = b.shape(pickup, Soft, 1.48);
    Patch {
        width: 0.,
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.7),
            route(Source::Envelope, Target::Tone, 0.35),
        ],
        ..b.voice(out, Bass, [0.33, 0.09, 0.08], [0.0014, 0.78, 0.22, 0.095])
    }
}

pub(super) fn acid(mut b: Board) -> Patch {
    let saw = b.osc(Saw, 1.);
    let root = b.osc(Sine, 1.);
    let sub = b.scale(root, -1., 0.);
    let bite = b.control(Control::Morph);
    let slide = b.env(0.007, 0.77, 0.);
    let range = b.scale(bite, 0.92, 0.19);
    let sweep = b.mul(slide, range);
    let key = b.control(Control::Key);
    let track = b.scale(key, 0.71, 0.);
    let accent = b.scale(sweep, 4.2, 0.);
    let cutoff = b.sum(track, accent);
    let peak = b.filter(saw, Lowpass, 403., 0.966, Some(cutoff), 1.);
    let spit = b.shape(peak, Soft, 2.62);
    let out = b.mix(spit, sub, 0.25);
    Patch {
        width: 0.,
        resonance: 0.24,
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.54),
            route(Source::Velocity, Target::Amplitude, -0.11),
        ],
        ..b.voice(out, Bass, [0.59, 0.27, 0.11], [0.002, 0.45, 0.56, 0.084])
    }
}

pub(super) fn rip(mut b: Board) -> Patch {
    let sine = b.osc(Sine, 1.);
    let a = b.osc(Saw, 1.99);
    let c = b.osc(Saw, 2.011);
    let raw = b.mix(a, c, 0.5);
    let shred = b.shape(raw, Fold, 2.38);
    let mouth = b.control(Control::Morph);
    let growl = b.filter(shred, Bandpass, 239., 0.82, Some(mouth), 2.33);
    let hiss = b.filter(shred, Bandpass, 2030., 0.69, Some(mouth), -0.82);
    let teeth = b.mix(growl, hiss, 0.37);
    let body = b.mix(sine, teeth, 0.52);
    let out = b.shape(body, Soft, 2.32);
    Patch {
        width: 0.,
        fx_graph: effect("Ratchet", |e, pair| {
            let beat = e.add(Unit::Beat {
                wave: Triangle,
                beats: 0.5,
                offset: 0.5,
            });
            let pressure = e.control(Control::Motion);
            let tongue = e.scale(beat, 0.47, 0.53);
            pair.map(|x| {
                let bass = e.filter(x, Lowpass, 126., 0.11, None, 0.);
                let chopped = e.fade(bass, x, 0., tongue, 1.);
                e.fade(x, chopped, 0., pressure, 1.)
            })
        }),
        fx_wet: 0.87,
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.27),
            route(Source::Lfo, Target::Morph, 0.31),
        ],
        lfo_rate: 1.3,
        ..b.voice(out, Bass, [0.54, 0.22, 0.49], [0.005, 0.18, 0.81, 0.14])
    }
}

pub(super) fn ice(mut b: Board) -> Patch {
    let root = b.osc(Sine, 1.);
    let frost = b.osc(Triangle, 2.);
    let clock = b.osc(Sine, 7.);
    let stair = b.add(Unit::Hold {
        input: frost,
        clock,
    });
    let steps = b.shape(stair, Soft, 2.36);
    let ice = b.control(Control::Morph);
    let split = b.fade(root, steps, 0.06, ice, 0.59);
    let out = b.shape(split, Soft, 1.81);
    Patch {
        width: 0.,
        mods: vec![
            route(Source::Velocity, Target::Tone, 0.27),
            route(Source::Envelope, Target::Morph, 0.23),
        ],
        ..b.voice(out, Sub, [0.16, 0.33, 0.07], [0.009, 0.69, 0.72, 0.16])
    }
}

pub(super) fn whip(mut b: Board) -> Patch {
    let flare = b.env(0.016, 0.63, 0.09);
    let power = b.control(Control::Morph);
    let splash = b.mul(flare, power);
    let ratio = b.scale(splash, 24., 0.);
    let pitch = b.vibrato(5.9, 0.3, 0.29);
    let sweep = b.sum(ratio, pitch);
    let sync = b.bend(Sine, 2., sweep);
    let cut = b.bend(Pulse, 1., pitch);
    let edge = b.mul(cut, sync);
    let split = b.fade(cut, edge, 0.11, power, 0.61);
    let out = b.shape(split, Soft, 1.38);
    Patch {
        resonance: 0.27,
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.54),
            route(Source::Envelope, Target::Tone, 0.19),
        ],
        ..b.voice(out, Lead, [0.31, 0.29, 0.26], [0.0026, 0.33, 0.68, 0.13])
    }
}

pub(super) fn skate(mut b: Board) -> Patch {
    let steps = b.add(Unit::Steps {
        hz: 12.,
        values: [0., 12., 0., 0., 0., 0., 12., 7.],
    });
    let glide = b.add(Unit::Slew {
        input: steps,
        seconds: 0.004,
    });
    let echo = b.bend(Triangle, 1., glide);
    let chip = b.shape(echo, Crush, 13.1);
    let theme = b.osc(Triangle, 1.);
    let trick = b.control(Control::Morph);
    let duet = b.fade(theme, chip, 0.075, trick, 0.86);
    let out = b.shape(duet, Soft, 1.27);
    Patch {
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.24),
            route(Source::Lfo, Target::Pan, 0.31),
        ],
        lfo_rate: 1.5,
        ..b.voice(out, Lead, [0.62, 0.34, 0.18], [0.0018, 0.21, 0.68, 0.069])
    }
}

pub(super) fn arc(mut b: Board) -> Patch {
    let dive = b.env(0.001, 0.21, 0.);
    let scoop = b.scale(dive, -1.62, 0.);
    let vibrato = b.vibrato(5.37, 0.63, 0.58);
    let bend = b.sum(vibrato, scoop);
    let string = b.bend(Triangle, 1., bend);
    let scream = b.bend(Sine, 2.001, bend);
    let feedback = b.control(Control::Morph);
    let rise = b.env(1.28, 0.18, 1.);
    let room = b.mul(feedback, rise);
    let pull = b.fade(string, scream, 0.094, room, 1.);
    let amp = b.shape(pull, Soft, 2.86);
    let key = b.control(Control::Key);
    let cabinet = b.filter(amp, Highpass, 142., 0.51, Some(key), 0.65);
    let out = b.scale(cabinet, 0.77, 0.);
    Patch {
        fx_graph: effect("Cabinet", |e, [l, r]| {
            [(l, 1450.), (r, 1840.)].map(|(x, hz)| {
                let cone = e.filter(x, Notch, hz, 0.58, None, 0.);
                let air = e.filter(cone, Lowpass, 3500., 0.55, None, 0.);
                e.shape(air, Soft, 1.17)
            })
        }),
        fx_wet: 0.73,
        mods: vec![route(Source::Velocity, Target::Tone, 0.31)],
        ..b.voice(out, Lead, [0.19, 0.62, 0.44], [0.005, 0.52, 0.61, 0.19])
    }
}

pub(super) fn brocade(mut b: Board) -> Patch {
    let bell = b.osc(Sine, 3.995);
    let dye = b.control(Control::Morph);
    let bloom = b.env(0.012, 0.77, 0.27);
    let pressure = b.mul(bloom, dye);
    let spray = b.mul(pressure, bell);
    let glass = b.pm(1., None, spray, 0.36);
    let reed = b.osc(Triangle, 1.003);
    let out = b.mix(glass, reed, 0.3);
    Patch {
        fx_graph: effect("Cross Stitch", |e, [l, r]| {
            let depth = e.control(Control::Motion);
            [(l, 0.75), (r, 1.)].map(|(x, beats)| {
                let pulse = e.add(Unit::Beat {
                    wave: Sine,
                    beats,
                    offset: 0.25,
                });
                let gate = e.scale(pulse, 0.5, -0.5);
                let chop = e.mul(depth, gate);
                let rhythm = e.scale(chop, 0.98, 1.);
                e.mul(x, rhythm)
            })
        }),
        mods: vec![route(Source::Velocity, Target::Morph, 0.46)],
        ..b.voice(out, Keys, [0.56, 0.15, 0.51], [0.009, 0.71, 0.64, 0.29])
    }
}

pub(super) fn flare(mut b: Board) -> Patch {
    let edge = b.control(Control::Morph);
    let detune = b.scale(edge, 0.23, 0.011);
    let flat = b.scale(detune, -1., 0.);
    let center = b.osc(Saw, 1.);
    let cloud = [flat, detune].map(|pitch| {
        let unison = b.bend(Saw, 1., pitch);
        let field = b.mix(center, unison, 0.49);
        b.shape(field, Soft, 1.8)
    });
    b.0.right = Some(cloud[1]);
    Patch {
        width: 0.83,
        resonance: 0.32,
        mods: vec![
            route(Source::Envelope, Target::Tone, 0.27),
            route(Source::Velocity, Target::Tone, 0.23),
        ],
        ..b.voice(
            cloud[0],
            Synth,
            [0.14, 0.42, 0.39],
            [0.043, 0.32, 0.73, 0.36],
        )
    }
}
