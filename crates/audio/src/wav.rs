use crate::render::{Plan, Renderer};
use anyhow::{Context, Result, ensure};
use cadence_core::Project;
use hound::{SampleFormat, WavSpec, WavWriter};
use std::{path::Path, sync::Arc};

pub fn export_wav(project: &Project, path: &Path, sample_rate: u32) -> Result<()> {
    project.validate()?;
    ensure!(
        (8_000..=192_000).contains(&sample_rate),
        "WAV sample rate must be 8000–192000 Hz"
    );
    let sr = sample_rate as f64;
    let tail = project
        .tracks
        .iter()
        .map(|t| t.patch.release as f64 + 2.0)
        .fold(4., f64::max);
    let frames = ((project.length * 60. / project.bpm + tail) * sr).round() as u64;
    ensure!(
        frames * 6 + 128 <= u32::MAX as u64,
        "Render exceeds WAV's 4 GiB limit; shorten the song or lower the sample rate"
    );
    let plan = Plan::new(Arc::new(project.clone()), sr as f32);
    let mut renderer = Renderer::new(plan, sr as f32, true);
    let spec = WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 24,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(path, spec)
        .with_context(|| format!("Could not create {}", path.display()))?;
    renderer.play();
    for i in 0..frames {
        let fade = ((frames - i - 1) as f32 / (sample_rate as f32 * 0.08)).min(1.);
        for x in renderer.frame() {
            writer.write_sample((x * fade * 8388607.).round() as i32)?;
        }
    }
    writer.finalize().context("Could not finish the stereo WAV")
}
