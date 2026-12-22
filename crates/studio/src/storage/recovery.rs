use super::*;
use std::fs::TryLockError;
use std::io::Read;
use std::time::SystemTime;

const LIMIT: u8 = 16;

#[derive(Clone, Debug, Serialize)]
pub struct RecoverySlot {
    pub slot: u8,
    pub modified: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Default)]
pub struct Recovery {
    lease: Option<(u8, File)>,
}

fn path(root: &Path, slot: u8) -> PathBuf {
    root.join(if slot == 1 {
        "Last session.cadence".to_owned()
    } else {
        format!("Last session {slot}.cadence")
    })
}

pub(super) fn lock_file(path: &Path) -> Result<File> {
    if let Ok(meta) = path.symlink_metadata() {
        ensure!(meta.is_file(), "Unsafe lock path: {}", path.display());
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    ensure!(file.metadata()?.is_file(), "Not a regular lock file");
    Ok(file)
}

impl Recovery {
    fn acquire(&mut self, root: &Path) -> Result<u8> {
        if let Some((slot, _)) = self.lease {
            return Ok(slot);
        }
        for slot in 1..=LIMIT {
            let lock = lock_file(&root.join(format!(".recovery-{slot}.lock")))?;
            match lock.try_lock() {
                Ok(()) => {
                    self.lease = Some((slot, lock));
                    return Ok(slot);
                }
                Err(TryLockError::WouldBlock) => continue,
                Err(TryLockError::Error(err)) => return Err(err.into()),
            }
        }
        bail!("All recovery slots are in use. Save your song with Ctrl S.")
    }

    pub(super) fn backup(&mut self, root: &Path, project: &Project) -> Result<Vec<RecoverySlot>> {
        let slot = self.acquire(root)?;
        let file = path(root, slot);
        if let Ok(meta) = file.symlink_metadata() {
            ensure!(meta.is_file(), "Unsafe recovery path");
        }
        save(project, &file, true)?;
        Ok(slots(root))
    }
}

pub(super) fn load_slot(root: &Path, slot: u8) -> Result<Project> {
    ensure!((1..=LIMIT).contains(&slot), "Unknown recovery slot");
    load(&path(root, slot))
}

fn title(path: &Path) -> Option<String> {
    let mut header = [0; 512];
    let count = File::open(path).ok()?.read(&mut header).ok()?;
    let header = String::from_utf8_lossy(&header[..count]);
    let (_, value) = header.split_once(",\"name\":")?;
    let name = String::deserialize(&mut serde_json::Deserializer::from_str(value)).ok()?;
    check_name(&name).ok()?;
    Some(name)
}

pub(super) fn slots(root: &Path) -> Vec<RecoverySlot> {
    let mut slots = (1..=LIMIT)
        .filter_map(|slot| {
            let path = path(root, slot);
            let meta = path.symlink_metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let modified = meta
                .modified()
                .ok()?
                .duration_since(SystemTime::UNIX_EPOCH)
                .ok()?;
            Some(RecoverySlot {
                slot,
                modified: modified.as_millis() as u64,
                name: title(&path),
            })
        })
        .collect::<Vec<_>>();
    slots.sort_by_key(|slot| std::cmp::Reverse(slot.modified));
    slots
}
