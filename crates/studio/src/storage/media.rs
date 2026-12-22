use super::*;
use cadence_audio::MediaWriter;
use std::collections::HashMap;

pub(crate) fn folder(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".media");
    PathBuf::from(name)
}

#[cfg(unix)]
pub(super) fn open_file(dir: &Path, name: &str) -> Result<File> {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags, open, openat, statat};
    use std::os::unix::fs::MetadataExt;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let parent = open(dir, flags | OFlags::DIRECTORY, Mode::empty())?;
    let before = statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    ensure!(
        FileType::from_raw_mode(before.st_mode) == FileType::RegularFile && before.st_nlink == 1,
        "Unsafe media file"
    );
    let file = File::from(openat(parent, name, flags, Mode::empty())?);
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "Use a regular media file, not a link"
    );
    Ok(file)
}

#[cfg(not(unix))]
pub(super) fn open_file(dir: &Path, name: &str) -> Result<File> {
    ensure!(dir.symlink_metadata()?.is_dir(), "Unsafe media directory");
    let path = dir.join(name);
    ensure!(path.symlink_metadata()?.is_file(), "Unsafe media file");
    Ok(File::open(path)?)
}

pub(super) fn gather<'a>(
    path: &Path,
    samples: impl Iterator<Item = &'a Arc<Sample>>,
) -> Result<()> {
    let dir = folder(path);
    let mut created = false;
    for sample in samples {
        let Some(disk) = &sample.disk else { continue };
        ensure!(
            disk.online(),
            "Missing audio: {} · Drop the original audio or collected WAV to relink before saving",
            sample.name
        );
        if !created {
            directory(&dir)?;
            #[cfg(unix)]
            File::open(path.parent().context("Missing parent folder")?)?.sync_all()?;
            created = true;
        }
        let filename = disk.filename();
        let target = dir.join(&filename);
        if target.try_exists()? {
            let file = open_file(&dir, &filename)?;
            if !disk.verified_copy(&file)? {
                let mut existing = disk.clone();
                existing
                    .attach(file.try_clone()?, sample.sample_rate)
                    .with_context(|| {
                        format!(
                            "{} changed. Save As a new name to protect the original",
                            target.display()
                        )
                    })?;
                disk.remember_copy(&file)?;
            }
        } else {
            atomic(&target, false, |out| disk.copy_to(out.as_file_mut())).with_context(|| {
                format!(
                    "Could not collect {}. The previous song is unchanged",
                    sample.name
                )
            })?;
            disk.remember_copy(&open_file(&dir, &filename)?)?;
        }
    }
    Ok(())
}

fn all_mut(project: &mut Project) -> impl Iterator<Item = &mut Arc<Sample>> {
    project.media.iter_mut().map(|m| &mut m.sample).chain(
        project
            .tracks
            .iter_mut()
            .filter_map(|t| t.patch.sample.as_mut()),
    )
}

pub(super) fn open_project(path: &Path, project: &mut Project) -> Result<()> {
    let dir = folder(path);
    let mut seen: HashMap<String, (u32, DiskAudio)> = HashMap::new();
    for sample in all_mut(project) {
        if sample.disk.is_none() {
            continue;
        }
        let sample = Arc::make_mut(sample);
        let disk = sample.disk.as_mut().unwrap();
        let name = disk.filename();
        if let Some((rate, other)) = seen.get(&name) {
            ensure!(*rate == sample.sample_rate, "Conflicting media rates");
            if other.online() {
                disk.relink(other)?;
            }
            continue;
        }
        if let Ok(file) = open_file(&dir, &name) {
            let _ = disk.attach(file, sample.sample_rate);
        }
        seen.insert(name, (sample.sample_rate, disk.clone()));
    }
    Ok(())
}

pub(super) fn open_patch(path: &Path, sound: &mut Sound) -> Result<()> {
    if let Some(sample) = sound.patch.sample.as_mut().filter(|s| s.disk.is_some()) {
        let sample = Arc::make_mut(sample);
        let disk = sample.disk.as_mut().unwrap();
        let dir = folder(path);
        let name = disk.filename();
        let file = open_file(&dir, &name)
            .with_context(|| format!("Restore {} in {}", name, dir.display()))?;
        disk.attach(file, sample.sample_rate)?;
    }
    Ok(())
}

pub(super) fn resolve(project: &Project, replacement: &Sample) -> Result<Done> {
    let mut song = project.clone();
    let mut n = 0;
    for source in all_mut(&mut song) {
        if !source.missing() || source.sample_rate != replacement.sample_rate {
            continue;
        }
        let disk = Arc::make_mut(source).disk.as_mut().unwrap();
        if disk
            .relink(replacement.disk.as_ref().context("Expected disk media")?)
            .is_ok()
        {
            n += 1;
        }
    }
    ensure!(
        n > 0,
        "That file doesn’t match the missing audio. Drop the original recording or its saved media WAV."
    );
    song.validate()?;
    Ok(Done::Relinked(song, n))
}

pub(super) fn read_wav(
    root: &Path,
    file: File,
    name: &str,
    budget: usize,
    progress: &source::Progress,
) -> Result<source::Audio> {
    let mut wav = hound::WavReader::new(BufReader::new(file))?;
    let spec = wav.spec();
    source::check_spec(spec.channels as usize, spec.sample_rate)?;
    ensure!(
        (8..=32).contains(&spec.bits_per_sample),
        "Unsupported PCM width"
    );
    let count = wav.duration() as usize;
    ensure!(
        count > 0 && count <= WAV_FRAMES,
        "Use a WAV that fits in 4 GiB as 32-bit stereo"
    );
    let divisor = (1u64 << (spec.bits_per_sample - 1)) as f32;
    let mut out = MediaWriter::new(root, spec.sample_rate)?;
    let mut block = Vec::with_capacity(8192);
    let mut decode = |next: &mut dyn FnMut() -> Result<f32>| -> Result<()> {
        for frame in 0..count {
            let left = next()?;
            let right = if spec.channels == 2 { next()? } else { left };
            block.push([left, right]);
            if block.len() == 8192 {
                progress.update(frame as u64 + 1, Some(count as u64))?;
                out.write(&block)?;
                block.clear();
            }
        }
        out.write(&block)
    };
    match spec.sample_format {
        hound::SampleFormat::Float => {
            let mut iter = wav.samples::<f32>();
            decode(&mut || Ok(iter.next().context("Incomplete WAV")??))?;
        }
        hound::SampleFormat::Int => {
            let mut iter = wav.samples::<i32>();
            decode(&mut || Ok(iter.next().context("Incomplete WAV")?? as f32 / divisor))?;
        }
    }
    Ok(source::Audio {
        sample: out.finish(name.into(), budget)?,
        channels: spec.channels as usize,
        format: "WAV",
    })
}
