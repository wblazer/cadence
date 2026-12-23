//! The session beside a score, and the mark that ties the two together. The mark sits on the score's
//! `studio` line and at the end of that session's name, so it survives being opened and saved there.
use super::{disk, short};
use crate::storage;
use anyhow::{Context, Result};
use cadence_core::*;
use std::{
    collections::HashSet,
    hash::{BuildHasher, RandomState},
    path::{Path, PathBuf},
    sync::Arc,
};

const TIE: &str = " · studio ";

pub fn path(score: &Path) -> PathBuf {
    let mut name = score.as_os_str().to_owned();
    name.push(".cadence");
    name.into()
}

pub fn new_mark() -> String {
    format!(
        "{:08x}",
        RandomState::new().hash_one(std::process::id()) as u32
    )
}

pub struct Studio {
    pub song: Arc<Project>,
    pub mark: Option<String>,
}

pub fn load(score: &Path) -> Result<Option<Studio>> {
    let path = path(score);
    if path.symlink_metadata().is_err() {
        return Ok(None);
    }
    let song = storage::load(&path).with_context(|| format!("Can't read {}", path.display()))?;
    let mark = song.name.rsplit_once(TIE).map(|(_, mark)| mark.to_owned());
    Ok(Some(Studio {
        song: Arc::new(song),
        mark,
    }))
}

pub fn save(score: &Path, song: &Project, mark: &str, overwrite: bool) -> Result<()> {
    let title = song.name.split(TIE).next().unwrap_or_default();
    let title: String = title.chars().take(40).collect();
    let song = Project {
        name: format!("{}{TIE}{mark}", title.trim_end()),
        ..song.clone()
    };
    storage::save(&song, &path(score), overwrite)
}

/// Puts a studio file that doesn't belong here out of the way, without losing it.
pub fn set_aside(score: &Path) -> Result<PathBuf> {
    disk::move_aside(&path(score), score, "other studio")
}

/// Why a studio file can't be used with a score that asks for `wanted`.
pub fn mismatch(score: &Path, line: usize, wanted: &str, found: Option<&Studio>) -> Option<String> {
    let file = short(&path(score));
    match found {
        Some(s) if s.mark.as_deref() == Some(wanted) => None,
        Some(_) => Some(format!(
            "line {line}: {file} isn't the studio file this score was saved with (studio {wanted}). Put the right one beside it, or delete line {line} to use this one"
        )),
        None => Some(format!(
            "line {line}: {file} is missing. It holds this score's sounds, effects, automation, expression or recordings. Put it back beside the score, or delete line {line} to open only what the text says"
        )),
    }
}

fn unstated(c: &Clip) -> Option<String> {
    if c.audio.is_some() {
        return Some("recording".into());
    }
    if c.takes.is_some() {
        return Some("takes".into());
    }
    (!c.performance.is_empty()).then(|| format!("{} expression points", c.performance.len()))
}

fn rigged(t: &Track) -> Option<&'static str> {
    if !t.plugins.is_empty() {
        Some("plug-ins")
    } else if !t.inserts.is_empty() {
        Some("effects")
    } else if !t.automation.is_empty() {
        Some("automation")
    } else if t.routing != Default::default() {
        Some("routing")
    } else {
        None
    }
}

fn clips(p: &Project) -> impl Iterator<Item = &Clip> {
    p.tracks.iter().flat_map(|t| &t.clips)
}

/// What `from` held beyond the text that `to` no longer has.
pub fn left_out(from: &Project, to: &Project) -> Vec<String> {
    let mut out = vec![];
    for t in &from.tracks {
        if to.track(t.id).is_none()
            && let Some(what) = rigged(t)
        {
            out.push(format!("track {} “{}” and its {what}", t.id, t.name));
        }
    }
    for c in clips(from) {
        let Some(what) = unstated(c) else { continue };
        match to.clip(c.id) {
            None => out.push(format!("clip {} “{}” and its {what}", c.id, c.name)),
            Some((_, now)) if now.performance.len() < c.performance.len() => out.push(format!(
                "{} of clip {} “{}”'s {what}",
                c.performance.len() - now.performance.len(),
                c.id,
                c.name
            )),
            _ => {}
        }
    }
    out
}

/// A track or clip that seems to have been given a new ID, which would cost it all that text can't say.
pub fn renumbered(from: &Project, to: &Project) -> Option<String> {
    let known: HashSet<u64> = from
        .tracks
        .iter()
        .map(|t| t.id)
        .chain(clips(from).map(|c| c.id))
        .collect();
    let alike = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let say = |kind: &str, old: u64, new: u64, name: &str, what: &str| {
        format!(
            "{kind} {old} “{name}” became {new}, which would lose its {what}. Give it back ID {old}, or name {new} differently if it's a new one"
        )
    };
    for t in from.tracks.iter().filter(|t| to.track(t.id).is_none()) {
        if let Some(what) = rigged(t)
            && let Some(new) = to
                .tracks
                .iter()
                .find(|n| !known.contains(&n.id) && alike(&n.name, &t.name))
        {
            return Some(say("track", t.id, new.id, &t.name, what));
        }
    }
    for c in clips(from).filter(|c| to.clip(c.id).is_none()) {
        if let Some(what) = unstated(c)
            && let Some(new) = clips(to).find(|n| !known.contains(&n.id) && alike(&n.name, &c.name))
        {
            return Some(say("clip", c.id, new.id, &c.name, &what));
        }
    }
    None
}
