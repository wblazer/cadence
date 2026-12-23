//! What Cadence last wrote to a score, kept in its own folder. It lets a score that was saved from an
//! older copy while Cadence was closed be told from one that was edited.
use super::disk;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STEPS: usize = 32;
const BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Past {
    pub text: String,
    pub hand: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Memory {
    path: PathBuf,
    pub now: String,
    /// The text before each of the latest changes, newest first.
    pub past: Vec<Past>,
}

fn place(dir: &Path, score: &Path) -> PathBuf {
    let hash = score
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
        });
    dir.join(format!("{hash:016x}.json"))
}

pub fn recall(dir: &Path, score: &Path) -> Option<Memory> {
    let memory: Memory = serde_json::from_slice(&fs::read(place(dir, score)).ok()?).ok()?;
    (memory.path == score).then_some(memory)
}

pub fn keep<'a>(
    dir: &Path,
    score: &Path,
    now: &str,
    past: impl Iterator<Item = (&'a str, bool)>,
) -> Result<()> {
    crate::storage::directory(dir)?;
    let mut room = BYTES.saturating_sub(now.len());
    let past = past
        .take(STEPS)
        .map_while(|(text, hand)| {
            room = room.checked_sub(text.len())?;
            Some(Past {
                text: text.into(),
                hand,
            })
        })
        .collect();
    let memory = Memory {
        path: score.into(),
        now: now.into(),
        past,
    };
    disk::put(&place(dir, score), &serde_json::to_vec(&memory)?)
}
