//! Reads and replaces the score file without ever losing somebody else's save.
use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{CWD, Mode, OFlags, RenameFlags, open, renameat_with};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

const LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp([i64; 7]);

impl Stamp {
    fn of(m: &fs::Metadata) -> Self {
        Self([
            m.dev() as i64,
            m.ino() as i64,
            m.len() as i64,
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        ])
    }

    /// Old enough that another write would carry a different time. File clocks tick in milliseconds.
    pub fn settled(&self) -> bool {
        let at = Duration::new(self.0[3].max(0) as u64, self.0[4] as u32);
        SystemTime::now()
            .duration_since(UNIX_EPOCH + at)
            .map_or(true, |age| age > Duration::from_millis(20))
    }

    pub fn read(path: &Path) -> Option<Self> {
        path.symlink_metadata().ok().map(|m| Self::of(&m))
    }
}

fn text(file: &mut File) -> Result<String> {
    let mut out = String::new();
    file.rewind()?;
    file.take(LIMIT + 1)
        .read_to_string(&mut out)
        .context("Use UTF-8 text")?;
    ensure!(out.len() as u64 <= LIMIT, "The score exceeds 8 MiB");
    Ok(out)
}

fn regular(path: &Path) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let file = File::from(
        open(path, flags, Mode::empty())
            .with_context(|| format!("Can't open {}", path.display()))?,
    );
    ensure!(
        file.metadata()?.is_file(),
        "Use a regular file, not a link or folder: {}",
        path.display()
    );
    Ok(file)
}

pub fn read(path: &Path) -> Result<(String, Stamp)> {
    let mut file = regular(path)?;
    let stamp = Stamp::of(&file.metadata()?);
    let text = text(&mut file)?;
    ensure!(
        Stamp::of(&file.metadata()?) == stamp,
        "The score is still being written"
    );
    Ok((text, stamp))
}

fn draft(path: &Path, text: &str, mode: u32) -> Result<NamedTempFile> {
    let dir = path.parent().context("Missing parent folder")?;
    let mut temp = tempfile::Builder::new()
        .prefix(".cadence-")
        .suffix(".score~")
        .tempfile_in(dir)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

pub fn create(path: &Path, text: &str) -> Result<Stamp> {
    draft(path, text, 0o644)?
        .persist_noclobber(path)
        .map_err(|e| e.error)
        .with_context(|| format!("Can't create {}", path.display()))?;
    File::open(path.parent().context("Missing parent folder")?)?.sync_all()?;
    Stamp::read(path).context("The new score disappeared")
}

/// The file a save replaced, watched for a moment in case an editor was still writing into it.
pub struct Displaced {
    file: File,
    stamp: Stamp,
    polls: u8,
}

pub enum Swap {
    Done(Stamp, Displaced),
    /// Someone saved in between. Nothing was written.
    Competing,
}

pub fn replace(path: &Path, expected: &str, new: &str) -> Result<Swap> {
    let mut file = regular(path)?;
    if text(&mut file)? != expected {
        return Ok(Swap::Competing);
    }
    let temp = draft(path, new, file.metadata()?.permissions().mode() & 0o777)?;
    let swap = || renameat_with(CWD, temp.path(), CWD, path, RenameFlags::EXCHANGE);
    if let Err(e) = swap() {
        if e == rustix::io::Errno::INVAL || e == rustix::io::Errno::NOSYS {
            bail!("This folder can't swap files safely. Keep the score on a local disk");
        }
        return Err(e).context("Can't save the score");
    }
    // The temp path now names whatever was there at that instant, not what we read earlier.
    let mut displaced = regular(temp.path());
    let intact = displaced
        .as_mut()
        .is_ok_and(|f| text(f).is_ok_and(|t| t == expected));
    if !intact {
        swap().context("Can't restore a competing save")?;
        if fs::read(temp.path()).ok().as_deref() != Some(new.as_bytes()) {
            let (_, kept) = temp.keep().context("Can't keep a competing save")?;
            bail!(
                "Two programs saved at once. The other text is in {}",
                kept.display()
            );
        }
        return Ok(Swap::Competing);
    }
    let file = displaced?;
    let stamp = Stamp::read(path).context("The score disappeared")?;
    File::open(path.parent().context("Missing parent folder")?)?.sync_all()?;
    drop(temp);
    let was = Stamp::of(&file.metadata()?);
    Ok(Swap::Done(
        stamp,
        Displaced {
            file,
            stamp: was,
            polls: 0,
        },
    ))
}

impl Displaced {
    /// Late text written into the old file, once it stops growing.
    pub fn late(&mut self) -> Option<String> {
        self.polls += 1;
        let now = Stamp::of(&self.file.metadata().ok()?);
        if now == self.stamp {
            return None;
        }
        text(&mut self.file).ok().filter(|t| {
            let last = t.lines().rev().find(|l| {
                let l = l.trim_start();
                !l.is_empty() && !l.starts_with('#')
            });
            last.is_some_and(|l| l.split_whitespace().next() == Some("end"))
        })
    }

    pub fn expired(&self) -> bool {
        self.polls > 30
    }
}

/// Puts text beside the score under a name nobody uses.
pub fn aside(path: &Path, label: &str, text: &str) -> Result<PathBuf> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Invalid score name")?;
    for n in 1..1000 {
        let other = path.with_file_name(format!("{stem} ({label} {n}).score"));
        if other.symlink_metadata().is_ok() {
            continue;
        }
        create(&other, text)?;
        return Ok(other);
    }
    bail!("Too many set-aside scores next to {}", path.display())
}

/// Moves a file beside the score under a name nobody uses.
pub fn move_aside(file: &Path, score: &Path, label: &str) -> Result<PathBuf> {
    let stem = score
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Invalid score name")?;
    for n in 1..1000 {
        let other = score.with_file_name(format!("{stem} ({label} {n}).cadence"));
        match renameat_with(CWD, file, CWD, &other, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(other),
            Err(rustix::io::Errno::EXIST) => continue,
            Err(e) => return Err(e).with_context(|| format!("Can't move {}", file.display())),
        }
    }
    bail!("Too many set-aside files next to {}", score.display())
}

/// Replaces a private file in one step.
pub fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("Missing parent folder")?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.persist(path)?;
    Ok(())
}
