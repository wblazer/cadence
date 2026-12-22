use super::*;
use EffectKind::*;

const SR: f32 = 48_000.;

fn response(effect: &Effect, frequency: u32) -> f64 {
    let mut insert = Insert::new(effect, SR, 120.);
    let mut input = 0.;
    let mut output = 0.;
    for n in 0..48_000 {
        let x = 0.08 * sine((n * frequency % 48_000) as f32 / SR);
        let y = insert.process([x; 2], n as f64 / 24000.)[0];
        if n >= 24_000 {
            input += (x as f64).powi(2);
            output += (y as f64).powi(2);
        }
    }
    10. * (output / input).log10()
}

#[test]
fn sweepable_bell_is_flat_at_unity_and_reciprocal_across_q() {
    let mut eq = Effect::new(BellEq);
    let factory = response(&eq, 1920);
    assert!((factory - 2.).abs() < 0.01);
    eq.tone = 5. / 9.;
    eq.amount = 0.5;
    assert!(response(&eq, 960).abs() < 0.0001);
    eq.amount = 0.9;
    let boosted = response(&eq, 960);
    let octave = response(&eq, 480);
    eq.amount = 0.1;
    let cut = response(&eq, 960);
    assert!((boosted - 12.).abs() < 0.01 && (cut + 12.).abs() < 0.01);
    assert!((octave + response(&eq, 480)).abs() < 0.01);
    eq.time = 1.;
    assert!(response(&eq, 480).abs() < 0.2);
    assert!((response(&eq, 960) + 12.).abs() < 0.02);
    println!("Bell: 1920 Hz factory {factory:+.3} dB, 960 Hz sweep {boosted:+.3}/{cut:+.3} dB");
}

#[test]
fn low_cut_reaches_both_slopes_and_preserves_the_passband() {
    let mut hpf = Effect::new(LowCut);
    let corner = response(&hpf, 80);
    let deep = response(&hpf, 20);
    let high = response(&hpf, 1000);
    assert!((corner + 3.01).abs() < 0.02 && high.abs() < 0.01);
    assert!((deep + 48.16).abs() < 0.1);
    hpf.time = 0.;
    let shallow = response(&hpf, 20);
    assert!((shallow + 24.1).abs() < 0.1);
    assert!((response(&hpf, 80) + 3.01).abs() < 0.02);
    println!("LowCut: 20 Hz {shallow:.2}/{deep:.2} dB, 80 Hz {corner:.2} dB, 1 kHz {high:.3} dB");
}

#[test]
fn pump_is_phase_locked_at_different_tempos_and_reacts_to_curve() {
    let mut p = Effect::new(Pump);
    let mut onset = 0.;
    for bpm in [80., 120., 160.] {
        let period = (60. * SR / bpm).round() as usize;
        let mut pump = Insert::new(&p, SR, bpm);
        for n in 0..2 * period {
            let y = pump.process([1.; 2], n as f64 / period as f64);
            assert_eq!(y[0], y[1]);
            assert!((0.21..=1.).contains(&y[0]));
            if n == 0 {
                onset = 20. * y[0].log10();
                assert!((onset + 13.2).abs() < 0.01);
            }
            if n == period {
                assert!(y[0] < 0.25);
            }
            if n == period * 9 / 10 {
                assert!(y[0] > 0.998);
            }
        }
    }
    let mut values = [0.; 2];
    for (i, knob) in [0., 1.].into_iter().enumerate() {
        p.tone = knob;
        values[i] = Insert::new(&p, SR, 120.).process([1.; 2], 0.25)[0];
    }
    assert!(values[1] - values[0] > 0.3);
    p.time = 0.25;
    let half = Insert::new(&p, SR, 120.).process([1.; 2], 0.5)[0];
    assert!((20. * half.log10() - onset).abs() < 0.01);
    println!(
        "Pump: {onset:.2} dB on-beat, quarter-cycle recovery {:.3}→{:.3}",
        values[0], values[1]
    );
}

#[test]
fn auto_pan_is_constant_power_and_starts_in_phase_after_seek() {
    let mut pan = Effect::new(AutoPan);
    pan.amount = 0.8;
    let mut motion = Insert::new(&pan, SR, 120.);
    for n in 0..48000 {
        let beat = n as f64 / 24000.;
        let [l, r] = motion.process([1.; 2], beat);
        assert!((l * l + r * r - 2.).abs() < 0.0002);
        if n == 12000 {
            assert!(r / l > 2.99);
        }
        if n == 36000 {
            assert!(l / r > 2.99);
        }
    }
    motion.reset();
    let [l, r] = motion.process([1.; 2], 101.5);
    assert!(l / r > 2.99);
}

#[test]
fn tape_generates_harmonics_and_rolls_off_top_end() {
    let mut p = Effect::new(Tape);
    p.amount = 0.9;
    p.time = 0.;
    let mut tape = Insert::new(&p, SR, 120.);
    let mut power = [0.; 2];
    let mut dc = 0.;
    for n in 0..48000 {
        let t = (n % 120) as f32 / 120.;
        let x = 0.6 * sine(t);
        let y = tape.process([x; 2], n as f64 / 24000.)[0];
        if n >= 24000 {
            power[0] += y * sine(t * 3.);
            power[1] += y * sine(t * 3. + 0.25);
            dc += y;
        }
    }
    let harmonic = power[0].hypot(power[1]) / 12_000.;
    assert!(harmonic > 0.02 && harmonic < 0.12);
    assert!((dc / 24000.).abs() < 0.0001);
    p.tone = 0.;
    let dark = response(&p, 10000);
    p.tone = 1.;
    let bright = response(&p, 10000);
    assert!(bright - dark > 12.);
    println!(
        "Tape: third harmonic {:.1} dBFS, 10 kHz range {:.1} dB",
        20. * harmonic.log10(),
        bright - dark
    );
}

#[test]
fn phaser_sweeps_stereo_notches() {
    let mut phaser = Insert::new(&Effect::new(Phaser), SR, 120.);
    let mut low = f32::INFINITY;
    let mut high = 0f32;
    let mut side = 0.;
    for block in 0..100 {
        let mut energy = 0.;
        for i in 0..1200 {
            let n = block * 1200 + i;
            let x = 0.3 * sine((n % 120) as f32 / 120.);
            let [l, r] = phaser.process([x; 2], n as f64 / 24000.);
            energy += l * l;
            side += (r - l).abs();
        }
        low = low.min(energy);
        high = high.max(energy);
    }
    let depth = 10. * (high / low).log10();
    println!("Phaser: {depth:.1} dB level swing at 400 Hz");
    assert!(depth > 10.);
    assert!(side / 120000. > 0.02);
}

#[test]
fn new_mix_bus_extremes_and_swaps_are_bounded_at_all_rates() {
    for sr in [8_000., 44_100., 48_000., 96_000., 192_000.] {
        let effects = [LowCut, BellEq, Tape, Pump, AutoPan, Phaser].map(Effect::new);
        let mut rack = Rack::new(&effects, sr, 300.);
        for extreme in [0., 1., 0., 1.] {
            let changes = effects.clone().map(|e| Effect {
                mix: 1.,
                amount: extreme,
                tone: extreme,
                time: extreme,
                ..e
            });
            let mut next = Rack::new(&changes, sr, 300.);
            let stats = allocation_counter::measure(|| {
                assert!(!next.inherit(&mut rack));
                for i in 0..8192 {
                    let x = sine(i as f32 * 0.017);
                    let out = next.process([x, -x], i as f64 * 5. / sr as f64);
                    assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 16.));
                }
                next.reset();
                assert_eq!(next.process(SILENCE, 0.), SILENCE);
            });
            assert_eq!(stats.count_total, 0);
            assert_eq!(stats.count_current, 0);
            rack = next;
        }
    }
}
