use super::*;

pub(super) fn stars(mut b: Board) -> Patch {
    let center = b.osc(Triangle, 1.);
    let rise = b.env(1.84, 1.17, 0.69);
    let distance = b.control(Control::Morph);
    let halo = b.mul(distance, rise);
    let wings = [(2.997, 0.21), (3.003, 0.68)].map(|(ratio, phase)| {
        let glint = b.osc(Sine, ratio);
        let tide = b.lfo(0.34, phase);
        let light = b.scale(tide, 0.42, 0.56);
        let sky = b.mul(halo, light);
        b.fade(center, glint, 0.096, sky, 0.68)
    });
    b.0.right = Some(wings[1]);
    Patch {
        layer: Some(Pad),
        layer_mix: 0.18,
        width: 0.92,
        lfo_rate: 0.16,
        mods: vec![
            route(Source::Lfo, Target::Pan, 0.26),
            route(Source::Velocity, Target::Tone, 0.31),
        ],
        ..b.voice(wings[0], Pad, [0.36, 0.72, 0.51], [0.22, 1.82, 0.77, 1.77])
    }
}

pub(super) fn bow(mut b: Board) -> Patch {
    let resin = b.add(Unit::Noise { color: Pink });
    let rasp = b.filter(resin, Bandpass, 2200., 0.64, None, 0.);
    let rosin = b.control(Control::Morph);
    let strike = b.env(0.053, 0.48, 0.);
    let pull = b.sum(strike, rosin);
    let friction = b.mul(rasp, pull);
    let drift = b.vibrato(5.72, 0.68, 0.31);
    let hair = b.scale(friction, 1.9, 0.);
    let pitch = b.sum(drift, hair);
    let string = b.bend(Saw, 1., pitch);
    let bridge = b.filter(string, Bandpass, 498., 0.75, Some(rosin), 0.84);
    let boxwood = b.mix(string, bridge, 0.29);
    let wood = b.fade(boxwood, friction, 0.058, rosin, 0.23);
    let out = b.shape(wood, Soft, 1.35);
    Patch {
        mods: vec![
            route(Source::Random, Target::Pan, 0.41),
            route(Source::Velocity, Target::Morph, 0.49),
            route(Source::Velocity, Target::Tone, 0.31),
        ],
        ..b.voice(out, Pad, [0.24, 0.071, 0.51], [0.087, 0.62, 0.81, 0.51])
    }
}

pub(super) fn rewind(mut b: Board) -> Patch {
    let loop_head = b.add(Unit::Lfo {
        wave: Saw,
        hz: 0.75,
        offset: 0.67,
    });
    let spool = b.add(Unit::Slew {
        input: loop_head,
        seconds: 0.014,
    });
    let arc = b.scale(spool, 0.5, 0.5);
    let swell = b.mul(arc, arc);
    let blend = b.control(Control::Morph);
    let drag = b.mul(swell, blend);
    let wheel = b.scale(drag, -0.22, 0.041);
    let chime = b.bend(Sine, 4.013, wheel);
    let overtones = b.mul(chime, drag);
    let pad = b.pm(1., Some(wheel), overtones, 0.26);
    let depth = b.control(Control::Motion);
    let envelope = b.scale(swell, 1., -1.);
    let ebb = b.mul(depth, envelope);
    let level = b.scale(ebb, 0.82, 0.85);
    let out = b.mul(pad, level);
    Patch {
        lfo_rate: 0.375,
        mods: vec![
            route(Source::Velocity, Target::Tone, 0.28),
            route(Source::Lfo, Target::Pan, 0.45),
        ],
        ..b.voice(out, Pad, [0.42, 0.57, 0.68], [0.082, 0.83, 0.81, 1.19])
    }
}

pub(super) fn hall(mut b: Board) -> Patch {
    let fog = b.add(Unit::Noise { color: White });
    let vapor = b.add(Unit::Resonate {
        input: fog,
        ratio: 2.002,
        decay: 1.71,
    });
    let glow = b.add(Unit::Resonate {
        input: fog,
        ratio: 4.011,
        decay: 0.73,
    });
    let color = b.control(Control::Morph);
    let haze = b.fade(vapor, glow, 0.07, color, 0.85);
    let fundamental = b.osc(Sine, 1.);
    let mixed = b.mix(fundamental, haze, 0.52);
    let out = b.shape(mixed, Soft, 1.72);
    Patch {
        fx_graph: effect("Vent Glass", |e, [l, r]| {
            let view = e.add(Unit::Beat {
                wave: Sine,
                beats: 13.,
                offset: 0.35,
            });
            let cross = e.control(Control::Motion);
            let drift = e.mul(view, cross);
            [(l, 1.), (r, -1.)].map(|(x, side)| {
                let low = e.filter(x, Notch, 472., 0.47, Some(drift), side * 2.3);
                e.filter(low, Bandpass, 1160., 0.65, Some(drift), side * -1.4)
            })
        }),
        fx_wet: 0.42,
        mods: vec![route(Source::Velocity, Target::Morph, 0.42)],
        ..b.voice(out, Pad, [0.58, 0.24, 0.69], [0.26, 2.1, 0.83, 2.31])
    }
}

pub(super) fn bowl(mut b: Board) -> Patch {
    let rim = b.osc(Sine, 1.);
    let shadow = b.osc(Sine, 1.0039);
    let spin = b.mix(rim, shadow, 0.26);
    let bronze = b.osc(Sine, 2.715);
    let knuckle = b.osc(Sine, 4.267);
    let hardness = b.control(Control::Morph);
    let impact = b.fade(bronze, knuckle, 0., hardness, 0.93);
    let decay = b.env(0.003, 1.04, 0.076);
    let out = b.fade(spin, impact, 0.071, decay, 0.47);
    Patch {
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.5),
            route(Source::Lfo, Target::Pan, 0.22),
        ],
        lfo_rate: 0.46,
        ..b.voice(out, Bell, [0.63, 0.12, 0.17], [0.003, 3.2, 0.081, 1.47])
    }
}

pub(super) fn gourd(mut b: Board) -> Patch {
    let palm = b.control(Control::Morph);
    let punch = b.env(0., 0.13, 0.);
    let seal = b.mul(punch, palm);
    let bend = b.scale(seal, 14., 0.);
    let shell = b.bend(Sine, 1., bend);
    let rim = b.bend(Sine, 1.56, bend);
    let wood = b.fade(shell, rim, 0.07, palm, 0.31);
    let finger = b.add(Unit::Noise { color: White });
    let grit = b.filter(finger, Bandpass, 1634., 0.74, None, 0.);
    let stroke = b.fade(wood, grit, 0., seal, 0.92);
    let out = b.shape(stroke, Soft, 1.49);
    Patch {
        resonance: 0.24,
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.51),
            route(Source::Random, Target::Pan, 0.27),
        ],
        ..b.voice(out, Pluck, [0.57, 0.14, 0.14], [0.0013, 0.59, 0., 0.21])
    }
}

pub(super) fn seeds(mut b: Board) -> Patch {
    let grain = b.add(Unit::Noise { color: White });
    let key = b.control(Control::Key);
    let sand = b.filter(grain, Bandpass, 3390., 0.6, Some(key), 0.52);
    let stick = b.osc(Triangle, 1.);
    let texture = b.control(Control::Morph);
    let shell = b.fade(stick, sand, 0.36, texture, 0.58);
    let clock = b.add(Unit::Steps {
        hz: 16.,
        values: [1., 0., 0., 0.54, 0., 0.8, 0., 0.],
    });
    let fall = b.add(Unit::Envelope {
        attack: 0.004,
        decay: 0.28,
        sustain: 0.24,
        release: 0.102,
        gate: Some(clock),
    });
    let weight = b.add(Unit::Hold {
        input: clock,
        clock,
    });
    let accent = b.mul(weight, fall);
    let loud = b.shape(shell, Soft, 2.74);
    let out = b.mul(loud, accent);
    Patch {
        mods: vec![
            route(Source::Random, Target::Pan, 0.54),
            route(Source::Velocity, Target::Tone, 0.4),
        ],
        ..b.voice(out, Bell, [0.48, 0.48, 0.29], [0.001, 0.71, 0.73, 0.14])
    }
}

pub(super) fn pool(mut b: Board) -> Patch {
    let rain = b.add(Unit::Noise { color: White });
    let ripple = b.lfo(4.25, 0.1);
    let drop = b.add(Unit::Hold {
        input: rain,
        clock: ripple,
    });
    let size = b.scale(drop, 0.32, 0.68);
    let pulse = b.add(Unit::Envelope {
        attack: 0.0016,
        decay: 0.34,
        sustain: 0.,
        release: 0.16,
        gate: Some(ripple),
    });
    let blip = b.mul(size, pulse);
    let sweep = b.mul(blip, pulse);
    let pitch = b.scale(sweep, -8., 12.);
    let pearl = b.bend(Sine, 1., pitch);
    let root = b.osc(Sine, 1.);
    let water = b.control(Control::Morph);
    let foam = b.mul(blip, water);
    let out = b.fade(root, pearl, 0., foam, 1.37);
    Patch {
        lfo_rate: 2.125,
        mods: vec![
            route(Source::Velocity, Target::Morph, 0.29),
            route(Source::Lfo, Target::Pan, 0.51),
        ],
        ..b.voice(out, Synth, [0.58, 0.51, 0.28], [0.006, 0.49, 0.59, 0.63])
    }
}

pub(super) fn relay(mut b: Board) -> Patch {
    let speed = b.control(Control::Motion);
    let divider = b.scale(speed, 24., -36.);
    let clock = b.bend(Sine, 0.0625, divider);
    let reverse = b.scale(clock, -1., 0.);
    let strike = |b: &mut Board, gate| {
        b.add(Unit::Envelope {
            attack: 0.003,
            decay: 0.31,
            sustain: 0.16,
            release: 0.08,
            gate: Some(gate),
        })
    };
    let first = strike(&mut b, clock);
    let second = strike(&mut b, reverse);
    let root = b.osc(Triangle, 1.);
    let high = b.osc(Sine, 2.);
    let bridge = b.control(Control::Morph);
    let echo = b.fade(root, high, 0.04, bridge, 0.95);
    let call = b.mul(root, first);
    let answer = b.mul(echo, second);
    let [left, right] = [0.27, 0.73].map(|pan| {
        let mix = b.mix(call, answer, pan);
        b.scale(mix, 1.74, 0.)
    });
    b.0.right = Some(right);
    Patch {
        width: 0.85,
        mods: vec![
            route(Source::Velocity, Target::Tone, 0.35),
            route(Source::Key, Target::Amplitude, -0.49),
        ],
        ..b.voice(left, Synth, [0.26, 0.79, 0.5], [0.0015, 0.57, 0.84, 0.26])
    }
}
