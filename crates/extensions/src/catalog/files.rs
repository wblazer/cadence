use super::{Catalog, Entry};
use crate::{MAX_BYTES, Script};
use anyhow::{Context, Result, ensure};
use rustix::{
    fd::OwnedFd,
    fs::{AtFlags, Dir, FileType, Mode, OFlags, mkdirat, open, openat, statat},
    io::Errno,
};
use std::{ffi::OsStr, fs::File, io::Read, os::unix::fs::MetadataExt, path::Path};

const MAX_FILES: usize = 512;
const MAX_TOTAL: usize = 4 * 1024 * 1024;

fn flags() -> OFlags {
    OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY
}

fn folder_at(parent: &OwnedFd, name: &OsStr, create: bool) -> rustix::io::Result<OwnedFd> {
    let get = || openat(parent, name, flags() | OFlags::DIRECTORY, Mode::empty());
    match get() {
        Err(Errno::NOENT) if create => match mkdirat(parent, name, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => get(),
            Err(e) => Err(e),
        },
        result => result,
    }
}

pub(super) fn folder(path: &Path, create: bool) -> rustix::io::Result<OwnedFd> {
    let mut dir = open(".", flags() | OFlags::DIRECTORY, Mode::empty())?;
    for component in path.components() {
        dir = folder_at(&dir, component.as_os_str(), create)?;
    }
    Ok(dir)
}

fn read(dir: &OwnedFd, name: &OsStr) -> Result<String> {
    let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    ensure!(
        FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile && stat.st_nlink == 1,
        "Use a regular file, not a link or device"
    );
    let file = File::from(openat(dir, name, flags(), Mode::empty())?);
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "Not a regular extension file"
    );
    ensure!(meta.len() <= MAX_BYTES as u64, "Source exceeds 64 KiB");
    let mut buf = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut buf)?;
    ensure!(buf.len() <= MAX_BYTES, "Source exceeds 64 KiB");
    String::from_utf8(buf).context("Expected UTF-8")
}

pub fn read_drop(path: &Path) -> Result<String> {
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cadenza")),
        "Drop a .cadenza file"
    );
    let dir = folder(path.parent().context("Missing folder")?, false)
        .context("Drop a local file from a real folder, not a link")?;
    read(&dir, path.file_name().context("Missing filename")?)
}

pub(super) fn refresh(path: &Path) -> Result<Catalog> {
    match folder(path, false) {
        Ok(dir) => Ok(Catalog::load(&dir)?.0),
        Err(Errno::NOENT) => Ok(Catalog::default()),
        Err(e) => Err(e).context("Use a real, readable extensions folder, not a link"),
    }
}

#[derive(Default)]
pub(super) struct Usage {
    files: usize,
    total: usize,
    entries: usize,
}

impl Usage {
    fn check(&self) -> Result<()> {
        ensure!(
            self.entries <= 8192,
            "Too many directory entries; keep extensions separate from other files"
        );
        ensure!(
            self.files <= MAX_FILES,
            "More than 512 extensions; move unused scripts outside this folder"
        );
        ensure!(
            self.total <= MAX_TOTAL,
            "Extension sources exceed 4 MiB; move unused scripts outside this folder"
        );
        Ok(())
    }
}

pub(super) fn scan(dir: &OwnedFd, mut visit: impl FnMut(String, Result<String>)) -> Result<Usage> {
    let mut usage = Usage::default();
    let mut names = Vec::new();
    for entry in Dir::read_from(dir)? {
        usage.entries += 1;
        usage.check()?;
        let entry = entry?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if name.starts_with('.')
            || !name.ends_with(".cadenza")
            || name.chars().any(char::is_control)
        {
            continue;
        }
        usage.files += 1;
        usage.check()?;
        names.push(name.to_owned());
    }
    names.sort();
    for name in names {
        let source = read(dir, name.as_ref());
        if let Ok(s) = &source {
            usage.total += s.len();
            usage.check()?;
        }
        visit(name, source);
    }
    Ok(usage)
}

fn history(dir: &OwnedFd, id: &str, create: bool) -> rustix::io::Result<OwnedFd> {
    let versions = folder_at(dir, ".versions".as_ref(), create)?;
    folder_at(&versions, id.as_ref(), create)
}

pub(super) fn previous_number(dir: &OwnedFd, id: &str) -> Result<u64> {
    let mut latest = 0;
    let archive = history(dir, id, false)?;
    for entry in Dir::read_from(&archive)? {
        if let Ok(name) = entry?.file_name().to_str()
            && let Ok(n) = name.parse::<u64>()
        {
            latest = latest.max(n);
        }
    }
    Ok(latest)
}

pub fn previous(path: &Path, entry: &Entry) -> Result<String> {
    let dir = folder(path, false)?;
    let id = Script::parse(entry.script.source.clone())?.manifest.id;
    let n = previous_number(&dir, &id).context("No previous version here")?;
    let archive = history(&dir, &id, false)?;
    let script = Script::parse(read(&archive, n.to_string().as_ref())?)?;
    ensure!(
        script.manifest.id == id,
        "Previous version has a different ID"
    );
    Ok(script.source)
}

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
pub fn install(path: &Path, source: &str, expected: Option<&Entry>) -> Result<Catalog> {
    use rustix::fs::{FlockOperation, RenameFlags, flock, fsync, renameat_with, unlinkat};
    use std::io::Write;

    let id = Script::parse(source.to_owned())?.manifest.id;
    ensure!(
        !id.starts_with("cadence."),
        "Clone a built-in with your own ID"
    );
    let dir = folder(path, true).context("Use a real, writable extensions folder, not a link")?;
    flock(&dir, FlockOperation::NonBlockingLockExclusive)
        .context("Another install is in progress")?;
    let (catalog, mut usage) = Catalog::load(&dir)?;
    ensure!(
        !catalog.duplicates.contains(&id),
        "Duplicate ID {id}. Make a copy with a new ID"
    );
    let (name, mode) = match (catalog.get(&id).ok(), expected) {
        (Some(current), Some(old))
            if current.file == old.file && current.script.source == old.script.source =>
        {
            usage.total -= current.script.source.len();
            (
                current.file.clone().context("Cannot replace a built-in")?,
                RenameFlags::EXCHANGE,
            )
        }
        (None, None) => {
            usage.files += 1;
            usage.entries += 1;
            (format!("{id}.cadenza"), RenameFlags::NOREPLACE)
        }
        _ => anyhow::bail!("The installed tool changed. Refresh and review it again"),
    };
    if matches!(
        statat(&dir, ".versions", AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    ) {
        usage.entries += 1;
    }
    usage.total += source.len();
    usage.check()?;

    let archive = history(&dir, &id, true).context("Can't open local version history")?;
    let number = previous_number(&dir, &id)?
        .checked_add(1)
        .context("Version history full")?
        .to_string();
    let mut file = File::from(openat(
        &archive,
        &number,
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::RUSR | Mode::WUSR,
    )?);
    let swap = || renameat_with(&archive, &number, &dir, &name, mode);
    let publish = (|| -> Result<()> {
        file.write_all(source.as_bytes())?;
        file.sync_all()?;
        if let Some(old) = expected {
            ensure!(
                read(&dir, name.as_ref())? == old.script.source,
                "File changed during update. Refresh and review it again"
            );
        }
        swap().with_context(|| {
            format!("Can't publish {name}. Check for a filename conflict or make a copy")
        })?;
        Ok(())
    })();
    if let Err(error) = publish {
        let _ = unlinkat(&archive, &number, AtFlags::empty());
        return Err(error);
    }
    if let Some(old) = expected
        && !read(&archive, number.as_ref()).is_ok_and(|saved| saved == old.script.source)
    {
        swap().context("File changed during update. Check the preserved file in .versions")?;
        let _ = unlinkat(&archive, &number, AtFlags::empty());
        anyhow::bail!("File changed during update. Refresh and review it again");
    }
    fsync(&archive)?;
    fsync(&dir)?;
    Ok(Catalog::load(&dir)?.0)
}
