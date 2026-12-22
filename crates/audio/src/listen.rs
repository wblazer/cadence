use crate::{
    dsp::*,
    render::{Plan, Renderer},
};
use anyhow::{Result, ensure};
use cadence_core::Project;
use hound::{SampleFormat, WavSpec, WavWriter};
use serde_json::{Value, json};
use std::{
    f64::consts::{PI, SQRT_2},
    io::Cursor,
    sync::Arc,
};

const RATE: u32 = 48_000;
const PREVIEW_RATE: u32 = RATE / 2;
const LOW: f32 = 180.;
const HIGH: f32 = 2500.;

pub struct Listen {
    pub analysis: Value,
    pub wav: Option<Vec<u8>>,
}

fn db(level: f64) -> f64 {
    (200. * level.max(1e-6).log10()).round() / 10.
}

fn rounded(n: f64) -> f64 {
    (n * 1000.).round() / 1000.
}

#[derive(Clone, Copy, Default)]
struct Levels {
    sum: [f64; 2],
    peak: f32,
}

impl Levels {
    fn add(&mut self, frame: Frame) {
        self.peak = self.peak.max(peak(frame));
        for (s, x) in self.sum.iter_mut().zip(frame) {
            *s += (x as f64).powi(2);
        }
    }

    fn rms(&self, count: usize) -> f64 {
        ((self.sum[0] + self.sum[1]) / (2 * count) as f64).sqrt()
    }
}

#[derive(Default)]
struct Bands {
    low: [Filter; 2],
    high: [Filter; 2],
    power: [f64; 3],
}

impl Bands {
    fn add(&mut self, frame: Frame, lo: Coeffs, hi: Coeffs) {
        for (i, x) in frame.into_iter().enumerate() {
            let [bass, _, rest] = self.low[i].process(x, lo);
            let [mid, _, air] = self.high[i].process(rest, hi);
            for (p, sample) in self.power.iter_mut().zip([bass, mid, air]) {
                *p += (sample as f64).powi(2);
            }
        }
    }

    fn balance(&self) -> Value {
        let total = self.power.iter().sum::<f64>().max(1e-18);
        let [low, mid, high] = self.power.map(|x| (x * 1000. / total).round() / 10.);
        json!({"split_hz": [LOW, HIGH], "low_pct": low, "mid_pct": mid, "high_pct": high})
    }
}

fn preview(input: &[f32]) -> Result<Vec<u8>> {
    let mut taps = [0f64; 65];
    for (i, v) in taps.iter_mut().enumerate() {
        let x = i as f64 - 32.;
        let sinc = if x == 0. {
            0.45
        } else {
            (PI * 0.45 * x).sin() / (PI * x)
        };
        let window = 0.42 + 0.5 * (PI * x / 32.).cos() + 0.08 * (PI * x / 16.).cos();
        *v = sinc * window;
    }
    let scale = i16::MAX as f64 / taps.iter().sum::<f64>();
    let mut bytes = Vec::with_capacity(input.len() + 48);
    let spec = WavSpec {
        channels: 1,
        sample_rate: PREVIEW_RATE,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::new(Cursor::new(&mut bytes), spec)?;
    for i in (0..input.len()).step_by(2) {
        let mut sample = 0.;
        for (j, tap) in taps.iter().enumerate() {
            sample += input.get((i + j).wrapping_sub(32)).copied().unwrap_or(0.) as f64 * tap;
        }
        let fade = (i.min(input.len() - i - 1) as f64 / 144.).min(1.);
        writer.write_sample((sample * scale * fade).round() as i16)?;
    }
    writer.finalize()?;
    Ok(bytes)
}

pub fn listen(project: &Project, start: f64, beats: f64, audio: bool) -> Result<Listen> {
    project.validate()?;
    project.require_audio()?;
    ensure!(
        start >= 0. && start < project.length,
        "Listen start must be inside the project"
    );
    ensure!(
        beats.is_finite() && beats > 0.,
        "Listen duration must be positive and finite"
    );
    let sr = RATE as f64;
    let from = project.sample_at(start, RATE);
    let max_seconds = if audio { 6. } else { 12. };
    let end = (start + beats)
        .min(project.length)
        .min(project.beat_after(start, max_seconds));
    let count = (project.sample_at(end, RATE) - from).min((max_seconds * sr) as u64) as usize;
    ensure!(count > 0, "Listen range must include at least one frame");
    let warmup = from.min(12 * RATE as u64);
    let plan = Plan::new(Arc::new(project.clone()), RATE as f32);
    plan.check_bounce()?;
    let mut render = Renderer::new(plan, RATE as f32, true);
    if from > warmup {
        render.seek(project.beat_at_sample(from - warmup, RATE));
    }
    render.play();
    render.prime_plugins()?;
    for _ in 0..warmup {
        render.frame();
    }
    let mut tracks = vec![Levels::default(); project.tracks.len()];
    let mut gains = vec![1f32; project.tracks.len()];
    let mut bands = Bands::default();
    let low = Coeffs::new(LOW, SQRT_2 as f32, RATE as f32);
    let high = Coeffs::new(HIGH, SQRT_2 as f32, RATE as f32);
    let mut mono = audio.then(|| Vec::with_capacity(count));
    let mut master = Levels::default();
    let mut cross = 0.;
    let mut clipped = 0;
    let mut hot = 0;
    let mut before = 0f32;
    for _ in 0..count {
        let frame = render.frame();
        master.add(frame);
        bands.add(frame, low, high);
        cross += frame[0] as f64 * frame[1] as f64;
        clipped += frame.into_iter().filter(|v| v.abs() >= 1.).count();
        hot += usize::from(render.guard_input_peak > 1.);
        before = before.max(render.guard_input_peak);
        for (i, signal) in render.active_frames() {
            tracks[i].add(signal);
            if project.tracks[i].routing.duck.is_some() {
                gains[i] = gains[i].min(render.duck_gain(i));
            }
        }
        if let Some(samples) = &mut mono {
            samples.push((frame[0] + frame[1]) * 0.5);
        }
    }
    render.check_media()?;
    render.check_plugins()?;
    let track_levels: Vec<_> = project
        .tracks
        .iter()
        .zip(tracks)
        .zip(gains)
        .map(|((track, level), gain)| {
            let mut detail = json!({
                "id": track.id, "name": track.name,
                "peak_dbfs": db(level.peak as f64), "rms_dbfs": db(level.rms(count)),
            });
            if let Some(duck) = track.routing.duck {
                detail["duck_source"] = duck.source.into();
                detail["max_reduction_db"] = (-db(f64::from(gain))).max(0.).into();
            }
            detail
        })
        .collect();
    let [left, right] = master.sum;
    let denom = (left * right).sqrt();
    let correlation = (denom > 1e-15).then(|| rounded((cross / denom).clamp(-1., 1.)));
    let side = (left + right - 2. * cross).max(0.) * 0.5;
    let wav = mono.as_deref().map(preview).transpose()?;
    let metadata = wav.as_ref().map(|wav| {
        json!({
            "mime_type": "audio/wav", "channels": 1, "bits_per_sample": 16,
            "sample_rate": PREVIEW_RATE, "bytes": wav.len(),
        })
    });
    let analysis = json!({
        "start": start, "end": end, "beats": end - start,
        "start_frame": from, "end_frame": from + count as u64,
        "duration_seconds": count as f64 / sr, "frames": count, "sample_rate": RATE,
        "truncated": start + beats > end,
        "preroll_seconds": warmup as f64 / sr,
        "peak_dbfs": db(master.peak as f64), "rms_dbfs": db(master.rms(count)),
        "silent": master.peak < 1e-5, "clipped_samples": clipped,
        "pre_limiter_peak_dbfs": db(before as f64), "overload_frames": hot,
        "stereo": {
            "left_rms_dbfs": db((left / count as f64).sqrt()),
            "right_rms_dbfs": db((right / count as f64).sqrt()),
            "correlation": correlation, "side_pct": rounded(100. * side / (left + right).max(1e-18)),
        },
        "balance": bands.balance(), "tracks": track_levels, "preview": metadata,
    });
    Ok(Listen { analysis, wav })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::project;
    use hound::WavReader;

    #[test]
    fn pre_roll_matches_a_continuous_render_with_held_note_and_delay_tail() {
        let mut p = project();
        p.tracks[0].delay = 0.8;
        p.tracks[0].reverb = 0.6;
        p.tracks[0].clips[0].notes[0].length = 1.1;
        let before = p.clone();
        let mut r = Renderer::new(
            Plan::new(Arc::new(p.clone()), RATE as f32),
            RATE as f32,
            true,
        );
        r.play();
        let reference: Vec<_> = (0..96000)
            .map(|_| {
                let [l, r] = r.frame();
                (l + r) * 0.5
            })
            .collect();
        for (start, frame) in [(0.5, 12000), (1.7, 40800)] {
            let result = listen(&p, start, 0.5, true).unwrap();
            assert_eq!(result.analysis["silent"], false);
            assert_eq!(result.analysis["clipped_samples"], 0);
            assert_eq!(result.analysis["duration_seconds"], 0.25);
            assert_eq!(result.analysis["preroll_seconds"], start * 0.5);
            let bytes = result.wav.unwrap();
            assert_eq!(bytes, preview(&reference[frame..frame + 12000]).unwrap());
            let mut wav = WavReader::new(Cursor::new(bytes)).unwrap();
            assert_eq!(wav.spec().channels, 1);
            assert_eq!(wav.spec().bits_per_sample, 16);
            assert_eq!(wav.spec().sample_rate, 24_000);
            assert_eq!(wav.duration(), 6000);
            assert!(wav.samples::<i16>().any(|x| x.unwrap().abs() > 100));
            if start > 1.1 {
                assert!(result.analysis["tracks"][0]["peak_dbfs"].as_f64().unwrap() < -90.);
                println!("delay tail: {}", result.analysis);
            }
        }
        assert_eq!(before, p);
    }

    #[test]
    fn bounded_ranges_and_silent_summary_without_nan_or_device() {
        let mut p = project();
        p.length = 100.;
        p.tracks.clear();
        assert!(listen(&p, 100., 1., false).is_err());
        assert!(listen(&p, 0., f64::INFINITY, true).is_err());
        assert!(listen(&p, f64::NAN, 4., true).is_err());
        let silent = listen(&p, 0., 96., false).unwrap();
        assert!(silent.wav.is_none());
        assert_eq!(silent.analysis["duration_seconds"], 12.);
        assert_eq!(silent.analysis["end"], 24.);
        assert_eq!(silent.analysis["silent"], true);
        assert_eq!(silent.analysis["truncated"], true);
        assert_eq!(silent.analysis["rms_dbfs"], -120.);
        assert!(silent.analysis["stereo"]["correlation"].is_null());
        let audio = listen(&p, 1., 96., true).unwrap();
        assert_eq!(audio.wav.unwrap().len(), 288_044);
        assert_eq!(audio.analysis["duration_seconds"], 6.);
        let edge = listen(&p, 99., 4., false).unwrap();
        assert_eq!(edge.analysis["preroll_seconds"], 12.);
        assert_eq!(edge.analysis["beats"], 1.);
        assert_eq!(edge.analysis["end"], 100.);
    }
}
