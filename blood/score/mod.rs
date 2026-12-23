//! A score is a text file that stays in step with the open song. Either side may change; the other
//! follows. Nothing here runs on the audio or UI thread, and nothing touches the transport.
//!
//! `Name.score` holds everything a person would write down. `Name.score.cadence` is an ordinary
//! session beside it for what text can't hold: custom sounds, effects, automation, recordings. A
//! score that has one says so on its `studio` line and won't open without it.

mod command;
mod disk;
mod memory;
mod merge;
mod notation;
mod studio;
mod studio_file;
#[cfg(test)]
mod tests;

pub use command::run;
pub use merge::Prefer;
pub(crate) use notation::sketch;
pub(crate) use studio::POLL;

use crate::storage;
use anyhow::{Context, Result, bail, ensure};
use cadence_core::{Author, Project, Session};
use disk::{Displaced, Stamp, Swap};
use merge::Shown;
use notation::{NoteIds, Score};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

const TRAIL: usize = 128;
/// Polls a song must sit still before it's written, so a knob drag is one save.
const SETTLE: u8 = 3;

/// What a changed file turned out to be.
enum Kind {
    /// An edit of what Cadence last had there.
    Current,
    /// An edit of this older version, which had never seen the hand edits since.
    Older {
        text: String,
        song: Arc<Project>,
        file: Box<Project>,
        ids: NoteIds,
        /// Someone outside knew of those hand edits, so rewriting one may be deliberate.
        seen: bool,
    },
    /// Exactly an older version, with this many hand edits gone.
    Back(usize),
}

/// The score and its studio file, as last seen on disk.
type Seen = (Option<Stamp>, Option<Stamp>);

/// One moment where text and song said the same thing.
#[derive(Clone)]
struct Sync {
    text: String,
    score: Score,
    ids: NoteIds,
    song: Arc<Project>,
}

struct Step {
    /// Made in Cadence, so whoever saves the file next may not have seen it.
    hand: bool,
    /// A save from outside has shown it since, or someone chose to go without it.
    seen: bool,
    before: (String, Arc<Project>),
    after: (String, Arc<Project>),
}

pub struct Link {
    path: PathBuf,
    sync: Sync,
    stamp: Option<Stamp>,
    studio: Option<Arc<Project>>,
    studio_stamp: Option<Stamp>,
    /// Ties the score to its studio file.
    mark: Option<String>,
    /// Where Cadence remembers what it wrote.
    memory: Option<PathBuf>,
    remembered: bool,
    /// Our own save hasn't been read back yet; someone may have written into it since.
    unproven: bool,
    /// The disk state last seen but not yet acted on; two equal sightings mean a save has finished.
    sighted: Seen,
    /// Disk state and song revision that can't be joined. Retried when either changes.
    refused: Option<(Seen, u64)>,
    polled: Option<Instant>,
    revision: u64,
    settled: u8,
    /// The text needs rewriting though the song hasn't changed: a recording's beats after a new
    /// tempo, or a `studio` line that went missing.
    restate: bool,
    /// An older copy was just saved over hand edits, which the next save puts back.
    rejoined: bool,
    missing: u8,
    studio_missing: u8,
    trail: Vec<Step>,
    displaced: Option<Displaced>,
    status: String,
    trouble: bool,
    conflict: bool,
    detached: bool,
}

fn check_path(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path.extension().is_some_and(|e| e == "score")
            && !path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
        "Choose a full path ending in .score"
    );
    Ok(())
}

fn short(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn memory_folder() -> Option<PathBuf> {
    (!cfg!(test)).then(|| storage::home().join("scores"))
}

impl Link {
    /// Opens a score. Load the returned project as you would any other song.
    pub fn open(path: &Path) -> Result<(Self, Project)> {
        Self::open_with(path, memory_folder())
    }

    fn open_with(path: &Path, memory: Option<PathBuf>) -> Result<(Self, Project)> {
        check_path(path)?;
        let name = short(path);
        let (text, stamp) = disk::read(path)?;
        let studio_stamp = Stamp::read(&studio_file::path(path));
        let studio = studio_file::load(path)?;
        let score = notation::read(&text).with_context(|| name.clone())?;
        if !score.studio.is_empty()
            && let Some(why) = studio_file::mismatch(
                path,
                notation::studio_line(&text),
                &score.studio,
                studio.as_ref(),
            )
        {
            bail!("{name}: {why}");
        }
        let mark = studio.as_ref().and_then(|s| s.mark.clone());
        let held = studio.map(|s| s.song);
        let base = held.as_deref().cloned().unwrap_or_else(notation::blank);
        let (song, ids) = notation::assemble(&score, &base, None, base.next_id())
            .with_context(|| name.clone())?;
        if let Some(why) = held
            .as_ref()
            .and_then(|s| studio_file::renumbered(s, &song))
        {
            bail!("{name}: {why}");
        }

        let mut notices = vec![];
        if held.is_some() && score.studio.is_empty() {
            notices.push(format!(
                "Using {}, which this score doesn't name",
                short(&studio_file::path(path))
            ));
        }
        if let Some(held) = &held {
            let gone = studio_file::left_out(held, &song);
            if !gone.is_empty() {
                notices.push(format!("The score leaves out {}", gone.join(", ")));
            }
        }
        notices.extend(score.idle.iter().cloned());

        let sync = Sync {
            text,
            score,
            ids,
            song: Arc::new(song),
        };
        let restate = notation::outpaced(&sync.score, &sync.song);
        let mut link = Self {
            restate,
            mark,
            memory,
            ..Self::new(path, sync, stamp, held, studio_stamp)
        };
        if let Err(why) = link.look_back() {
            notices.push(format!("Can't compare with what was here before: {why:#}"));
        }
        if !notices.is_empty() {
            link.status = format!("{}. {}", link.status, notices.join(". "));
        }
        let song = (*link.sync.song).clone();
        Ok((link, song))
    }

    /// If the file was saved from an older copy while Cadence was closed, goes back to what Cadence
    /// last had, so the file's version arrives like any other change.
    fn look_back(&mut self) -> Result<()> {
        let Some(memory) = self
            .memory
            .as_ref()
            .and_then(|dir| memory::recall(dir, &self.path))
        else {
            return Ok(());
        };
        let unchanged = memory.now == self.sync.text;
        if unchanged && memory.past.is_empty() {
            return Ok(());
        }
        let blank = notation::blank();
        let base = self.studio.as_deref().unwrap_or(&blank);
        let build = |text: &str, base: &Project| -> Result<Sync> {
            let score = notation::read(text)?;
            let (song, ids) =
                notation::assemble(&score, base, self.studio.as_deref(), base.next_id())?;
            Ok(Sync {
                text: text.into(),
                score,
                ids,
                song: Arc::new(song),
            })
        };
        let now = if unchanged {
            self.sync.clone()
        } else {
            build(&memory.now, base)?
        };
        let related = now.song.name == self.sync.song.name
            && now.score.studio == self.sync.score.studio
            && now
                .song
                .tracks
                .iter()
                .any(|t| self.sync.song.track(t.id).is_some_and(|f| f.name == t.name));
        if !related {
            return Ok(());
        }
        let mut trail = vec![];
        let mut after = (now.text.clone(), now.song.clone());
        for step in &memory.past {
            let Ok(old) = build(&step.text, &after.1) else {
                break;
            };
            let before = (old.text, old.song);
            trail.push(Step {
                hand: step.hand,
                seen: false,
                before: before.clone(),
                after,
            });
            after = before;
        }
        trail.reverse();
        if unchanged {
            self.trail = trail;
            self.remembered = true;
            return Ok(());
        }
        let (file, _) = notation::assemble(
            &self.sync.score,
            &now.song,
            self.studio.as_deref(),
            now.song.next_id(),
        )?;
        let mut then = Self {
            mark: self.mark.clone(),
            memory: self.memory.clone(),
            trail,
            ..Self::new(
                &self.path,
                now,
                self.stamp.context("No score")?,
                self.studio.clone(),
                self.studio_stamp,
            )
        };
        let astray = !notation::strays(&then.sync.text, &self.sync.text)?.is_empty();
        if astray
            || !matches!(
                then.trace(&self.sync.score, &file, file.next_id())?,
                Kind::Current
            )
        {
            then.stamp = None;
            then.remembered = true;
            then.status = format!("{} changed while it was closed", short(&self.path));
            *self = then;
        } else {
            self.trail = then.trail;
            self.remember((then.sync.text, then.sync.song), false);
        }
        Ok(())
    }

    /// Applies a change `open` left waiting, without a studio running.
    fn catch_up(&mut self, session: &mut Session) -> Result<Option<String>> {
        if self.stamp.is_some() {
            return Ok(None);
        }
        let now = (
            Stamp::read(&self.path),
            Stamp::read(&studio_file::path(&self.path)),
        );
        self.pull(session, now, None)
    }

    /// Writes the song out as a new score and keeps them linked. Never replaces a file.
    pub fn export(path: &Path, project: &Arc<Project>) -> Result<Self> {
        Self::export_with(path, project, memory_folder())
    }

    fn export_with(path: &Path, project: &Arc<Project>, memory: Option<PathBuf>) -> Result<Self> {
        check_path(path)?;
        let studio_path = studio_file::path(path);
        for file in [path, &studio_path] {
            ensure!(
                file.symlink_metadata().is_err(),
                "{} already exists",
                file.display()
            );
        }
        let mut want = notation::describe(project, None);
        let mut text = notation::write("", &want)?;
        let mut score = notation::read(&text)?;
        let (song, ids) = notation::assemble(&score, project, None, project.next_id())?;
        #[cfg(test)]
        if let Some(why) = notation::contrast(&song, project) {
            eprintln!("{why}");
        }
        ensure!(
            notation::same(&song, project),
            "This song can't be written as a score yet"
        );
        let alone = notation::assemble(&score, &notation::blank(), None, project.next_id());
        let mut mark = None;
        let studio = if alone.is_ok_and(|(song, _)| notation::same(&song, project)) {
            None
        } else {
            want.studio = studio_file::new_mark();
            text = notation::write("", &want)?;
            score = notation::read(&text)?;
            studio_file::save(path, project, &want.studio, false)?;
            mark = Some(want.studio);
            Some(project.clone())
        };
        let stamp = disk::create(path, &text)?;
        let studio_stamp = Stamp::read(&studio_path);
        let sync = Sync {
            text,
            score,
            ids,
            song: project.clone(),
        };
        Ok(Self {
            mark,
            memory,
            ..Self::new(path, sync, stamp, studio, studio_stamp)
        })
    }

    fn new(
        path: &Path,
        sync: Sync,
        stamp: Stamp,
        studio: Option<Arc<Project>>,
        studio_stamp: Option<Stamp>,
    ) -> Self {
        Self {
            path: path.into(),
            sync,
            stamp: Some(stamp),
            studio,
            studio_stamp,
            mark: None,
            memory: None,
            remembered: false,
            unproven: true,
            sighted: (Some(stamp), studio_stamp),
            refused: None,
            polled: None,
            revision: 0,
            settled: 0,
            restate: false,
            rejoined: false,
            missing: 0,
            studio_missing: 0,
            trail: vec![],
            displaced: None,
            status: format!("Live with {}", short(path)),
            trouble: false,
            conflict: false,
            detached: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    /// The file and song disagree and someone needs to look.
    pub fn trouble(&self) -> bool {
        self.trouble
    }

    /// Both sides changed the same thing. `resolve` settles it.
    pub fn conflict(&self) -> bool {
        self.trouble && self.conflict
    }

    /// This link has let go of the file for good; drop it.
    pub fn detached(&self) -> bool {
        self.detached
    }

    fn say(&mut self, text: String, trouble: bool) -> Option<String> {
        self.trouble = trouble;
        if self.status == text {
            return None;
        }
        self.status.clone_from(&text);
        Some(text)
    }

    /// Call often; it looks about ten times a second. `busy` means a recording or gesture is in flight. Returns a
    /// line to show when something changed. A new session revision needs publishing like any edit.
    pub fn poll(&mut self, session: &mut Session, busy: bool) -> Option<String> {
        if self.detached {
            return None;
        }
        if !cfg!(test) && self.polled.is_some_and(|at| at.elapsed() < POLL) {
            return None;
        }
        self.polled = Some(Instant::now());
        if let Some(note) = self.watch_displaced() {
            return Some(note);
        }
        let revision = session.revision();
        if revision != self.revision {
            let left = session.redoable().is_some_and(|e| e.switches_song)
                || self.revision > 0
                    && session
                        .history()
                        .any(|e| e.switches_song && e.revision > self.revision);
            if left {
                self.detached = true;
                return self.say(
                    format!(
                        "{} is no longer linked: another song is open",
                        short(&self.path)
                    ),
                    false,
                );
            }
            self.settled = 0;
            self.revision = revision;
        } else {
            self.settled = self.settled.saturating_add(1);
        }

        let now = (
            Stamp::read(&self.path),
            Stamp::read(&studio_file::path(&self.path)),
        );
        let steady = now == self.sighted;
        self.sighted = now;
        if now.0.is_none() {
            self.conflict = false;
            // Editors briefly remove a file while saving it.
            self.missing = self.missing.saturating_add(1);
            if self.missing < 10 {
                return None;
            }
            return self.say(
                format!(
                    "{} is gone. Your song is safe here; put the file back or export a new one",
                    short(&self.path)
                ),
                true,
            );
        }
        self.missing = 0;
        if now.1.is_none() && self.studio.is_some() {
            self.studio_missing = self.studio_missing.saturating_add(1);
            if self.studio_missing < 10 {
                return None;
            }
            self.studio_missing = 0;
            let file = short(&studio_file::path(&self.path));
            return match self.put_back_studio() {
                Ok(()) => self.say(format!("{file} was gone, so Cadence saved it again"), false),
                Err(e) => self.say(format!("{file} is gone and can't be saved: {e:#}"), true),
            };
        }
        self.studio_missing = 0;
        let settled = [now.0, now.1].iter().flatten().all(Stamp::settled);
        if !steady || !settled {
            return None;
        }
        if self.unproven && now.0 == self.stamp {
            let Ok((text, stamp)) = disk::read(&self.path) else {
                return None;
            };
            if Some(stamp) != now.0 {
                return None;
            }
            self.unproven = false;
            if text != self.sync.text {
                self.stamp = None;
            }
        }
        let incoming = now != (self.stamp, self.studio_stamp);
        let outgoing = self.restate
            || !Arc::ptr_eq(session.original(), &self.sync.song)
                && **session.original() != *self.sync.song;
        if !incoming && !outgoing {
            self.refused = None;
            if !self.remembered {
                self.keep_memory();
            }
            return if self.trouble {
                self.say(format!("Live with {}", short(&self.path)), false)
            } else {
                None
            };
        }
        if self.refused == Some((now, revision)) {
            return None;
        }
        if busy || session.variation().is_some() {
            return incoming
                .then(|| {
                    let why = if busy { "the take" } else { "keep or discard" };
                    self.say(
                        format!("{} changed · waiting for {why}", short(&self.path)),
                        false,
                    )
                })
                .flatten();
        }
        let result = if incoming {
            self.pull(session, now, None)
        } else if self.settled < SETTLE {
            return None;
        } else {
            self.push(session)
        };
        self.revision = session.revision();
        match result {
            Ok(note) => {
                self.refused = None;
                note.and_then(|note| self.say(note, false))
            }
            Err(e) => {
                self.refused = Some((now, self.revision));
                self.say(format!("{e:#}"), true)
            }
        }
    }

    /// Settles a conflict. The side that loses is kept: in Undo, or as a score beside this one.
    pub fn resolve(&mut self, session: &mut Session, prefer: Prefer) -> Result<String> {
        ensure!(!self.detached, "This score is no longer linked");
        ensure!(
            session.variation().is_none(),
            "Keep or discard the take first"
        );
        let now = (
            Stamp::read(&self.path),
            Stamp::read(&studio_file::path(&self.path)),
        );
        let (theirs, _) = disk::read(&self.path)?;
        let aside = if prefer == Prefer::Cadence && theirs != self.sync.text {
            let kept = disk::aside(&self.path, "file", &theirs)?;
            if let (Some(studio), Some(mark)) = (&self.studio, &self.mark) {
                studio_file::save(&kept, studio, mark, false)?;
            }
            Some(kept)
        } else {
            None
        };
        self.pull(session, now, Some(prefer))?;
        self.push(session)?;
        self.revision = session.revision();
        self.refused = None;
        let note = match aside {
            Some(path) => format!("Kept your version. The file's is in {}", short(&path)),
            None => "Took the file's version. Undo brings yours back".into(),
        };
        self.say(note.clone(), false);
        Ok(note)
    }

    fn pull(
        &mut self,
        session: &mut Session,
        now: Seen,
        prefer: Option<Prefer>,
    ) -> Result<Option<String>> {
        self.conflict = false;
        let mut now = now;
        let (text, stamp) = disk::read(&self.path)?;
        ensure!(Some(stamp) == now.0, "The score is still being written");
        let name = short(&self.path);
        let score = if text == self.sync.text {
            self.sync.score.clone()
        } else {
            notation::read(&text)
                .with_context(|| format!("{name} · still playing the last good version"))?
        };

        let mut studio = self.studio.clone();
        let mut mark = self.mark.clone();
        if now.1 != self.studio_stamp {
            let found = studio_file::load(&self.path)?;
            let wanted = if score.studio.is_empty() {
                self.mark.clone()
            } else {
                Some(score.studio.clone())
            };
            let why = wanted.as_ref().and_then(|wanted| {
                let line = notation::studio_line(&text);
                studio_file::mismatch(&self.path, line, wanted, found.as_ref())
            });
            match (why, prefer) {
                (Some(why), None) => {
                    self.conflict = found.is_some();
                    bail!("{name}: {why}");
                }
                (Some(_), Some(Prefer::Cadence)) if self.studio.is_some() => {
                    if found.is_some() {
                        studio_file::set_aside(&self.path)?;
                    }
                    self.put_back_studio()?;
                    now.1 = self.studio_stamp;
                }
                _ => {
                    mark = found.as_ref().and_then(|s| s.mark.clone());
                    studio = found.map(|s| s.song);
                }
            }
        } else if !score.studio.is_empty() && self.mark.as_ref() != Some(&score.studio) {
            ensure!(
                prefer == Some(Prefer::Cadence),
                "{name}: line {}: studio {} isn't the studio file beside this score. {}",
                notation::studio_line(&text),
                score.studio,
                match &self.mark {
                    Some(mark) => format!("It is studio {mark}"),
                    None => "Take the line out".into(),
                }
            );
        }
        if text == self.sync.text && now.1 == self.studio_stamp {
            self.stamp = now.0;
            self.acknowledge();
            return Ok(None);
        }
        let next = session.next_id().max(self.sync.song.next_id());
        // A studio file changed by someone else is the newer source of everything text leaves out.
        let base = match (&studio, now.1 == self.studio_stamp) {
            (Some(studio), false) => studio.clone(),
            _ => self.sync.song.clone(),
        };
        if let (Some(studio), false) = (&studio, now.1 == self.studio_stamp) {
            let racks = |p: &Project| -> Vec<_> {
                p.tracks
                    .iter()
                    .filter(|t| !t.plugins.is_empty())
                    .map(|t| (t.id, t.plugins.clone()))
                    .collect()
            };
            ensure!(
                racks(studio) == racks(&self.sync.song),
                "Plug-ins changed in {}. Open the score again to load them",
                short(&studio_file::path(&self.path))
            );
        }
        let (mut file, mut ids) = notation::assemble(&score, &base, studio.as_deref(), next)
            .with_context(|| format!("{name} · still playing the last good version"))?;
        let quiet = notation::same(&file, &self.sync.song) && Arc::ptr_eq(&base, &self.sync.song);

        let mut from = self.sync.song.clone();
        let mut rejoined = false;
        let mut back = false;
        let mut kept = false;
        if !quiet {
            let mut text_from = self.sync.text.clone();
            let mut ask = None;
            match self.trace(&score, &file, next)? {
                Kind::Back(1) => back = true,
                Kind::Back(edits) => {
                    ask = Some(format!(
                        "{name} went back to an older version, without your last {edits} edits. Choose which to keep"
                    ));
                }
                Kind::Older {
                    text,
                    song,
                    file: read,
                    ids: read_ids,
                    seen,
                } if !(seen && {
                    let here = merge::make_room(&song, session.original(), &read, next);
                    !merge::merge(&song, &here, &read, None).1.is_empty()
                }) =>
                {
                    (file, ids) = (*read, read_ids);
                    (text_from, from) = (text, song);
                    rejoined = true;
                }
                Kind::Current | Kind::Older { .. } => {}
            }
            if ask.is_none() {
                ask = notation::strays(&text_from, &text)?
                    .into_iter()
                    .next()
                    .or_else(|| studio_file::renumbered(&from, &file))
                    .map(|why| format!("{name}: {why}"));
            }
            match (ask, prefer) {
                (Some(why), None) => {
                    self.conflict = true;
                    bail!("{why}");
                }
                (Some(_), Some(Prefer::Cadence)) => {
                    from = Arc::new(file.clone());
                    kept = true;
                }
                _ => {}
            }
        }
        let here = merge::make_room(&from, session.original(), &file, next);
        let song = if quiet {
            session.original().clone()
        } else {
            let (song, conflicts) = merge::merge(&from, &here, &file, prefer);
            if !conflicts.is_empty() {
                self.conflict = true;
                let more = if conflicts.len() > 1 {
                    format!(" and {} more", conflicts.len() - 1)
                } else {
                    String::new()
                };
                bail!(
                    "{name} and Cadence disagree: {}{more}. Make them match, or choose a side",
                    conflicts[0]
                );
            }
            song.validate()
                .with_context(|| format!("{name} and Cadence don't fit together"))?;
            Arc::new(song)
        };
        let newest = self.trail.iter().rfind(|s| s.hand);
        if prefer == Some(Prefer::File)
            || quiet
            || newest.is_some_and(|s| {
                merge::shown(&s.before.1, &s.after.1, &file, &score) == Shown::Kept
            })
        {
            self.acknowledge();
        }
        let before = (self.sync.text.clone(), self.sync.song.clone());
        let took_file = prefer == Some(Prefer::File) && *song == file;
        let clean = took_file || (!rejoined && !kept && here == *self.sync.song);
        let gone = studio_file::left_out(&here, &song);
        let changed = session.commit("Live score", Author::Agent, song)?;
        // The text now says `file`. If the player had changes too, the next push writes them in.
        let file = if quiet {
            self.sync.song.clone()
        } else if clean {
            session.original().clone()
        } else {
            Arc::new(file)
        };
        self.sync = Sync {
            text,
            score,
            ids,
            song: file,
        };
        self.stamp = now.0;
        self.studio = studio;
        self.studio_stamp = now.1;
        self.mark = mark;
        self.restate = notation::outpaced(&self.sync.score, &self.sync.song)
            || self.mark.is_some() && self.sync.score.studio.is_empty();
        self.rejoined |= rejoined && !clean;
        if clean {
            session.mark_saved(session.original().clone());
            if took_file {
                for step in self.trail.iter_mut().filter(|s| s.hand) {
                    if merge::shown(
                        &step.before.1,
                        &step.after.1,
                        &self.sync.song,
                        &self.sync.score,
                    ) == Shown::Gone
                    {
                        step.hand = false;
                    }
                }
            }
            if changed {
                self.remember(before, false);
            }
            self.keep_memory();
        }
        let mut note = if back && changed {
            format!("{name} went back to before your last edit. Undo brings it back")
        } else if changed {
            format!("{name} updated the song")
        } else {
            format!("{name} changed; same music")
        };
        if !gone.is_empty() {
            note = format!("{note}, without {}. Undo brings that back", gone.join(", "));
        }
        for idle in &self.sync.score.idle {
            note = format!("{note}. {idle}");
        }
        Ok(Some(note))
    }

    /// Where a changed file came from, going by which edits since it still shows.
    fn trace(&self, score: &Score, file: &Project, next: u64) -> Result<Kind> {
        let now = &self.sync.song;
        let (mut hand, mut seen, mut found) = (0, true, None);
        for step in self.trail.iter().rev() {
            hand += usize::from(step.hand);
            seen &= step.hand && step.seen;
            match merge::shown(&step.before.1, now, file, score) {
                Shown::Kept => break,
                Shown::Gone if step.hand => found = Some((step, hand, seen)),
                Shown::Gone | Shown::Nothing => {}
            }
        }
        let Some((step, hand, seen)) = found else {
            return Ok(Kind::Current);
        };
        let (text, song) = step.before.clone();
        let Ok((file, ids)) = notation::assemble(score, &song, self.studio.as_deref(), next) else {
            return Ok(Kind::Current);
        };
        if notation::same(&file, &song) {
            return Ok(Kind::Back(hand));
        }
        Ok(Kind::Older {
            text,
            song,
            file: Box::new(file),
            ids,
            seen,
        })
    }

    fn acknowledge(&mut self) {
        for step in &mut self.trail {
            step.seen = true;
        }
    }

    fn put_back_studio(&mut self) -> Result<()> {
        let (Some(studio), mark) = (
            &self.studio,
            self.mark.clone().unwrap_or_else(studio_file::new_mark),
        ) else {
            return Ok(());
        };
        studio_file::save(&self.path, studio, &mark, false)?;
        self.studio_stamp = Stamp::read(&studio_file::path(&self.path));
        self.sighted.1 = self.studio_stamp;
        self.mark = Some(mark);
        Ok(())
    }

    fn keep_memory(&mut self) {
        self.remembered = true;
        let Some(dir) = &self.memory else { return };
        let past = self.trail.iter().rev().map(|s| (&s.before.0[..], s.hand));
        if let Err(why) = memory::keep(dir, &self.path, &self.sync.text, past) {
            eprintln!("Can't remember {}: {why:#}", short(&self.path));
        }
    }

    fn push(&mut self, session: &mut Session) -> Result<Option<String>> {
        let song = session.original().clone();
        if *song == *self.sync.song && !self.restate {
            session.mark_saved(song);
            return Ok(None);
        }
        let name = short(&self.path);
        let mut text = None;
        // Undo and redo put back the exact text, down to the spacing.
        for step in self.trail.iter().rev() {
            for (from, to) in [(&step.after, &step.before), (&step.before, &step.after)] {
                if text.is_none() && from.0 == self.sync.text && *to.1 == *song {
                    text = Some(to.0.clone());
                }
            }
        }
        let told_by = |written: Option<(&Score, &NoteIds)>, mark: Option<&String>| Score {
            studio: mark.cloned().unwrap_or_default(),
            ..notation::describe(&song, written)
        };
        let mut text = match text {
            Some(text) => text,
            None => {
                let want = told_by(Some((&self.sync.score, &self.sync.ids)), self.mark.as_ref());
                notation::write(&self.sync.text, &want)
                    .with_context(|| format!("Can't save to {name}"))?
            }
        };
        let mut score = notation::read(&text)?;
        let next = session.next_id();
        let (told, mut ids) = notation::assemble(&score, &song, None, next)?;
        ensure!(
            notation::same(&told, &song),
            "Can't save this change to {name}. Save the song normally, or export a new score"
        );
        let blank = notation::blank();
        let reopened =
            notation::assemble(&score, self.studio.as_deref().unwrap_or(&blank), None, next);
        let short_of = !reopened.is_ok_and(|(again, _)| notation::same(&again, &song))
            || self.studio.as_ref().is_some_and(|s| {
                self.mark.is_none() || studio_file::renumbered(s, &song).is_some()
            });
        if short_of {
            let path = studio_file::path(&self.path);
            ensure!(
                Stamp::read(&path) == self.studio_stamp,
                "{} changed on its own; reopen the score",
                short(&path)
            );
            let mark = self.mark.clone().unwrap_or_else(studio_file::new_mark);
            studio_file::save(&self.path, &song, &mark, self.studio_stamp.is_some())?;
            self.studio_stamp = Stamp::read(&path);
            self.studio = Some(song.clone());
            self.mark = Some(mark);
        }
        if self.mark.as_deref().unwrap_or_default() != score.studio {
            let want = told_by(Some((&score, &ids)), self.mark.as_ref());
            text =
                notation::write(&text, &want).with_context(|| format!("Can't save to {name}"))?;
            score = notation::read(&text)?;
            ids = notation::assemble(&score, &song, None, next)?.1;
        }
        let idle: Vec<_> = score
            .idle
            .iter()
            .filter(|_| self.sync.score.idle.len() < score.idle.len())
            .cloned()
            .collect();
        if text != self.sync.text {
            match disk::replace(&self.path, &self.sync.text, &text)? {
                Swap::Competing => return Ok(None),
                Swap::Done(stamp, displaced) => {
                    self.stamp = Some(stamp);
                    self.unproven = true;
                    self.displaced = Some(displaced);
                }
            }
        }
        self.sighted = (self.stamp, self.studio_stamp);
        let before = (std::mem::take(&mut self.sync.text), self.sync.song.clone());
        self.sync = Sync {
            text,
            score,
            ids,
            song: song.clone(),
        };
        self.restate = false;
        let rejoined = std::mem::take(&mut self.rejoined);
        match self.trail.last_mut() {
            // Only the wording moved, so Undo should still skip straight past it.
            Some(step) if *step.after.1 == *song => step.after.0.clone_from(&self.sync.text),
            _ => self.remember(before, true),
        }
        session.mark_saved(song);
        self.keep_memory();
        let mut note = if rejoined {
            format!("An older copy of {name} was saved. Your edits since then are back in it")
        } else {
            format!("Saved to {name}")
        };
        for idle in idle {
            note = format!("{note}. {idle}");
        }
        Ok(Some(note))
    }

    fn remember(&mut self, before: (String, Arc<Project>), hand: bool) {
        self.trail.push(Step {
            hand,
            seen: false,
            before,
            after: (self.sync.text.clone(), self.sync.song.clone()),
        });
        if self.trail.len() > TRAIL {
            self.trail.remove(0);
        }
    }

    fn watch_displaced(&mut self) -> Option<String> {
        let displaced = self.displaced.as_mut()?;
        if let Some(text) = displaced.late() {
            self.displaced = None;
            let kept = disk::aside(&self.path, "late save", &text);
            let note = match kept {
                Ok(path) => format!(
                    "Another program saved at the same moment. Its text is in {}",
                    short(&path)
                ),
                Err(e) => format!(
                    "Another program saved at the same moment, and its text couldn't be kept: {e:#}"
                ),
            };
            return self.say(note, true);
        }
        if displaced.expired() {
            self.displaced = None;
        }
        None
    }
}
