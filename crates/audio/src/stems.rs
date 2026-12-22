use crate::{
    Bounce,
    dsp::{Frame, SILENCE},
    wav,
};
use anyhow::{Result, ensure};
use cadence_core::{ExportSpan, MixGraph, Project, Track};
use hound::{SampleFormat, WavSpec};
use serde_json::{Value, json};
use std::fs::File;

mod plan;
mod zip;
pub use plan::StemPlan;
use zip::Archive;

#[cfg(test)]
mod tests;

#[cfg(test)]
use {
    crate::render::{Plan, Renderer},
    std::sync::Arc,
};

const BLOCK: u64 = 8192;
const BLOCK_BYTES: usize = 16 * 1024 * 1024;
const METADATA_BUDGET: u64 = 128 * 1024;
const ROUTING: &str = "Only channels feeding Master directly are printed, including buses and parallel returns. Bus members and sidechains are already applied. Sum tracks and shared returns once at unity for the pre-master mix. Reference.wav includes the master chain; listen to it separately.";

fn excluded(track: &Track, node: &cadence_core::MixNode) -> Option<&'static str> {
    if track.muted {
        Some("muted")
    } else if track.routing.output.is_some() {
        Some("routed_to_bus")
    } else if !node.main {
        Some("not_soloed")
    } else if !node.receives
        && track.patch.fx_graph.is_none()
        && !track.plugins.iter().any(|s| !s.bypass)
        && !track
            .clips
            .iter()
            .any(|c| !c.muted && (c.audio.is_some() || c.notes.iter().any(|n| n.velocity > 0.)))
    {
        Some("silent")
    } else {
        None
    }
}

pub fn stem_bytes_upper_bound(project: &Project, sample_rate: u32) -> u64 {
    let Ok(graph) = project.mix_graph() else {
        return u64::MAX;
    };
    estimate_bytes(project, &graph, wav::frames(project, sample_rate)).0
}

fn estimate_bytes(project: &Project, graph: &MixGraph, frames: u64) -> (u64, usize) {
    let tracks = project
        .tracks
        .iter()
        .zip(&graph.nodes)
        .filter(|(t, node)| excluded(t, node).is_none())
        .count();
    let bytes_per_frame = 8 * (tracks as u64 + 2) + 6;
    let map = &project.conductor;
    let changes = map.tempos().len() + map.meters().len();
    let bytes = frames
        .saturating_mul(bytes_per_frame)
        .saturating_add(METADATA_BUDGET)
        .saturating_add(changes as u64 * 160)
        .saturating_add(project.tracks.len() as u64 * 2048);
    (bytes, tracks)
}

fn track_path(index: usize, name: &str, digits: usize) -> String {
    let mut label = String::new();
    let mut space = false;
    for c in name.chars() {
        if c.is_alphanumeric() || "-_#&+()♯♭".contains(c) {
            if space && !label.is_empty() {
                label.push(' ');
            }
            label.push(c);
            space = false;
            if label.len() >= 96 {
                break;
            }
        } else {
            space = true;
        }
    }
    if label.is_empty() {
        label.push_str("Track");
    }
    format!("Stems/{:0digits$} {label}.wav", index + 1)
}

struct Wave {
    path: String,
    member: Option<usize>,
    data: Vec<u8>,
    peak: f32,
    power: f64,
}

impl Wave {
    fn new(path: String) -> Self {
        Self {
            path,
            member: None,
            data: Vec::new(),
            peak: 0.,
            power: 0.,
        }
    }

    fn meter(&mut self, x: f32) {
        self.peak = self.peak.max(x.abs());
        self.power += (x as f64).powi(2);
    }

    fn stem(&mut self, frame: Frame, fade: f32) {
        for x in frame {
            let sample = x * fade;
            self.meter(sample);
            self.data.extend(sample.to_le_bytes());
        }
    }

    fn reference(&mut self, frame: Frame, fade: f32) {
        for x in frame {
            let sample = wav::pcm24(x * fade);
            self.meter(sample as f32 / 8388608.);
            self.data.extend_from_slice(&sample.to_le_bytes()[..3]);
        }
    }

    fn flush(
        &mut self,
        archive: &mut Archive,
        start: u64,
        frames: u64,
        spec: WavSpec,
    ) -> Result<()> {
        ensure!(self.power.is_finite(), "Invalid audio in {}", self.path);
        if self.member.is_none() && (self.peak > 0. || spec.sample_format == SampleFormat::Int) {
            let stride = spec.bits_per_sample as u64 / 8 * 2;
            let mut header = spec.into_header_for_infinite_file();
            let len = header.len();
            let size = frames * stride + len as u64;
            ensure!(size < zip::OFFSET_LIMIT, "Individual WAV exceeds 4 GiB");
            header[4..8].copy_from_slice(&((size - 8) as u32).to_le_bytes());
            header[len - 4..].copy_from_slice(&((frames * stride) as u32).to_le_bytes());
            let index = archive.reserve(&self.path, size)?;
            archive.append(index, &header)?;
            const ZERO: &[u8] = &[0; BLOCK as usize * 8];
            let mut padding = start * stride;
            while padding > 0 {
                let n = padding.min(ZERO.len() as u64);
                archive.append(index, &ZERO[..n as usize])?;
                padding -= n;
            }
            self.member = Some(index);
        }
        if let Some(index) = self.member {
            archive.append(index, &self.data)?;
        }
        self.data.clear();
        Ok(())
    }

    fn levels(&self, frames: u64) -> Value {
        let db = |x: f64| (200. * x.max(1e-6).log10()).round() / 10.;
        json!({
            "file": self.path,
            "peak_dbfs": db(self.peak as f64),
            "rms_dbfs": db((self.power / (frames * 2) as f64).sqrt()),
            "silent": self.peak == 0.,
        })
    }
}

pub fn export_stems(project: &Project, file: &mut File, sample_rate: u32) -> Result<Value> {
    Bounce::song(project, sample_rate)?.stems(file)
}

impl Bounce<'_> {
    pub fn stem_bytes_upper_bound(self) -> Result<u64> {
        let graph = self.project.mix_graph()?;
        Ok(estimate_bytes(self.project, &graph, self.frames()).0)
    }

    pub fn stems(self, file: &mut File) -> Result<Value> {
        Ok(self.stems_with_budget(file, None)?.0)
    }

    pub fn stems_with_budget(
        self,
        file: &mut File,
        max_zip_bytes: Option<u64>,
    ) -> Result<(Value, bool)> {
        self.project.validate()?;
        self.project.require_audio()?;
        let graph = self.project.mix_graph()?;
        let plan = StemPlan::for_file(self, &graph, file)?;
        plan.check_budget(max_zip_bytes)?;
        render(self, &graph, Archive::new(file, plan.upper_bytes)?)
    }
}

fn render(bounce: Bounce<'_>, graph: &MixGraph, mut archive: Archive<'_>) -> Result<(Value, bool)> {
    let project = bounce.project;
    let sample_rate = bounce.rate;
    let frames = bounce.frames();
    let digits = project.tracks.len().to_string().len().max(2);
    let mut channels: Vec<_> = project
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            excluded(t, &graph.nodes[i])
                .is_none()
                .then(|| Wave::new(track_path(i, &t.name, digits)))
        })
        .collect();
    let mut writers: Vec<_> = channels
        .iter_mut()
        .enumerate()
        .filter_map(|(i, wave)| Some((i, wave.as_mut()?)))
        .collect();
    ensure!(
        !writers.is_empty()
            || graph.nodes.iter().enumerate().any(|(i, node)| {
                let t = &project.tracks[i];
                node.shared && (t.reverb > 0. || t.delay > 0. || !t.automation.is_empty())
            }),
        "No audio in the stems. Add clips, unmute a track or check Solo."
    );
    let block = (BLOCK_BYTES / 8 / (writers.len() + 3)).clamp(1, BLOCK as usize);
    let mut returns = [
        Wave::new("Stems/FX 1 Delay.wav".into()),
        Wave::new("Stems/FX 2 Reverb.wav".into()),
    ];
    let mut reference = Wave::new("Reference.wav".into());
    let stem_spec = WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let master_spec = WavSpec {
        bits_per_sample: 24,
        sample_format: SampleFormat::Int,
        ..stem_spec
    };
    let mut renderer = bounce.renderer()?;
    for start in (0..frames).step_by(block) {
        for i in start..(start + block as u64).min(frames) {
            let fade = bounce.gain(i);
            let mut wet = None;
            let master = renderer.frame_with_mix(|fx, _| wet = Some(fx));
            for (index, wave) in &mut writers {
                let frame = if wet.is_some() {
                    renderer.track_frame(*index)
                } else {
                    SILENCE
                };
                wave.stem(frame, fade);
            }
            for (wave, frame) in returns.iter_mut().zip(wet.unwrap_or([SILENCE; 2])) {
                wave.stem(frame, fade);
            }
            reference.reference(master, fade);
        }
        renderer.check_media()?;
        renderer.check_plugins()?;
        for wave in writers
            .iter_mut()
            .map(|(_, wave)| &mut **wave)
            .chain(&mut returns)
        {
            wave.flush(&mut archive, start, frames, stem_spec)?;
        }
        reference.flush(&mut archive, start, frames, master_spec)?;
    }
    let mut tracks = Vec::new();
    let mut omitted = Vec::new();
    for (i, (t, channel)) in project.tracks.iter().zip(channels).enumerate() {
        if let Some(wave) = channel.filter(|w| w.member.is_some()) {
            let mut info = wave.levels(frames);
            info["id"] = t.id.into();
            info["name"] = t.name.clone().into();
            info["number"] = (i + 1).into();
            tracks.push(info);
        } else {
            omitted.push(json!({
                "id":t.id, "name":t.name, "number":i+1,
                "reason":excluded(t, &graph.nodes[i]).unwrap_or("silent"),
                "output": t.routing.output
            }));
        }
    }
    ensure!(
        !tracks.is_empty() || returns.iter().any(|w| w.member.is_some()),
        "No audio in the stems. Check clips, track levels, Mute and Solo."
    );
    let returns: Vec<_> = ["Delay", "Reverb"]
        .into_iter()
        .zip(returns)
        .filter(|(_, w)| w.member.is_some())
        .map(|(name, w)| {
            let mut info = w.levels(frames);
            info["name"] = name.into();
            info
        })
        .collect();
    let span = bounce.span;
    let crop = (span != ExportSpan::song(project))
        .then(|| span.clock(project))
        .transpose()?;
    let clock = crop.as_ref().unwrap_or(project);
    let meter = clock.measure(0.);
    let signature = format!("{}/{}", meter.numerator, meter.denominator);
    let mut manifest = json!({
        "version":1, "song":project.name, "bpm":clock.bpm, "time_signature":signature,
        "sample_rate":sample_rate, "channels":2, "start_frame":bounce.start_frame(), "frames":frames,
        "beats":clock.length, "tail_frames":bounce.tail_frames(),
        "duration_seconds":frames as f64 / sample_rate as f64,
        "stem_encoding":"float32", "reference_encoding":"pcm24", "routing":ROUTING,
        "tracks":tracks, "returns":returns, "omitted":omitted,
        "reference":reference.levels(frames),
        "master":{"gain":project.master, "inserts":project.inserts},
    });
    let ending = if bounce.tail_frames() == 0 {
        "exact · no extra tail or fade"
    } else {
        "including tails"
    };
    let mut note = format!(
        "{}\n{} BPM · {signature} · {} Hz · stereo · {} frames {ending}\n\n\
         To hear the finished mix, play Reference.wav on its own.\n\
         It includes the master effects, gain and limiter (24-bit stereo).\n\n\
         To mix the song yourself:\n\
         1. Set the tempo. Turn off time stretching and normalization.\n\
         2. Import every WAV in Stems/ together at bar 1, one stereo track\n\
            per file. Keep faders at 0 dB and balance centered.\n\
         3. Keep Reference.wav muted. Track effects, automation, gain and pan\n\
            are printed. Include the shared FX files once, not extra sends.\n\
            Bus members and sidechains are printed into each final channel.\n\
            Do not add individual parts on top of their buses.\n\n\
         This gives you the mix before mastering. The 32-bit float files keep\n\
         peaks above 0 dBFS intact. Lower the bus if your meters run hot.\n\n\
         Tracks: {} · Shared FX: {} · Omitted tracks: {}\n\
         See manifest.json for names, levels, omissions and master settings.\n",
        project.name,
        clock.bpm,
        sample_rate,
        frames,
        tracks.len(),
        returns.len(),
        omitted.len()
    );
    if crop.is_some() {
        manifest["start_beat"] = span.start.into();
        manifest["end_beat"] = span.end.into();
        manifest["end_frame"] = bounce.end_frame().into();
        note.push_str(&format!("\nSource beats {} to {} (end excluded). All files start together at zero. The conductor starts at the cut. For a matching ruler export MIDI for this same range.\n", span.start, span.end));
    }
    if !clock.conductor.is_empty() {
        manifest["conductor"] = json!(clock.conductor);
        note.push_str("\nTempo or meter changes are printed into these WAVs. Use the map in manifest.json or import the song's MIDI first for a matching ruler. Beats are quarter notes; ramp=true means linear BPM from the preceding point.\n");
    }
    archive.add("Import.txt", note.as_bytes())?;
    archive.add("manifest.json", &serde_json::to_vec_pretty(&manifest)?)?;
    let zip64 = archive.finish()?;
    Ok((manifest, zip64))
}
