use super::*;

pub(super) fn harp(mut b: Board) -> Patch {
    let thumb = b.env(0., 0.00012, 0.);
    let nail = b.scale(thumb, 23., 0.);
    let wire = b.add(Unit::Resonate {
        input: nail,
        ratio: 2.009,
        decay: 0.83,
    });
    let bead = b.add(Unit::Resonate {
        input: nail,
        ratio: 5.18,
        decay: 0.19,
    });
    let contact = b.control(Control::Morph);
    let pick = b.fade(wire, bead, 0.04, contact, 0.84);
    let root = b.pm(1., None, pick, 0.22);
    let string = b.mix(root, pick, 0.29);
    let out = b.shape(string, Soft, 1.31);
    Patch {
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.6),
            route(Source::Random, Target::Pan, 0.24),
        ],
        ..b.voice(out, Pluck, [0.55, 0.12, 0.07], [0.0016, 1.38, 0.047, 0.49])
    }
}

pub(super) fn fret(mut b: Board) -> Patch {
    let slide = b.env(0., 0.067, 0.);
    let snap = b.scale(slide, 0.56, 0.);
    let string = b.bend(Saw, 1., snap);
    let course = b.bend(Saw, 2.007, snap);
    let pair = b.mix(string, course, 0.33);
    let key = b.control(Control::Key);
    let hollow = b.filter(pair, Notch, 814., 0.29, Some(key), 1.);
    let hand = b.control(Control::Morph);
    let pick = b.env(0.001, 0.28, 0.);
    let open = b.sum(hand, pick);
    let mute = b.filter(hollow, Lowpass, 780., 0.5, Some(open), 2.24);
    let out = b.shape(mute, Soft, 2.05);
    Patch {
        fx_graph: effect("Foot Pedal", |e, [l, r]| {
            let mid = e.mix(l, r, 0.5);
            let palm = e.add(Unit::Follower {
                input: mid,
                attack: 0.021,
                release: 0.078,
            });
            let motion = e.control(Control::Motion);
            let sweep = e.mul(palm, motion);
            let wah = e.scale(sweep, 3.4, 0.);
            [(l, 432.), (r, 541.)].map(|(x, hz)| e.filter(x, Bandpass, hz, 0.69, Some(wah), 5.))
        }),
        fx_wet: 0.34,
        mods: vec![route(Source::Velocity, Target::Tone, 0.29)],
        ..b.voice(out, Pluck, [0.39, 0.29, 0.57], [0.0024, 1.12, 0.22, 0.14])
    }
}

pub(super) fn koto(mut b: Board) -> Patch {
    let pressure = b.control(Control::Morph);
    let tug = b.env(0., 0.26, 0.);
    let bend = b.mul(tug, pressure);
    let pitch = b.scale(bend, -2.8, 0.);
    let shimmer = b.vibrato(4.3, 0.32, 0.23);
    let pitch = b.sum(pitch, shimmer);
    let twang = b.bend(Sine, 3.013, pitch);
    let damper = b.env(0., 0.61, 0.076);
    let buzz = b.mul(twang, damper);
    let main = b.pm(1., Some(pitch), buzz, 0.21);
    let octave = b.bend(Triangle, 2.008, pitch);
    let out = b.mix(main, octave, 0.26);
    Patch {
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.42),
            route(Source::Key, Target::Pan, 0.62),
        ],
        ..b.voice(out, Pluck, [0.48, 0.21, 0.4], [0.0015, 1.76, 0.082, 0.32])
    }
}

pub(super) fn clav(mut b: Board) -> Patch {
    let pickup = b.control(Control::Morph);
    let pluck = b.add(Unit::Osc {
        wave: Pulse,
        ratio: 1.,
        width: 0.235,
        detune: 0.,
        pitch: None,
        phase: None,
        index: 0.,
    });
    let string = b.osc(Sine, 1.);
    let edge = b.fade(string, pluck, 0.11, pickup, 0.73);
    let gate = b.control(Control::Gate);
    let lift = b.scale(gate, -1., 0.5);
    let off = b.add(Unit::Envelope {
        attack: 0.001,
        decay: 0.048,
        sustain: 0.,
        release: 0.03,
        gate: Some(lift),
    });
    let hammer = b.env(0., 0.048, 0.);
    let felt = b.sum(hammer, off);
    let hiss = b.add(Unit::Noise { color: Pink });
    let click = b.filter(hiss, Bandpass, 2310., 0.63, None, 0.);
    let bark = b.fade(edge, click, 0., felt, 0.52);
    let out = b.shape(bark, Soft, 1.47);
    Patch {
        resonance: 0.36,
        mods: vec![
            route(Source::Envelope, Target::Tone, 0.31),
            route(Source::Velocity, Target::Morph, 0.47),
        ],
        ..b.voice(out, Keys, [0.22, 0.16, 0.17], [0.001, 0.45, 0.17, 0.116])
    }
}

pub(super) fn reel(mut b: Board) -> Patch {
    let wow = b.lfo(0.65, 0.88);
    let flutter = b.lfo(7.3, 0.);
    let wheel = b.mix(wow, flutter, 0.23);
    let speed = b.control(Control::Motion);
    let drift = b.mul(wheel, speed);
    let pitch = b.scale(drift, 0.25, 0.);
    let wound = b.bend(Sine, 1., pitch);
    let upright = b.bend(Triangle, 1.005, pitch);
    let unison = b.mix(wound, upright, 0.29);
    let bright = b.control(Control::Morph);
    let wire = b.bend(Sine, 3.008, pitch);
    let strike = b.env(0., 0.94, 0.16);
    let clang = b.mul(strike, bright);
    let out = b.fade(unison, wire, 0.068, clang, 0.47);
    Patch {
        layer: Some(Keys),
        layer_mix: 0.22,
        fx_graph: effect("Oxide", |e, pair| {
            let dust = e.add(Unit::Noise { color: Pink });
            let grain = e.add(Unit::Lfo {
                wave: Pulse,
                hz: 83.,
                offset: 0.,
            });
            let specks = e.add(Unit::Hold {
                input: dust,
                clock: grain,
            });
            let flecks = e.add(Unit::Slew {
                input: specks,
                seconds: 0.0008,
            });
            let wear = e.scale(flecks, 0.62, 1.);
            pair.map(|x| {
                let tape = e.mul(x, wear);
                let round = e.filter(tape, Lowpass, 3180., 0.31, None, 0.);
                e.shape(round, Soft, 1.38)
            })
        }),
        fx_wet: 0.51,
        mods: vec![
            route(Source::Key, Target::Pan, 0.73),
            route(Source::Velocity, Target::Morph, 0.29),
        ],
        ..b.voice(out, Keys, [0.45, 0.2, 0.47], [0.007, 2.4, 0.13, 0.69])
    }
}

pub(super) fn pipes(mut b: Board) -> Patch {
    let stops = b.control(Control::Morph);
    let pipe = b.osc(Sine, 1.);
    let principal = b.osc(Sine, 2.002);
    let octave = b.mix(pipe, principal, 0.27);
    let quint = b.osc(Sine, 3.001);
    let chiff = b.env(0., 0.31, 0.);
    let pipework = b.sum(stops, chiff);
    let flute = b.fade(octave, quint, 0.01, pipework, 0.35);
    let out = b.shape(flute, Soft, 1.34);
    Patch {
        fx_graph: effect("Carousel", |e, [l, r]| {
            let fast = e.lfo(6.1, 0.);
            let slow = e.lfo(0.82, 0.);
            let pull = e.control(Control::Motion);
            let rotor = e.fade(slow, fast, 0., pull, 1.);
            [(l, 1.), (r, -1.)].map(|(x, sign)| {
                let horn = e.filter(x, Lowpass, 1600., 0.52, Some(rotor), sign * 1.5);
                let angle = e.scale(rotor, sign * 0.54, 0.93);
                e.mul(horn, angle)
            })
        }),
        fx_wet: 0.62,
        mods: vec![route(Source::Velocity, Target::Tone, 0.28)],
        ..b.voice(out, Keys, [0.33, 0.44, 0.27], [0.011, 0.42, 0.74, 0.13])
    }
}

pub(super) fn reed(mut b: Board) -> Patch {
    let pressure = b.control(Control::Morph);
    let air = b.add(Unit::Noise { color: Pink });
    let breath = b.filter(air, Bandpass, 1900., 0.72, None, 0.);
    let vibrato = b.vibrato(5.13, 0.43, 0.28);
    let reed = b.bend(Pulse, 1., vibrato);
    let edge = b.bend(Saw, 1., vibrato);
    let edge = b.scale(edge, -1., 0.);
    let buzz = b.fade(reed, edge, 0.17, pressure, 0.7);
    let rasp = b.filter(buzz, Bandpass, 1090., 0.77, Some(pressure), 0.52);
    let pipe = b.mix(buzz, rasp, 0.46);
    let onset = b.env(0., 0.24, 0.);
    let out = b.fade(pipe, breath, 0.078, onset, 0.51);
    Patch {
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.45),
            route(Source::Key, Target::Amplitude, -0.45),
        ],
        ..b.voice(out, Lead, [0.49, 0.18, 0.42], [0.028, 0.24, 0.77, 0.17])
    }
}

pub(super) fn clay(mut b: Board) -> Patch {
    let wind = b.add(Unit::Noise { color: White });
    let key = b.control(Control::Key);
    let neck = b.filter(wind, Bandpass, 788., 0.88, Some(key), 0.91);
    let breath = b.env(0.005, 0.18, 0.);
    let slide = b.scale(breath, -1.44, 0.);
    let wobble = b.vibrato(4.64, 0.24, 0.27);
    let tune = b.sum(wobble, slide);
    let body = b.bend(Sine, 1., tune);
    let edge = b.bend(Sine, 2.002, tune);
    let pressure = b.control(Control::Morph);
    let lip = b.scale(pressure, 1.49, -0.69);
    let whistle = b.fade(body, edge, 0.048, lip, 0.81);
    let out = b.fade(whistle, neck, 0.12, breath, 0.61);
    Patch {
        mods: vec![route(Source::Velocity, Target::Morph, 0.53)],
        ..b.voice(out, Lead, [0.53, 0.12, 0.41], [0.013, 0.46, 0.79, 0.18])
    }
}

pub(super) fn mute(mut b: Board) -> Patch {
    let tongue = b.env(0.016, 0.185, 0.);
    let scoop = b.scale(tongue, 0.76, 0.);
    let flutter = b.vibrato(5.68, 0.29, 0.25);
    let slide = b.sum(flutter, scoop);
    let brass = b.bend(Saw, 1., slide);
    let cup = b.control(Control::Morph);
    let accent = b.scale(tongue, 0.48, 0.);
    let hand = b.sum(cup, accent);
    let wah = b.filter(brass, Bandpass, 664., 0.79, Some(hand), 1.67);
    let mute = b.mix(brass, wah, 0.58);
    let out = b.shape(mute, Soft, 1.81);
    Patch {
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.37),
            route(Source::Envelope, Target::Tone, 0.24),
            route(Source::Key, Target::Amplitude, -0.41),
        ],
        ..b.voice(out, Lead, [0.32, 0.14, 0.31], [0.009, 0.31, 0.69, 0.21])
    }
}
