//! Scores without an open studio: `cadence score …`.
use super::{Link, studio_file};
use crate::storage;
use anyhow::{Context, Result, bail, ensure};
use cadence_core::{Project, Session};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const HELP: &str = "Scores: songs as editable text

  cadence score export SONG.cadence NEW.score   Write a session as a score
  cadence score build SONG.score NEW.cadence    Write a score as a session
  cadence score check SONG.score                Read a score and its studio file

Nothing is ever replaced. In an open studio the file and song stay in step by themselves.";

fn full(path: &str) -> Result<PathBuf> {
    let path = Path::new(path);
    let name = path.file_name().context("Name a file")?;
    let folder = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let folder = folder
        .canonicalize()
        .with_context(|| format!("Can't find {}", folder.display()))?;
    Ok(folder.join(name))
}

/// Opens a score as the studio would, saying anything worth knowing on the side.
fn open(path: &Path) -> Result<(Link, Arc<Project>)> {
    let (mut link, song) = Link::open(path)?;
    let mut session = Session::new(song)?;
    let note = link
        .catch_up(&mut session)
        .context("Open it in Cadence to choose")?;
    told(link.status().split_once(". ").map(|(_, rest)| rest));
    told(note);
    Ok((link, session.original().clone()))
}

fn told(notes: impl IntoIterator<Item = impl std::fmt::Display>) {
    for note in notes {
        eprintln!("note: {note}");
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["export", from, to] => {
            let song = storage::load(&full(from)?)?;
            let link = Link::export(&full(to)?, &Arc::new(song))?;
            println!("{}", link.path().display());
            if link.studio.is_some() {
                println!("{}", studio_file::path(link.path()).display());
            }
            told(&link.sync.score.idle);
        }
        ["build", from, to] => {
            let to = full(to)?;
            ensure!(
                to.extension().is_some_and(|e| e == "cadence"),
                "Name the new session with .cadence"
            );
            let (_, song) = open(&full(from)?)?;
            storage::save(&song, &to, false)?;
            println!("{}", to.display());
        }
        ["check", path] => {
            let (link, song) = open(&full(path)?)?;
            let clips = song.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
            let notes = song
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .map(|c| c.notes.len())
                .sum::<usize>();
            println!(
                "ok: “{}”, {} tracks, {clips} clips, {notes} notes, {} beats{}",
                song.name,
                song.tracks.len(),
                song.length,
                if link.studio.is_some() {
                    ", with a studio file"
                } else {
                    ""
                }
            );
        }
        [] | ["help" | "--help" | "-h"] => println!("{HELP}"),
        _ => bail!("{HELP}"),
    }
    Ok(())
}
