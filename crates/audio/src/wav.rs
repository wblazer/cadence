use crate::Bounce;
use anyhow::{Context, Result, ensure};
use cadence_core::Project;
use hound::{SampleFormat, WavSpec, WavWriter};
use std::path::Path;

pub fn frames(project: &Project, sample_rate: u32) -> u64 {
    through_release(project, project.length, sample_rate)
}

pub(crate) fn through_release(project: &Project, end: f64, sample_rate: u32) -> u64 {
    let tail = project
        .tracks
        .iter()
        .map(|t| t.patch.release as f64 + 2.0)
        .fold(4., f64::max);
    ((project.seconds_at(end) + tail) * sample_rate as f64).round() as u64
}

pub(crate) fn fade(frames_left: u64, sample_rate: u32) -> f32 {
    (frames_left as f32 / (sample_rate as f32 * 0.08)).min(1.)
}

pub(crate) fn pcm24(x: f32) -> i32 {
    (x * 8388607.).round() as i32
}

pub fn export_wav(project: &Project, path: &Path, sample_rate: u32) -> Result<()> {
    Bounce::song(project, sample_rate)?.wav(path)
}

impl Bounce<'_> {
    pub fn wav(self, path: &Path) -> Result<()> {
        self.project.validate()?;
        self.project.require_audio()?;
        let sample_rate = self.rate;
        let frames = self.frames();
        ensure!(
            frames * 6 + 128 <= u32::MAX as u64,
            "Render exceeds WAV's 4 GiB limit; shorten the song or lower the sample rate"
        );
        let spec = WavSpec {
            channels: 2,
            sample_rate,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec)
            .with_context(|| format!("Could not create {}", path.display()))?;
        self.render_mix(|pair| {
            writer.write_sample(pair[0])?;
            writer.write_sample(pair[1])?;
            Ok(())
        })?;
        writer.finalize().context("Could not finish the stereo WAV")
    }

    pub(crate) fn render_mix(self, mut write: impl FnMut([i32; 2]) -> Result<()>) -> Result<()> {
        let frames = self.frames();
        let mut renderer = self.renderer()?;
        for i in 0..frames {
            if i.is_multiple_of(8192) {
                renderer.check_media()?;
                renderer.check_plugins()?;
            }
            let fade = self.gain(i);
            write(renderer.frame().map(|x| pcm24(x * fade)))?;
        }
        renderer.check_media()?;
        renderer.check_plugins()
    }
}
