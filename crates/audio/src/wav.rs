use crate::render::{Plan, Renderer};
use anyhow::{Context, Result, ensure};
use cadence_core::Project;
use hound::{SampleFormat, WavSpec, WavWriter};
use std::{path::Path, sync::Arc};

pub fn frames(project: &Project, sample_rate: u32) -> u64 {
    let tail = project
        .tracks
        .iter()
        .map(|t| t.patch.release as f64 + 2.0)
        .fold(4., f64::max);
    ((project.seconds_at(project.length) + tail) * sample_rate as f64).round() as u64
}

pub(crate) fn fade(frames_left: u64, sample_rate: u32) -> f32 {
    (frames_left as f32 / (sample_rate as f32 * 0.08)).min(1.)
}

pub(crate) fn pcm24(x: f32) -> i32 {
    (x * 8388607.).round() as i32
}

pub fn export_wav(project: &Project, path: &Path, sample_rate: u32) -> Result<()> {
    project.validate()?;
    project.require_audio()?;
    ensure!(
        (8_000..=192_000).contains(&sample_rate),
        "WAV sample rate must be 8000–192000 Hz"
    );
    let sr = sample_rate as f64;
    let frames = frames(project, sample_rate);
    ensure!(
        frames * 6 + 128 <= u32::MAX as u64,
        "Render exceeds WAV's 4 GiB limit; shorten the song or lower the sample rate"
    );
    let plan = Plan::new(Arc::new(project.clone()), sr as f32);
    plan.check_bounce()?;
    let mut renderer = Renderer::new(plan, sr as f32, true);
    let spec = WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 24,
        sample_format: SampleFormat::Int,
    };
    renderer.play();
    renderer.prime_plugins()?;
    let mut writer = WavWriter::create(path, spec)
        .with_context(|| format!("Could not create {}", path.display()))?;
    for i in 0..frames {
        if i.is_multiple_of(8192) {
            renderer.check_media()?;
            renderer.check_plugins()?;
        }
        let fade = fade(frames - i - 1, sample_rate);
        for x in renderer.frame() {
            writer.write_sample(pcm24(x * fade))?;
        }
    }
    renderer.check_media()?;
    renderer.check_plugins()?;
    writer.finalize().context("Could not finish the stereo WAV")
}
