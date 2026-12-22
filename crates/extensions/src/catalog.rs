use crate::Script;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

#[cfg(unix)]
mod files;

#[cfg(all(test, target_os = "linux"))]
mod tests;

pub const TEMPLATE: &str = include_str!("../examples/afterglow.cadenza");

const STOCK: &[&str] = &[
    include_str!("../builtins/glass-trail.cadenza"),
    include_str!("../builtins/pocket-press.cadenza"),
    include_str!("../builtins/chord-loom.cadenza"),
    include_str!("../builtins/seed-bank.cadenza"),
    include_str!("../builtins/orbit.cadenza"),
    include_str!("../builtins/gravity-roll.cadenza"),
];

#[derive(Clone)]
pub struct Entry {
    pub script: Arc<Script>,
    pub file: Option<String>,
    pub has_previous: bool,
}

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub file: String,
    pub error: String,
}

pub struct Catalog {
    pub entries: Vec<Entry>,
    pub issues: Vec<Diagnostic>,
    pub duplicates: BTreeSet<String>,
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
                    has_previous: false,
                })
                .collect(),
            issues: vec![],
            duplicates: BTreeSet::new(),
        }
    }
}

impl Catalog {
    pub fn managed(path: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
            let dir = files::folder(path, true)
                .context("Use a real, writable extensions folder, not a link")?;
            Ok(Self::load(&dir)?.0)
        }
        #[cfg(not(unix))]
        anyhow::bail!("Local extension discovery currently requires Unix")
    }

    pub fn get(&self, id: &str) -> Result<&Entry> {
        self.entries
            .iter()
            .find(|e| e.script.manifest.id == id)
            .context("Extension not found. Refresh extensions and check the ID and diagnostics.")
    }

    pub fn refresh(path: &Path) -> Self {
        #[cfg(unix)]
        let result = files::refresh(path);
        #[cfg(not(unix))]
        let result: Result<Self> = Err(anyhow::anyhow!(
            "Local extension discovery currently requires Unix"
        ));
        result.unwrap_or_else(|error| Self {
            issues: vec![Diagnostic {
                file: "extensions".into(),
                error: format!("{error:#}"),
            }],
            ..Self::default()
        })
    }

    #[cfg(unix)]
    fn load(dir: &rustix::fd::OwnedFd) -> Result<(Self, files::Usage)> {
        let mut catalog = Self::default();
        let mut installed: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        let usage = files::scan(dir, |file, source| {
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
                        has_previous: files::previous_number(dir, &script.manifest.id)
                            .is_ok_and(|n| n > 0),
                        script: Arc::new(script),
                        file: Some(file),
                    }),
                Err(error) => catalog.issues.push(Diagnostic {
                    file,
                    error: format!("{error:#}"),
                }),
            }
        })?;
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
                catalog.duplicates.insert(id);
            }
        }
        Ok((catalog, usage))
    }
}

#[cfg(unix)]
pub use files::{previous, read_drop};

#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
pub use files::install;

#[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
pub fn install(_: &Path, _: &str, _: Option<&Entry>) -> Result<Catalog> {
    anyhow::bail!("Atomic extension installation is not available on this platform")
}

#[cfg(not(unix))]
pub fn read_drop(_: &Path) -> Result<String> {
    anyhow::bail!("Local extension discovery currently requires Unix")
}

#[cfg(not(unix))]
pub fn previous(_: &Path, _: &Entry) -> Result<String> {
    anyhow::bail!("Local extension discovery currently requires Unix")
}
