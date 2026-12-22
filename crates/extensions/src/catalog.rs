use crate::{MAX_BYTES, Script};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::BTreeMap, path::Path, sync::Arc};

const STOCK: &[&str] = &[
    include_str!("../builtins/glass-trail.cadenza"),
    include_str!("../builtins/pocket-press.cadenza"),
    include_str!("../builtins/chord-loom.cadenza"),
    include_str!("../builtins/seed-bank.cadenza"),
    include_str!("../builtins/orbit.cadenza"),
    include_str!("../builtins/gravity-roll.cadenza"),
];

pub struct Entry {
    pub script: Arc<Script>,
    pub file: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub file: String,
    pub error: String,
}

pub struct Catalog {
    pub entries: Vec<Entry>,
    pub issues: Vec<Diagnostic>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            entries: STOCK
                .iter()
                .map(|source| Entry {
                    script: Arc::new(
                        Script::parse((*source).into()).expect("Invalid factory extension"),
                    ),
                    file: None,
                })
                .collect(),
            issues: vec![],
        }
    }
}

impl Catalog {
    pub fn get(&self, id: &str) -> Result<&Entry> {
        self.entries
            .iter()
            .find(|e| e.script.manifest.id == id)
            .context("Extension not found. Refresh extensions and check the ID and diagnostics.")
    }

    pub fn refresh(path: &Path) -> Self {
        let mut catalog = Self::default();
        let mut installed: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        let result = scan(path, |file, source| {
            let parsed = source.and_then(Script::parse).and_then(|script| {
                ensure!(
                    !script.manifest.id.starts_with("cadence."),
                    "The cadence publisher is reserved"
                );
                Ok(script)
            });
            match parsed {
                Ok(script) => installed
                    .entry(script.manifest.id.clone())
                    .or_default()
                    .push(Entry {
                        script: Arc::new(script),
                        file: Some(file),
                    }),
                Err(error) => catalog.issues.push(Diagnostic {
                    file,
                    error: format!("{error:#}"),
                }),
            }
        });
        if let Err(error) = result {
            catalog.issues.push(Diagnostic {
                file: "extensions".into(),
                error: format!("{error:#}"),
            });
            return catalog;
        }
        for (id, mut entries) in installed {
            if entries.len() == 1 {
                catalog.entries.push(entries.pop().unwrap());
            } else {
                for e in entries {
                    catalog.issues.push(Diagnostic {
                        file: e.file.unwrap(),
                        error: format!("Duplicate extension ID {id}; give each file a unique ID"),
                    });
                }
            }
        }
        catalog
    }
}

#[cfg(unix)]
fn scan(dir: &Path, mut visit: impl FnMut(String, Result<String>)) -> Result<()> {
    use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, open, openat, statat};
    use std::{fs::File, io::Read, os::unix::fs::MetadataExt};
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let fd = match open(dir, flags | OFlags::DIRECTORY, Mode::empty()) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Ok(()),
        Err(e) => return Err(e).context("Use a real, readable extensions folder, not a link"),
    };
    let mut names = Vec::new();
    for (index, entry) in Dir::read_from(&fd)?.enumerate() {
        ensure!(
            index < 8192,
            "Too many directory entries; keep extensions separate from other files"
        );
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
        ensure!(
            names.len() < 512,
            "More than 512 extensions; move unused scripts outside this folder"
        );
        names.push(name.to_owned());
    }
    names.sort();
    let mut bytes = 0;
    for name in names {
        let read = || -> Result<String> {
            let stat = statat(&fd, &name, AtFlags::SYMLINK_NOFOLLOW)?;
            ensure!(
                FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
                    && stat.st_nlink == 1,
                "Use a regular file, not a link or device"
            );
            let file = File::from(openat(&fd, &name, flags | OFlags::NOCTTY, Mode::empty())?);
            let meta = file.metadata()?;
            ensure!(
                meta.is_file() && meta.nlink() == 1,
                "Not a regular extension file"
            );
            ensure!(meta.len() <= MAX_BYTES as u64, "Source exceeds 64 KiB");
            let mut buf = Vec::new();
            file.take(MAX_BYTES as u64 + 1).read_to_end(&mut buf)?;
            String::from_utf8(buf).context("Expected UTF-8")
        };
        let source = read();
        if let Ok(s) = &source {
            bytes += s.len();
            ensure!(
                bytes <= 4 * 1024 * 1024,
                "Extension sources exceed 4 MiB; move unused scripts outside this folder"
            );
        }
        visit(name, source);
    }
    Ok(())
}

#[cfg(not(unix))]
fn scan(_: &Path, _: impl FnMut(String, Result<String>)) -> Result<()> {
    anyhow::bail!("Local extension discovery currently requires Unix")
}
