use crate::Sample;
use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

pub(super) fn vowel() -> Arc<Sample> {
    static VOICE: OnceLock<Arc<Sample>> = OnceLock::new();
    VOICE
        .get_or_init(|| {
            let sample_rate = 16000;
            let length = 9600;
            let mut frames = Vec::with_capacity(length);
            let mut phase = [0.0, 0.0];
            let mut peak = 0.0_f32;
            for i in 0..length {
                let t = i as f32 / sample_rate as f32;
                let open = (1.0 - (-43.0 * t).exp()) / (1.0 + ((t - 0.26) * 26.0).exp());
                let formants = [
                    (380. + 400. * open, 122., 0.70),
                    (900. + 420. * open, 165., 0.42),
                    (2620. + 285. * open, 190., 0.15),
                    (3910., 260., 0.05),
                ];
                let env = (1.0 - (-150.0 * t).exp()) * (1.0 - t / 0.6).powf(0.84);
                let bend = -0.095 * (-80.0 * t).exp() + 0.0045 * (TAU * 5.4 * t).sin();
                let mut frame = [0.; 2];
                for channel in 0..2 {
                    let f = 261.62555 * (1. + bend + (channel as f32 - 0.5) * 0.001);
                    phase[channel] += TAU * f / sample_rate as f32;
                    for h in 1..=19 {
                        let k = h as f32;
                        let mut gain = 0.56 / (k * k);
                        for (center, width, level) in formants {
                            let distance = (k * f - center) / width;
                            gain += level / (1. + distance * distance);
                        }
                        frame[channel] += env * gain * (phase[channel] * k + 0.17 * k * k).sin();
                    }
                    peak = peak.max(frame[channel].abs());
                }
                frames.push(frame);
            }
            for frame in &mut frames {
                *frame = frame.map(|x| x * (0.89 / peak));
            }
            Arc::new(Sample {
                disk: None,
                name: "Apricot vowel".into(),
                sample_rate,
                frames,
            })
        })
        .clone()
}
