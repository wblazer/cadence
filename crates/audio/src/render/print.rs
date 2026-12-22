use super::*;
use crate::MediaWriter;
use anyhow::{Result, ensure};
use cadence_core::{MAX_SAMPLE_FRAMES, Sample, WAV_FRAMES};
use std::path::Path;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintSpan {
    Track,
    Plugins,
}

#[derive(Debug)]
pub struct PrintedTrack {
    pub sample: Arc<Sample>,
    pub latency: Option<f64>,
}

impl PrintSpan {
    pub fn frames(self, project: &Project, rate: u32) -> Result<usize> {
        ensure!((8000..=192000).contains(&rate), "Unsupported print rate");
        let frames = match self {
            Self::Plugins => (project.seconds_at(project.length) * rate as f64).ceil() as u64,
            Self::Track => crate::export_frames(project, rate),
        };
        ensure!(
            frames <= WAV_FRAMES as u64,
            "Print exceeds one 4 GiB source. Shorten the song or lower the sample rate."
        );
        Ok(frames as usize)
    }
}

pub fn print_track(
    project: &Project,
    track: u64,
    rate: u32,
    dir: &Path,
    span: PrintSpan,
    mut progress: impl FnMut(usize) -> Result<()>,
) -> Result<PrintedTrack> {
    project.validate()?;
    let source = project.print_source(track)?;
    let count = span.frames(project, rate)?;
    ensure!(
        span != PrintSpan::Plugins || source.plugins.iter().any(|s| !s.bypass),
        "Turn on at least one plug-in to print its rack"
    );
    progress(0)?;
    let name = format!(
        "{} · Print",
        source.name.chars().take(54).collect::<String>()
    );
    let mut copy = project.clone();
    copy.tracks.retain(|t| t.id == track);
    copy.midi = Default::default();
    copy.inserts.clear();
    let source = &mut copy.tracks[0];
    source.muted = false;
    source.print_source = None;
    source.routing = Default::default();
    source.patch.fx_graph = None;
    source.inserts.clear();
    copy.reconcile_sources(project);
    copy.require_audio()?;
    let mut writer = MediaWriter::new(dir, rate)?;
    let plan = Plan::new(Arc::new(copy), rate as f32);
    plan.check_bounce()?;
    let latency = plan
        .plugins
        .as_ref()
        .map(|b| b.latency as f64 / rate as f64);
    let mut render = Renderer::new(plan, rate as f32, true);
    render.play();
    render.prime_plugins()?;
    let mut high = 0f32;
    let mut chunk = vec![SILENCE; 4096];
    for start in (0..count).step_by(chunk.len()) {
        let n = (count - start).min(chunk.len());
        for frame in &mut chunk[..n] {
            *frame = render.render_frame::<true>(|_, _| {});
            high = high.max(peak(*frame));
        }
        render.check_media()?;
        render.check_plugins()?;
        ensure!(
            high <= 4.,
            "Lower instrument or plug-in output before printing"
        );
        writer.write(&chunk[..n])?;
        progress(start + n)?;
    }
    ensure!(high > 1e-6, "No sound to print. Add notes or audio first.");
    let sample = writer.finish(
        name,
        MAX_SAMPLE_FRAMES.saturating_sub(project.sample_frames()),
    )?;
    Ok(PrintedTrack { sample, latency })
}
