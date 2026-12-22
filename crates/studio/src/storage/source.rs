use super::*;
use cadence_audio::MediaWriter;
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use symphonia::core::{
    codecs::audio::{AudioDecoderOptions, well_known::*},
    common::Limit,
    formats::{TrackType, probe::Hint},
    io::{MediaSource, MediaSourceStream, ReadOnlySource},
    meta::MetadataOptions,
};

#[cfg(test)]
mod tests;

pub const EXTENSIONS: &[&str] = &[
    "wav", "wave", "flac", "mp3", "aif", "aiff", "aifc", "ogg", "oga", "mid", "midi",
];
pub const FORMATS: &str = "Use WAV, FLAC, MP3, AIFF, Ogg Vorbis or MIDI";

pub enum Source {
    Managed(String),
    Chosen(PathBuf),
    Ready(Arc<Sample>),
}

pub struct Audio {
    pub sample: Arc<Sample>,
    pub channels: usize,
    pub format: &'static str,
}

#[derive(Default)]
pub struct Progress(AtomicUsize);

impl Progress {
    pub fn cancel(&self) {
        self.0.store(usize::MAX, Ordering::Relaxed);
    }

    pub fn percent(&self) -> usize {
        self.0.load(Ordering::Relaxed).min(100)
    }

    pub(super) fn update(&self, frames: u64, total: Option<u64>) -> Result<()> {
        let percent = (frames * 100 / total.unwrap_or(u64::MAX).max(1)).min(99);
        ensure!(
            self.0.fetch_max(percent as usize, Ordering::Relaxed) != usize::MAX,
            "Cancelled"
        );
        Ok(())
    }
}

impl Source {
    fn path(&self) -> &Path {
        match self {
            Self::Managed(name) => Path::new(name),
            Self::Chosen(path) => path,
            Self::Ready(_) => Path::new(""),
        }
    }

    fn extension(&self) -> String {
        self.path()
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
    }

    fn name(&self) -> String {
        let name: String = self
            .path()
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(52)
            .collect();
        if name.trim().is_empty() {
            "Imported".into()
        } else {
            name
        }
    }

    fn open(&self, root: &Path) -> Result<File> {
        let file = match self {
            Self::Managed(name) => {
                ensure!(
                    !name.starts_with('.')
                        && !name.contains(['/', '\\', ':'])
                        && !name.chars().any(char::is_control)
                        && self.path().file_name() == Some(name.as_ref()),
                    "Use a name from Imports, not a path"
                );
                media::open_file(&root.join("imports"), name).context(
                    "Can’t read that file in Imports. Refresh and choose a regular file.",
                )?
            }
            Self::Chosen(path) => {
                ensure!(
                    path.symlink_metadata()?.is_file(),
                    "Choose a regular file, not a folder or link"
                );
                let mut options = File::options();
                options.read(true);
                #[cfg(unix)]
                {
                    use rustix::fs::OFlags;
                    use std::os::unix::fs::OpenOptionsExt;
                    options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
                }
                options.open(path)?
            }
            Self::Ready(_) => bail!("Audio already loaded"),
        };
        ensure!(
            file.metadata()?.is_file(),
            "Choose a regular audio or MIDI file"
        );
        Ok(file)
    }

    pub fn load(&self, root: &Path, project: &Project, progress: &Progress) -> Result<Audio> {
        let budget = if project.sources().any(|s| s.missing()) {
            0
        } else {
            MAX_SAMPLE_FRAMES.saturating_sub(project.sample_frames())
        };
        self.load_with_budget(root, budget, progress)
    }

    fn load_with_budget(&self, root: &Path, budget: usize, progress: &Progress) -> Result<Audio> {
        progress.update(0, None)?;
        let name = self.name();
        let ext = self.extension();
        ensure!(EXTENSIONS.contains(&ext.as_str()), "{FORMATS}");
        let file = self.open(root)?;
        std::panic::catch_unwind(|| match ext.as_str() {
            "wav" | "wave" => media::read_wav(root, file, &name, budget, progress),
            _ => decode(root, file, &ext, &name, budget, progress),
        })
        .map_err(|_| anyhow::anyhow!("Damaged or unsupported audio. Try a fresh WAV or FLAC."))?
        .with_context(|| format!("Can’t read {name}.{ext}"))
    }
}

pub(super) fn check_spec(channels: usize, rate: u32) -> Result<()> {
    ensure!(
        (1..=2).contains(&channels),
        "{channels} channels · Export a stereo mix or separate mono stems first"
    );
    ensure!(
        (8000..=192000).contains(&rate),
        "{rate} Hz · Use an 8–192 kHz source"
    );
    Ok(())
}

fn decode(
    root: &Path,
    file: File,
    ext: &str,
    name: &str,
    budget: usize,
    progress: &Progress,
) -> Result<Audio> {
    let stream: Box<dyn MediaSource> = if ext == "mp3" {
        Box::new(ReadOnlySource::new(file))
    } else {
        Box::new(file)
    };
    let stream = MediaSourceStream::new(stream, Default::default());
    let metadata = MetadataOptions::default()
        .limit_tag_bytes(Limit::Maximum(1024 * 1024))
        .limit_visual_bytes(Limit::Maximum(0));
    let mut reader = symphonia::default::get_probe()
        .probe(
            Hint::new().with_extension(ext),
            stream,
            Default::default(),
            metadata,
        )
        .context("Unsupported or damaged file · Try a fresh WAV or FLAC")?;
    let track = reader
        .default_track(TrackType::Audio)
        .context("No supported audio stream · Try WAV or FLAC")?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .context("Missing audio information")?;
    let format = match params.codec {
        CODEC_ID_MP3 => "MP3",
        CODEC_ID_VORBIS => "Vorbis",
        CODEC_ID_FLAC => "FLAC",
        _ if matches!(ext, "aif" | "aiff" | "aifc") => "AIFF",
        _ => bail!("Unsupported codec · {FORMATS}"),
    };
    let id = track.id;
    let expected = track.num_frames;
    ensure!(
        expected.is_none_or(|n| n <= WAV_FRAMES as u64),
        "Exceeds 4 GiB after converting to stereo"
    );
    ensure!(
        format != "Vorbis" || expected.is_some(),
        "Incomplete Ogg Vorbis stream · Get the original file"
    );
    let rate = params.sample_rate.context("Missing sample rate")?;
    let channels = params
        .channels
        .as_ref()
        .context("Missing channel layout")?
        .count();
    check_spec(channels, rate)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(
            params,
            &AudioDecoderOptions::default().gapless(true).verify(true),
        )
        .context("Unsupported codec · Convert to WAV or FLAC first")?;
    let mut out = MediaWriter::new(root, rate)?;
    let mut samples = Vec::<f32>::new();
    let mut stereo = Vec::new();
    let mut frames = 0;
    while let Some(packet) = reader
        .next_packet()
        .context("Damaged or incomplete audio")?
    {
        if packet.track_id != id {
            continue;
        }
        let buffer = decoder
            .decode(&packet)
            .context("Damaged or incomplete audio packet")?;
        ensure!(
            buffer.spec().rate() == rate && buffer.spec().channels().count() == channels,
            "Channel layout or sample rate changed during import"
        );
        buffer.copy_to_vec_interleaved(&mut samples);
        stereo.clear();
        stereo.extend(
            samples
                .chunks_exact(channels)
                .map(|pair| [pair[0], pair[channels - 1]]),
        );
        frames += stereo.len() as u64;
        progress.update(frames, expected)?;
        out.write(&stereo)?;
    }
    ensure!(
        frames != 0 && expected.is_none_or(|n| n == frames),
        "Incomplete {format} · Get the original file or convert to WAV"
    );
    ensure!(
        decoder.finalize().verify_ok != Some(false),
        "Audio checksum failed · Get an undamaged copy"
    );
    Ok(Audio {
        sample: out.finish(name.into(), budget)?,
        channels,
        format,
    })
}

pub(super) fn stack(
    root: &Path,
    project: &Project,
    sources: Vec<Source>,
    beat: f64,
    next_id: u64,
) -> Result<Done> {
    ensure!(!sources.is_empty(), "Choose audio files to stack");
    project.require_audio()?;
    ensure!(
        sources.len() <= MAX_CLIPS.saturating_sub(project.clip_count()),
        "Stack exceeds the song’s {MAX_CLIPS}-clip limit · Filter the list first"
    );
    ensure!(
        sources
            .iter()
            .all(|source| !matches!(source.extension().as_str(), "mid" | "midi")),
        "Stack audio files only · Import MIDI separately"
    );
    let mut budget = MAX_SAMPLE_FRAMES.saturating_sub(project.sample_frames());
    for source in &sources {
        if let Source::Ready(sample) = source {
            budget = budget.saturating_sub(sample.frames.len());
        }
    }
    let mut song = project.clone();
    let mut id = next_id.max(song.next_id());
    let label = format!("Stack {} tracks", sources.len());
    let focus = id;
    for source in sources {
        let sample = match source {
            Source::Ready(sample) => sample,
            _ => {
                let audio = source.load_with_budget(root, budget, &Progress::default())?;
                budget = budget.saturating_sub(audio.sample.frames.len());
                audio.sample
            }
        };
        insert_sample(&mut song, project, sample, None, beat, id)?;
        id = id.checked_add(3).context("No free track IDs")?;
    }
    song.reconcile_sources(project);
    song.validate()?;
    Ok(Done::Imported(song, label, focus))
}

pub(super) fn import(
    root: &Path,
    project: &Project,
    source: Source,
    track: Option<u64>,
    beat: f64,
    next_id: u64,
    sampler: bool,
) -> Result<Done> {
    if matches!(source.extension().as_str(), "mid" | "midi") {
        ensure!(track.is_none() && !sampler, "MIDI files create new tracks");
        let file = source.open(root)?;
        ensure!(
            file.metadata()?.len() <= MAX_BYTES,
            "Use a MIDI file up to 160 MiB"
        );
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_BYTES, "MIDI file too large");
        let (song, focus) = midi::read(project, &bytes, beat, next_id)?;
        return Ok(Done::Imported(
            song,
            format!("Import {}", source.name()),
            focus,
        ));
    }
    ensure!(
        !(sampler && track.is_some()),
        "Sampler creates a new track · Omit track"
    );
    let sample = match source {
        Source::Ready(sample) => sample,
        _ => source.load(root, project, &Progress::default())?.sample,
    };
    if project.sources().any(|s| s.missing()) {
        ensure!(!sampler, "Relink missing audio before adding a sampler");
        return media::resolve(project, &sample);
    }
    let name: String = sample.name.chars().take(52).collect();
    if sampler {
        let label = format!("Sampler · {name}");
        let mut song = project.clone();
        let id = next_id.max(song.next_id());
        let mut t = sample_track(&song, id, name.clone());
        let length = (MAX_BEATS - beat).min(16.);
        ensure!(
            length >= MIN_BEAT,
            "Move the playhead earlier to make a note clip"
        );
        t.clips.push(Clip {
            id: id + 1,
            name,
            start: beat,
            length,
            ..Clip::default()
        });
        t.patch.sample = Some(sample);
        song.tracks.push(t);
        song.extend_to(beat + length);
        song.validate()?;
        Ok(Done::Imported(song, label, id))
    } else {
        let label = format!("Import {name}");
        let (song, focus) = add_sample(project, sample, track, beat, next_id)?;
        Ok(Done::Imported(song, label, focus))
    }
}
