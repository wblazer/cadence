use crate::midi;
use anyhow::{Context, Result, bail, ensure};
use cadence_core::*;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::NamedTempFile;

pub(crate) mod export;
mod media;
pub(crate) use media::folder as media_folder;
pub(crate) mod source;
pub(crate) use source::Source;
mod recovery;
pub use recovery::{Recovery, RecoverySlot};

#[cfg(test)]
mod long_tests;
#[cfg(test)]
mod tests;

const MAX_BYTES: u64 = 160 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Catalog {
    pub root: PathBuf,
    pub projects: Vec<String>,
    pub patches: Vec<String>,
    pub imports: Vec<String>,
    pub exports: Vec<String>,
    pub recovery: bool,
    pub recovery_slots: Vec<RecoverySlot>,
}

pub enum Job {
    Sketch {
        cells: String,
        start: f64,
        repeats: u8,
        next_id: u64,
    },
    PrintComp {
        clip: u64,
        next_id: u64,
    },
    Extension(crate::actions::extensions::Task),
    Files,
    Melody {
        clip: u64,
        next_id: u64,
        snap: bool,
        implicit: bool,
    },
    Listen {
        start: f64,
        beats: f64,
        audio: bool,
        variation: Option<(Side, String)>,
    },
    Open(String),
    OpenPath(PathBuf),
    SavePath {
        path: PathBuf,
        overwrite: bool,
        expected: Option<Saved>,
    },
    ExportPath {
        path: PathBuf,
        plan: export::Export,
        overwrite: bool,
    },
    Recover(u8),
    Save {
        name: String,
        overwrite: bool,
        expected: Option<Saved>,
    },
    SavePatch {
        name: String,
        track: u64,
        overwrite: bool,
    },
    RecallPatch {
        name: String,
        track: u64,
        propose: bool,
    },
    Backup,
    Export {
        name: String,
        plan: export::Export,
        overwrite: bool,
    },
    Import {
        source: Source,
        sampler: bool,
        track: Option<u64>,
        beat: f64,
        next_id: u64,
    },
    PrepareSource(Source, Arc<source::Progress>),
    StackSources {
        sources: Vec<Source>,
        beat: f64,
        next_id: u64,
    },
    Drop {
        path: PathBuf,
        beat: f64,
        next_id: u64,
    },
}

pub enum Done {
    Sketch(cadence_core::ideas::Idea),
    Printed(Project, u64),
    Extension(crate::actions::extensions::Answer),
    Files(Catalog),
    Melody {
        result: Result<cadence_audio::melody::Melody>,
        selection: Option<u64>,
    },
    Heard(serde_json::Value),
    Opened(Project, Origin),
    Saved(PathBuf, Saved),
    PatchSaved(PathBuf, Option<PathBuf>),
    PatchLoaded(Box<Sound>, u64, bool),
    BackedUp(Vec<RecoverySlot>),
    Exported(PathBuf, serde_json::Value),
    Imported(Project, String, u64),
    PreparedSource(Arc<source::Progress>, Result<source::Audio>),
    Relinked(Project, usize),
}

pub enum Origin {
    Managed(Saved),
    Copy(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub name: String,
    pub path: PathBuf,
    modified: std::time::SystemTime,
    bytes: u64,
    #[cfg(unix)]
    identity: (u64, u64),
}

impl Saved {
    fn read(path: &Path) -> Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let meta = path.symlink_metadata()?;
        ensure!(meta.is_file(), "Not a regular project file");
        Ok(Self {
            path: path.to_owned(),
            name: path
                .file_stem()
                .and_then(|s| s.to_str())
                .context("Invalid project name")?
                .to_owned(),
            modified: meta.modified()?,
            bytes: meta.len(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino()),
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sound {
    pub version: u32,
    pub name: String,
    pub patch: Patch,
    pub inserts: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<Plugin>,
    pub reverb: f32,
    pub delay: f32,
}

pub fn home() -> PathBuf {
    if let Some(dir) = std::env::var_os("CADENCE_HOME").filter(|s| !s.is_empty()) {
        return dir.into();
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| ".".into());
            if cfg!(target_os = "macos") {
                home.join("Library/Application Support")
            } else {
                home.join(".local/share")
            }
        });
    data.join("cadence-studio")
}

pub(crate) fn directory(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "Use a real folder, not a link: {}",
        path.display()
    );
    Ok(())
}

fn check_stem(name: &str) -> Result<()> {
    check_name(name)?;
    ensure!(
        !name.starts_with('.')
            && !name.ends_with('.')
            && name.trim() == name
            && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']),
        "Use a simple file name, not a path"
    );
    Ok(())
}

fn named_file(dir: &Path, name: &str, ext: &str) -> Result<PathBuf> {
    let suffix = format!(".{ext}");
    let name = name.strip_suffix(&suffix).unwrap_or(name);
    check_stem(name)?;
    let path = dir.join(format!("{name}{suffix}"));
    if let Ok(meta) = path.symlink_metadata() {
        ensure!(meta.is_file(), "Not a regular file: {}", path.display());
    }
    Ok(path)
}

fn list(path: &Path, exts: &[&str]) -> Result<Vec<String>> {
    let mut names: Vec<_> = fs::read_dir(path)?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|ty| ty.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            !n.starts_with('.')
                && n.rsplit_once('.')
                    .is_some_and(|(_, e)| exts.iter().any(|ext| e.eq_ignore_ascii_case(ext)))
        })
        .take(2000)
        .collect();
    names.sort_by_cached_key(|s| s.to_lowercase());
    Ok(names)
}

fn atomic(
    path: &Path,
    overwrite: bool,
    write: impl FnOnce(&mut NamedTempFile) -> Result<()>,
) -> Result<()> {
    ensure!(
        overwrite || !path.try_exists()?,
        "File already exists: {}",
        path.display()
    );
    let parent = path.parent().context("Missing parent folder")?;
    let mut temp = NamedTempFile::new_in(parent)?;
    write(&mut temp)?;
    temp.as_file().sync_all()?;
    if overwrite {
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}

pub(crate) fn save(project: &Project, path: &Path, overwrite: bool) -> Result<()> {
    project.validate()?;
    project.require_audio()?;
    atomic(path, overwrite, |file| {
        media::gather(path, project.sources())?;
        let mut buf = BufWriter::new(file.as_file_mut());
        serde_json::to_writer(&mut buf, project)?;
        buf.flush()?;
        ensure!(
            buf.get_ref().metadata()?.len() <= MAX_BYTES,
            "Project exceeds file size limit"
        );
        Ok(())
    })
}

fn check_input(path: &Path) -> Result<()> {
    let meta = path
        .symlink_metadata()
        .with_context(|| format!("Can't find {}", path.display()))?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "Use a regular file up to 160 MiB"
    );
    Ok(())
}

pub(crate) fn load(path: &Path) -> Result<Project> {
    check_input(path)?;
    let bytes = fs::read(path)?;
    #[derive(Deserialize)]
    struct Header {
        #[serde(rename = "version")]
        _version: u32,
        #[serde(rename = "tracks")]
        _tracks: serde::de::IgnoredAny,
    }
    let _: Header = serde_json::from_slice(&bytes).context("Not a Cadence session")?;
    let mut project: Project =
        serde_json::from_slice(&bytes).context("Not a valid Cadence file")?;
    project.validate()?;
    media::open_project(path, &mut project)?;
    Ok(project)
}

fn save_project(
    root: &Path,
    project: &Project,
    path: PathBuf,
    overwrite: bool,
    expected: Option<Saved>,
) -> Result<Done> {
    let lock = recovery::lock_file(&root.join(".save.lock"))?;
    lock.try_lock()
        .context("Another session is saving. Try again in a moment.")?;
    if let Some(expected) = expected {
        ensure!(
            Saved::read(&path).is_ok_and(|actual| actual == expected),
            "File changed on disk. Save a copy with Ctrl Shift S."
        );
    }
    save(project, &path, overwrite)?;
    let saved = Saved::read(&path)?;
    Ok(Done::Saved(path, saved))
}

pub fn run(root: &Path, recovery: &mut Recovery, job: Job, project: &Arc<Project>) -> Result<Done> {
    if let Job::Sketch {
        cells,
        start,
        repeats,
        next_id,
    } = job
    {
        return Ok(Done::Sketch(crate::score::sketch(
            project, next_id, start, &cells, repeats,
        )?));
    }
    if let Job::Extension(task) = job {
        return Ok(Done::Extension(task.run(project, &root.join("extensions"))));
    }
    if let Job::PrepareSource(source, ticket) = job {
        let result = directory(root).and_then(|_| source.load(root, project, &ticket));
        return Ok(Done::PreparedSource(ticket, result));
    }
    if let Job::Melody {
        clip,
        next_id,
        snap,
        implicit,
    } = job
    {
        return Ok(Done::Melody {
            result: cadence_audio::melody::plan(project, next_id, clip, snap),
            selection: implicit.then_some(clip),
        });
    }
    if let Job::Listen {
        start,
        beats,
        audio,
        variation,
    } = job
    {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let report = cadence_audio::listen(project, start, beats, audio)?;
        let mut answer = serde_json::json!({"analysis":report.analysis,
            "variation":variation.map(|(side,label)|serde_json::json!({"side":side,"label":label}))});
        if let Some(wav) = report.wav {
            answer["wav_base64"] = STANDARD.encode(wav).into();
        }
        return Ok(Done::Heard(answer));
    }
    let projects = root.join("projects");
    let imports = root.join("imports");
    let exports = root.join("exports");
    let patches = root.join("patches");
    for path in [root, &projects, &imports, &exports, &patches] {
        directory(path)?;
    }
    match job {
        Job::Sketch { .. }
        | Job::Extension(_)
        | Job::PrepareSource(..)
        | Job::Listen { .. }
        | Job::Melody { .. } => {
            unreachable!()
        }
        Job::Files => {
            let recovery_slots = recovery::slots(root);
            Ok(Done::Files(Catalog {
                root: root.to_owned(),
                projects: list(&projects, &["cadence"])?,
                patches: list(&patches, &["cadence-patch"])?,
                imports: list(&imports, source::EXTENSIONS)?,
                exports: list(&exports, &["wav", "flac", "mid", "zip"])?,
                recovery: !recovery_slots.is_empty(),
                recovery_slots,
            }))
        }
        Job::PrintComp { clip, next_id } => {
            let (project, id) = crate::takes::print(root, project, clip, next_id)?;
            Ok(Done::Printed(project, id))
        }
        Job::Open(name) => {
            let path = named_file(&projects, &name, "cadence")?;
            let saved = Saved::read(&path)?;
            Ok(Done::Opened(load(&path)?, Origin::Managed(saved)))
        }
        Job::OpenPath(path) => {
            let path = path
                .canonicalize()
                .with_context(|| format!("Can't find {}", path.display()))?;
            let saved = Saved::read(&path)?;
            Ok(Done::Opened(load(&path)?, Origin::Managed(saved)))
        }
        Job::SavePath {
            path,
            overwrite,
            expected,
        } => save_project(root, project, path, overwrite, expected),
        Job::ExportPath {
            path,
            plan,
            overwrite,
        } => {
            let parent = path.parent().context("Choose an export folder")?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .context("Invalid file name")?;
            plan.run(project, parent, name, overwrite)
        }
        Job::Recover(slot) => Ok(Done::Opened(
            recovery::load_slot(root, slot)?,
            Origin::Copy(None),
        )),
        Job::Backup => Ok(Done::BackedUp(recovery.backup(root, project)?)),
        Job::Save {
            name,
            overwrite,
            expected,
        } => {
            let path = match &expected {
                Some(bound) => bound.path.clone(),
                None => named_file(&projects, &name, "cadence")?,
            };
            save_project(root, project, path, overwrite, expected)
        }
        Job::SavePatch {
            name,
            track,
            overwrite,
        } => {
            let path = named_file(&patches, &name, "cadence-patch")?;
            let t = project.track(track).context("No such track")?;
            let sound = Sound {
                version: FORMAT_VERSION,
                name: name.trim_end_matches(".cadence-patch").into(),
                patch: Patch {
                    sample: if t.plays_samples() {
                        project.sampler(t).cloned()
                    } else {
                        t.patch.sample.clone()
                    },
                    ..t.patch.clone()
                },
                inserts: t.inserts.clone(),
                plugins: t.plugins.clone(),
                reverb: t.reverb,
                delay: t.delay,
            };
            atomic(&path, overwrite, |f| {
                media::gather(&path, sound.patch.sample.iter())?;
                let mut buf = BufWriter::new(f.as_file_mut());
                serde_json::to_writer(&mut buf, &sound)?;
                buf.flush()?;
                Ok(())
            })?;
            let sidecar = sound
                .patch
                .sample
                .as_ref()
                .is_some_and(|s| s.disk.is_some())
                .then(|| media::folder(&path));
            Ok(Done::PatchSaved(path, sidecar))
        }
        Job::RecallPatch {
            name,
            track,
            propose,
        } => {
            let path = named_file(&patches, &name, "cadence-patch")?;
            check_input(&path)?;
            let mut sound: Sound = serde_json::from_slice(&fs::read(&path)?)?;
            ensure!(sound.version == FORMAT_VERSION, "Unsupported sound version");
            check_name(&sound.name)?;
            sound.patch.validate()?;
            media::open_patch(&path, &mut sound)?;
            validate_plugins(&sound.plugins)?;
            Ok(Done::PatchLoaded(Box::new(sound), track, propose))
        }
        Job::Export {
            name,
            plan,
            overwrite,
        } => plan.run(project, &exports, &name, overwrite),
        Job::Import {
            source,
            sampler,
            track,
            beat,
            next_id,
        } => source::import(root, project, source, track, beat, next_id, sampler),
        Job::StackSources {
            sources,
            beat,
            next_id,
        } => source::stack(root, project, sources, beat, next_id),
        Job::Drop {
            path,
            beat,
            next_id,
        } => {
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cadence"))
            {
                let project = load(&path)?;
                let suggested = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .filter(|&stem| {
                        stem != project.name
                            && !stem.ends_with(".cadence")
                            && check_stem(stem).is_ok()
                    })
                    .map(str::to_owned);
                Ok(Done::Opened(project, Origin::Copy(suggested)))
            } else {
                source::import(
                    root,
                    project,
                    Source::Chosen(path),
                    None,
                    beat,
                    next_id,
                    false,
                )
            }
        }
    }
}

pub fn input_fixture(name: &str) -> Result<Arc<Sample>> {
    let root = home();
    let path = named_file(&root.join("imports"), name, "wav")?;
    let file = File::open(path)?;
    Ok(media::read_wav(&root, file, name, 0, &source::Progress::default())?.sample)
}

pub fn take_writer(name: &str, rate: u32) -> Result<cadence_audio::MediaWriter> {
    let root = home();
    directory(&root)?;
    let imports = root.join("imports");
    directory(&imports)?;
    cadence_audio::MediaWriter::recording(&imports, rate, name)
}

fn sample_track(song: &Project, id: u64, name: String) -> Track {
    Track {
        id,
        name,
        color: (song.tracks.len() % COLOR_COUNT as usize) as u8,
        gain: 0.8,
        reverb: 0.,
        patch: Patch {
            instrument: Instrument::Sampler,
            tone: 1.,
            sustain: 1.,
            attack: 0.,
            decay: 0.,
            release: 0.01,
            fm: 0.,
            motion: 0.,
            width: 1.,
            ..Patch::default()
        },
        ..Track::default()
    }
}

pub fn add_sample(
    project: &Project,
    sample: Arc<Sample>,
    track: Option<u64>,
    beat: f64,
    next_id: u64,
) -> Result<(Project, u64)> {
    let mut song = project.clone();
    let id = next_id.max(song.next_id());
    let focus = insert_sample(&mut song, project, sample, track, beat, id)?;
    song.reconcile_sources(project);
    song.validate()?;
    Ok((song, focus))
}

fn insert_sample(
    song: &mut Project,
    project: &Project,
    sample: Arc<Sample>,
    track: Option<u64>,
    beat: f64,
    mut id: u64,
) -> Result<u64> {
    let span = song.beat_span(beat, sample.seconds());
    ensure!(span >= MIN_BEAT, "The audio file is too short to play");
    let name: String = sample.name.chars().take(56).collect();
    if track.is_none() {
        song.tracks.push(sample_track(song, id, name.clone()));
        id += 1;
    }
    let source = song
        .media
        .iter()
        .find(|m| Arc::ptr_eq(&m.sample, &sample))
        .map(|m| m.id);
    let t = song.track_mut(track.unwrap_or(id - 1))?;
    let focus = t.id;
    t.clips.push(Clip {
        id,
        name,
        start: beat,
        length: span,
        audio: Some(AudioRegion {
            source: source.unwrap_or(id + 1),
            ..Default::default()
        }),
        ..Clip::default()
    });
    t.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
    if source.is_none() {
        song.media.push(Media { id: id + 1, sample });
    }
    let previous_end = song.loop_end;
    song.extend_to(beat + span);
    if project.media.is_empty()
        && project.note_count() == 0
        && project.loop_start == 0.
        && project.loop_end == 16.
        && beat + span > 16.
    {
        song.loop_end = previous_end.max(beat + span);
    }
    Ok(focus)
}
