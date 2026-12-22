use super::*;
use std::f64::consts::TAU;

fn transform(spec: &Stretch, input: &[Frame], map: impl Fn(f64) -> f64) -> (Vec<Frame>, usize) {
    let mut output = vec![];
    let hits = spec
        .render(
            map,
            |i, dst| {
                dst.copy_from_slice(&input[i..i + dst.len()]);
                Ok(())
            },
            |chunk| {
                output.extend_from_slice(chunk);
                Ok(())
            },
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(output.len(), spec.output);
    (output, hits)
}

fn cents(frames: &[Frame], rate: f64, target: f64) -> f64 {
    let power = |offset: i32| {
        let w = TAU * target * 2f64.powf(offset as f64 / 1200.) / rate;
        let (mut x, mut y) = (0., 0.);
        for (i, f) in frames.iter().enumerate() {
            let (s, c) = (w * i as f64).sin_cos();
            x += s * f[0] as f64;
            y += c * f[0] as f64;
        }
        x * x + y * y
    };
    (-30..=30)
        .map(|n| (n, power(n)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
        .0 as f64
}

#[test]
fn detuned_reed_keeps_stereo_relation_and_requested_pitch() {
    let rate = 48000;
    let input: Vec<_> = (0..rate)
        .map(|i| {
            let t = i as f64 / rate as f64;
            let phase = TAU * 220. * t;
            let x = (phase.sin() + 0.31 * (phase * 3.).sin() + 0.14 * (phase * 4.).sin())
                * (0.32 + 0.13 * (TAU * 5. * t).cos());
            [x as f32, -0.5 * x as f32]
        })
        .collect();
    for (stretch, pitch) in [(1.33, 0.), (1., 7.), (0.78, -12.), (1.06, 2.35)] {
        let spec = Stretch {
            rate,
            input: input.len(),
            output: (rate as f32 * stretch) as usize,
            semitones: pitch,
            drums: false,
        };
        let (frames, _) = transform(&spec, &input, |x| x);
        let error = cents(
            &frames[6000..frames.len() - 6000],
            rate as f64,
            220. * 2f64.powf(pitch as f64 / 12.),
        );
        let null = frames
            .iter()
            .map(|f| (f[0] + 2. * f[1]).abs())
            .fold(0., f32::max);
        let rms = (frames.iter().map(|f| f[0] * f[0]).sum::<f32>() / frames.len() as f32).sqrt();
        eprintln!("stretch {stretch} pitch {pitch}: {error} cents, null {null}, rms {rms}");
        assert!(error.abs() <= 4. && null < 1e-4 && rms > 0.1 && rms < 0.5);
    }
}

#[test]
fn dry_drum_attacks_land_at_warped_positions_without_ghosts() {
    let mut data = vec![[0.; 2]; 44100];
    let hits = [0, 4410, 13230, 22050, 30870, 41895];
    for &i in &hits {
        data[i] = [0.88, 0.44];
        for j in 1..2000 {
            let x = (0.25 * j as f32).sin() * (-0.0027 * j as f32).exp() * 0.35;
            data[i + j] = [x, 0.5 * x];
        }
    }
    let map = |x: f64| (0.75 * x + 0.25 * x * x).clamp(0., 1.);
    let spec = Stretch {
        rate: 44100,
        input: data.len(),
        output: 56003,
        semitones: 0.,
        drums: true,
    };
    let (rendered, count) = transform(&spec, &data, map);
    assert_eq!(count, hits.len());
    let peaks: Vec<_> = rendered
        .iter()
        .enumerate()
        .filter(|(_, f)| f[0] > 0.7)
        .map(|(i, _)| i)
        .collect();
    eprintln!("attacks {peaks:?}");
    assert_eq!(peaks.len(), hits.len());
    for (i, j) in hits.into_iter().zip(peaks) {
        assert!((map(j as f64 / spec.output as f64) * data.len() as f64 - i as f64).abs() < 1.);
        assert!(
            rendered[j.saturating_sub(1200)..j]
                .iter()
                .all(|f| f[0].abs() < 0.04)
        );
        assert_eq!(rendered[j], data[i]);
    }
}

#[test]
fn a_quiet_hat_does_not_mask_a_snare_eighteen_ms_later() {
    let mut data = vec![[0.; 2]; 48000];
    data[9600] = [0.06, 0.09];
    data[10464] = [0.72, 0.5];
    let spec = Stretch {
        rate: 48000,
        input: data.len(),
        output: 36000,
        semitones: 0.,
        drums: true,
    };
    let (frames, hits) = transform(&spec, &data, |x| x);
    assert_eq!(hits, 2);
    assert_eq!(frames[7848], data[10464]);
    assert_eq!(frames.iter().filter(|f| f[0] > 0.5).count(), 1);
}

#[test]
fn silent_short_and_extreme_inputs_are_finite_and_exact() {
    for rate in [8000, 44117, 192000] {
        for drums in [false, true] {
            let spec = Stretch {
                rate,
                input: 137,
                output: 511,
                semitones: 24.,
                drums,
            };
            let (data, _) = transform(&spec, &vec![[0.; 2]; spec.input], |x| x);
            assert!(data.iter().flatten().all(|&f| f == 0.));
            let (data, _) = transform(&spec, &vec![[0.2, -0.1]; spec.input], |x| x);
            assert!(data.iter().flatten().all(|f| f.is_finite()));
        }
    }
}

#[test]
fn rejects_bad_data_and_cancels_before_reading_the_whole_take() {
    let mut spec = Stretch {
        rate: 48000,
        input: 20_000_000,
        output: 20_000_000,
        semitones: 0.,
        drums: false,
    };
    let mut reads = 0;
    let result = spec.render(
        |x| x,
        |_, _| {
            reads += 1;
            Ok(())
        },
        |_| Ok(()),
        |i| {
            ensure!(i < 4000, "cancelled");
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!(reads, 1);
    for pitch in [f32::NAN, 24.1, -24.1] {
        spec.semitones = pitch;
        assert!(
            spec.render(|x| x, |_, _| panic!(), |_| panic!(), |_| Ok(()))
                .is_err()
        );
    }
    spec.semitones = 0.;
    assert!(
        spec.render(
            |x| x,
            |_, f| {
                f[0][0] = f32::NAN;
                Ok(())
            },
            |_| panic!(),
            |_| Ok(())
        )
        .is_err()
    );
}

#[test]
fn separate_instruments_stay_on_their_own_sides() {
    let rate = 44100;
    let input = (0..rate)
        .map(|i| {
            let w = TAU * i as f64 / rate as f64;
            [
                (0.35 * (w * 220.).sin() + 0.09 * (w * 660.).sin()) as f32,
                (0.31 * (w * 523.25).cos() + 0.1 * (w * 1046.5).cos()) as f32,
            ]
        })
        .collect::<Vec<_>>();
    let spec = Stretch {
        rate,
        input: input.len(),
        output: 54321,
        semitones: 4.,
        drums: false,
    };
    let (audio, _) = transform(&spec, &input, |x| x);
    let gain = |ch: usize, f: f64| {
        let mut real = 0.;
        let mut imag = 0.;
        for (i, frame) in audio[4000..50000].iter().enumerate() {
            let w = TAU * f * 2f64.powf(4. / 12.) * i as f64 / rate as f64;
            let (sin, cos) = w.sin_cos();
            real += frame[ch] as f64 * cos;
            imag += frame[ch] as f64 * sin;
        }
        real.hypot(imag)
    };
    for (ch, f) in [(0, 220.), (1, 523.25)] {
        let separation = 20. * (gain(ch, f) / gain(1 - ch, f)).log10();
        eprintln!("{f} Hz channel separation {separation:.2} dB");
        assert!(separation > 35.);
    }
}
