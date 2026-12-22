use crate::{
    storage::{Done, Job},
    studio::{Completion, Selection, Studio, Work, presets, songs},
};
use anyhow::{Context, Result, bail, ensure};
use cadence_bridge::Call;
use cadence_core::*;
use serde_json::{Value, json};
use std::sync::Arc;

enum Outcome {
    Ready(Value),
    Later(Job),
}

impl Studio {
    pub fn act(&mut self, command: Command) {
        self.execute(command, Author::You, None);
    }

    pub fn edit(&mut self, label: impl Into<String>, edits: Vec<Edit>) {
        self.act(Command::Edit {
            label: Some(label.into()),
            edits,
        });
    }

    pub fn remote(&mut self, call: Call) -> bool {
        if let Err(e) = self.session.check_revision(&call.request) {
            call.respond(Response::failure(self.session.revision(), format!("{e:#}")));
            return false;
        }
        let command = call.request.command.clone();
        let changed = !matches!(
            command,
            Command::Status
                | Command::Project
                | Command::Library
                | Command::Track { .. }
                | Command::Clip { .. }
                | Command::History
                | Command::Variation
        );
        self.execute(command, Author::Agent, Some(call));
        changed
    }

    fn execute(&mut self, command: Command, author: Author, call: Option<Call>) {
        match self.run_command(command, author) {
            Ok(Outcome::Later(job)) => self.schedule(job, author, call),
            Ok(Outcome::Ready(data)) => {
                if let Some(call) = call {
                    call.respond(Response::success(self.session.revision(), data));
                }
            }
            Err(e) => self.report_error(call, format!("{e:#}")),
        }
    }

    fn report_error(&mut self, call: Option<Call>, problem: String) {
        if let Some(call) = call {
            call.respond(Response::failure(self.session.revision(), problem));
        } else {
            self.error(problem);
        }
    }

    fn run_command(&mut self, command: Command, author: Author) -> Result<Outcome> {
        if author == Author::Agent
            && self
                .recording
                .as_ref()
                .is_some_and(|r| r.author == Author::You)
            && matches!(
                command,
                Command::Pause
                    | Command::Stop
                    | Command::Record { .. }
                    | Command::Play
                    | Command::NoteOn { .. }
                    | Command::NoteOff { .. }
                    | Command::Preview { .. }
                    | Command::Select { .. }
                    | Command::View { .. }
            )
        {
            bail!("A musician is recording. Wait for the take to finish.");
        }
        if self.preview.is_some() && author == Author::Agent && command.requires_revision() {
            bail!("A hand edit is in progress. Wait for its release and inspect status.");
        }
        if self.recording.is_some()
            && command.requires_revision()
            && !matches!(command, Command::Record { enabled: false })
        {
            bail!("Stop recording before changing the song");
        }
        let data = match command {
            Command::Status => self.summary(),
            Command::Project => readable_project(self.session.project()),
            Command::Track { track } => {
                let t = self
                    .session
                    .project()
                    .track(track)
                    .context("No such track")?;
                readable_track(t)
            }
            Command::Clip { clip } => {
                let (t, c) = self.session.project().clip(clip).context("No such clip")?;
                let mut v = serde_json::to_value(c)?;
                v["track"] = t.id.into();
                v
            }
            Command::Library => json!({
                "songs":songs().iter().map(|p|json!({"name":p.name,"bpm":p.bpm,"tracks":p.tracks.len(),"beats":p.length})).collect::<Vec<_>>(),
                "presets":presets().iter().map(|(name,p)|json!({"name":name,"instrument":p.instrument})).collect::<Vec<_>>(),
                "graphs":cadence_grid::presets().into_iter().map(|(name,g)|json!({"name":name,"graph":g})).collect::<Vec<_>>(),
                "fx_graphs":cadence_grid::effect_presets().into_iter().map(|(name,g)|json!({"name":name,"graph":g})).collect::<Vec<_>>(),
            }),
            Command::Files => return Ok(Outcome::Later(Job::Files)),
            Command::Listen {
                start,
                beats,
                audio,
            } => {
                let p = self.session.project();
                let start = start.unwrap_or_else(|| self.clip().map_or(0., |c| c.start));
                let beats = beats.unwrap_or(8.);
                ensure!(
                    (0. ..p.length).contains(&start) && beats.is_finite() && beats > 0.,
                    "Use a start inside the song and a positive beat span"
                );
                let variation = self
                    .session
                    .variation()
                    .map(|v| (v.side, v.entry.label.clone()));
                return Ok(Outcome::Later(Job::Listen {
                    start,
                    beats,
                    audio,
                    variation,
                }));
            }
            Command::History => {
                json!({"edits":self.session.history().collect::<Vec<_>>(),"redo":self.session.redoable()})
            }
            Command::Variation => self.session.variation().map_or(Value::Null, |v| {
                json!({
                    "entry":v.entry, "side":v.side,"edits":v.edits,"created":v.change.created,
                })
            }),
            Command::New { name } => {
                self.replace(
                    Project::blank(name.unwrap_or_else(|| "Untitled".into())),
                    "New song",
                    author,
                    None,
                )?;
                self.summary()
            }
            Command::Song { name } => {
                let song = songs()
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(&name))
                    .context("No such factory song")?;
                self.replace(song.clone(), "Open factory song", author, None)?;
                self.summary()
            }
            Command::Open { name } => {
                self.no_pending()?;
                return Ok(Outcome::Later(Job::Open(name)));
            }
            Command::Save { name, overwrite } => {
                self.no_pending()?;
                let name = name
                    .or_else(|| self.saved_name.clone())
                    .unwrap_or_else(|| self.project().name.clone());
                return Ok(Outcome::Later(Job::Save { name, overwrite }));
            }
            Command::SavePatch {
                name,
                track,
                overwrite,
            } => {
                self.no_pending()?;
                return Ok(Outcome::Later(Job::SavePatch {
                    name,
                    track,
                    overwrite,
                }));
            }
            Command::RecallPatch {
                name,
                track,
                propose,
            } => {
                self.no_pending()?;
                return Ok(Outcome::Later(Job::RecallPatch {
                    name,
                    track,
                    propose,
                }));
            }
            Command::Export {
                name,
                format,
                sample_rate,
                overwrite,
            } => {
                let name = name.unwrap_or_else(|| self.session.project().name.clone());
                let sample_rate = sample_rate.unwrap_or(48000);
                ensure!(
                    (8000..=192000).contains(&sample_rate),
                    "Unsupported sample rate"
                );
                return Ok(Outcome::Later(Job::Export {
                    name,
                    format,
                    sample_rate,
                    overwrite,
                }));
            }
            Command::Import { name, track, beat } => {
                self.no_pending()?;
                let beat = beat.unwrap_or(0.);
                ensure!(
                    (0. ..MAX_BEATS).contains(&beat),
                    "Choose a beat inside the song"
                );
                return Ok(Outcome::Later(Job::Import {
                    name,
                    track,
                    beat,
                    next_id: self.session.next_id(),
                }));
            }
            Command::Edit { label, edits } => {
                let change = self.session.stage(&edits, presets())?;
                let label = label.unwrap_or_else(|| {
                    if author == Author::Agent {
                        "Agent edit".into()
                    } else {
                        "Edit".into()
                    }
                });
                let changed = self.session.commit(&label, author, change.project)?;
                if changed {
                    self.focus_created(&change.created);
                    self.changed();
                    if author == Author::Agent {
                        self.message(format!("Agent · {label}"));
                    }
                }
                json!({"changed":changed,"created":change.created,"undo":self.session.undoable()})
            }
            Command::Propose { label, edits } => {
                self.session.propose(&label, author, edits, presets())?;
                self.compare_selection = Some(self.selection.clone());
                let created = self.session.variation().unwrap().change.created.clone();
                self.focus_created(&created);
                self.normalize_selection();
                self.update_engine();
                json!({"label":label,"side":"b","created":created})
            }
            Command::Idea {
                kind,
                style,
                seed,
                clip,
            } => {
                self.no_pending()?;
                let clip = if kind == ideas::IdeaKind::Answer {
                    clip.or(self.selection.clip)
                } else {
                    clip
                };
                let idea = ideas::plan(
                    self.session.original(),
                    self.session.next_id(),
                    kind,
                    style,
                    seed,
                    clip,
                )?;
                self.session
                    .propose(&idea.label, author, idea.edits, presets())?;
                self.compare_selection = Some(self.selection.clone());
                let created = self.session.variation().unwrap().change.created.clone();
                self.focus_created(&created);
                self.ui.beats = self
                    .ui
                    .beats
                    .max(idea.beats)
                    .min(self.session.project().length);
                self.ui.start = idea
                    .start
                    .min((self.session.project().length - self.ui.beats).max(0.));
                self.selection.panel = Panel::Notes;
                self.normalize_selection();
                self.update_engine();
                if author == Author::You {
                    self.seek(idea.start);
                }
                self.message(idea.summary.clone());
                json!({"label":idea.label,"summary":idea.summary,"start":idea.start,"beats":idea.beats,
                    "side":"b","created":created})
            }
            Command::Compare { side } => {
                let previous = self.session.variation().map(|v| v.side);
                self.session.compare(side)?;
                if previous != Some(side)
                    && let Some(other) = &mut self.compare_selection
                {
                    std::mem::swap(&mut self.selection, other);
                    self.ui.focus_clip(self.session.project(), &self.selection);
                }
                self.normalize_selection();
                self.update_engine();
                json!({"side":side,"beat":self.status.beat})
            }
            Command::Keep => {
                let v = self.session.variation().context("No take to keep")?;
                let label = v.entry.label.clone();
                if v.side == Side::A
                    && let Some(b) = self.compare_selection.take()
                {
                    self.selection = b;
                }
                self.session.keep()?;
                self.changed();
                self.message(format!("Kept · {label}"));
                json!({"kept":label,"undo":self.session.undoable()})
            }
            Command::Discard => {
                let was_b = self.session.variation().is_some_and(|v| v.side == Side::B);
                self.session.discard()?;
                if let Some(a) = self.compare_selection.take()
                    && was_b
                {
                    self.selection = a;
                }
                self.normalize_selection();
                self.update_engine();
                self.message("Restored original");
                json!({"discarded":true})
            }
            Command::Select {
                track,
                clip,
                notes,
                panel,
                grid_fx,
            } => {
                self.select(track, clip, notes, panel)?;
                if let Some(effect) = grid_fx {
                    self.grid.show_effect(effect);
                }
                let mut result = serde_json::to_value(&self.selection)?;
                result["grid_fx"] = self.grid.is_effect().into();
                result
            }
            Command::View {
                start,
                beats,
                grid,
                param,
                octave,
            } => {
                let p = self.session.project();
                if let Some(v) = start {
                    ensure!((0. ..p.length).contains(&v), "Invalid start beat");
                }
                if let Some(v) = beats {
                    ensure!((0.25..=MAX_BEATS).contains(&v), "Invalid visible length");
                }
                if let Some(v) = grid {
                    ensure!((1. / 64. ..=4.).contains(&v), "Grid must be 1/64–4 beats");
                }
                if let Some(v) = octave {
                    ensure!((-1..=8).contains(&v), "Octave must be -1–8");
                }
                if let Some(v) = start {
                    self.ui.start = v;
                    self.ui.follow = false;
                }
                if let Some(v) = beats {
                    self.ui.beats = v;
                    self.ui.follow = false;
                }
                if let Some(v) = grid {
                    self.ui.grid = v;
                }
                if let Some(v) = param {
                    self.ui.param = v;
                }
                if let Some(v) = octave {
                    self.ui.octave = v;
                }
                self.normalize_selection();
                self.summary()["view"].take()
            }
            Command::Undo | Command::Redo => {
                let undo = matches!(command, Command::Undo);
                let before = self.session.project().name.clone();
                let label = if undo {
                    self.session.undo()?
                } else {
                    self.session.redo()?
                };
                if self.session.project().name != before {
                    self.saved_name = None;
                }
                self.changed();
                self.message(format!("{} · {label}", if undo { "Undo" } else { "Redo" }));
                json!({"label":label})
            }
            command => self.transport(command, author)?,
        };
        Ok(Outcome::Ready(data))
    }

    fn no_pending(&self) -> Result<()> {
        ensure!(
            self.session.variation().is_none(),
            "Keep or discard the take first"
        );
        Ok(())
    }

    fn focus_created(&mut self, created: &Created) {
        if let Some(&clip) = created.clips.first() {
            let _ = self.select(None, Some(clip), None, None);
        } else if let Some(&track) = created.tracks.first() {
            let _ = self.select(Some(track), None, None, None);
        } else if !created.notes.is_empty()
            && let Some(c) = self.clip()
        {
            let ids: std::collections::HashSet<_> = created.notes.iter().copied().collect();
            let notes: Vec<_> = c
                .notes
                .iter()
                .filter(|n| ids.contains(&n.id))
                .map(|n| n.id)
                .collect();
            if !notes.is_empty() {
                self.selection.notes = notes;
            }
        }
    }

    fn replace(
        &mut self,
        project: Project,
        label: &str,
        author: Author,
        name: Option<String>,
    ) -> Result<()> {
        self.no_pending()?;
        self.session.commit(label, author, Arc::new(project))?;
        self.saved_name = name;
        self.session.mark_saved(self.session.project().clone());
        self.stop(true);
        self.selection = Selection::first(self.session.project());
        self.ui = crate::ui::Ui::new(self.session.project());
        self.normalize_selection();
        self.update_engine();
        self.autosave = None;
        self.message(self.project().name.clone());
        Ok(())
    }

    pub fn schedule(&mut self, job: Job, author: Author, call: Option<Call>) {
        let Some(services) = &self.services else {
            self.report_error(call, "File service is not running".into());
            return;
        };
        let snapshot = if matches!(job, Job::Backup) {
            self.session.original()
        } else {
            self.session.project()
        };
        let work = Work {
            job,
            revision: self.session.revision(),
            snapshot: snapshot.clone(),
            author,
            call,
        };
        match services.submit.try_send(work) {
            Ok(()) => self.busy += 1,
            Err(
                std::sync::mpsc::TrySendError::Full(w)
                | std::sync::mpsc::TrySendError::Disconnected(w),
            ) => self.report_error(w.call, "File queue busy. Try again shortly.".into()),
        }
    }

    pub fn finish(&mut self, result: Completion) {
        self.busy = self.busy.saturating_sub(1);
        let Completion {
            done,
            revision,
            snapshot,
            author,
            call,
        } = result;
        let answer = done.and_then(|done| -> Result<Value> {
            let mut refresh = false;
            let data = match done {
                Done::Heard(mut value) => {
                    value["revision"] = revision.into();
                    value
                }
                Done::Files(catalog) => {
                    self.catalog = catalog;
                    serde_json::to_value(&self.catalog)?
                }
                Done::Opened(project, name) => {
                    ensure!(
                        revision == self.session.revision()
                            && self.preview.is_none()
                            && self.recording.is_none(),
                        "Song changed while opening. Try again."
                    );
                    self.replace(project, "Open session", author, name)?;
                    self.summary()
                }
                Done::Saved(path) => {
                    if Arc::ptr_eq(&snapshot, self.session.original()) {
                        self.session.mark_saved(snapshot);
                        self.saved_name =
                            path.file_stem().and_then(|s| s.to_str()).map(String::from);
                    }
                    self.message(format!("Saved · {}", file_label(&path)));
                    refresh = true;
                    json!({"path":path,"saved_revision":revision})
                }
                Done::PatchSaved(path) => {
                    self.message(format!("Saved sound · {}", file_label(&path)));
                    refresh = true;
                    json!({"path":path,"saved_revision":revision})
                }
                Done::PatchLoaded(sound, track, propose) => {
                    ensure!(
                        revision == self.session.revision()
                            && self.preview.is_none()
                            && self.recording.is_none(),
                        "Song changed during patch recall. Try again."
                    );
                    let label =
                        format!("Recall {}", sound.name.chars().take(55).collect::<String>());
                    let library = [(sound.name.clone(), sound.patch)];
                    let edits = vec![
                        Edit::Preset {
                            track,
                            name: sound.name.clone(),
                        },
                        Edit::Inserts {
                            track: Some(track),
                            effects: sound.inserts,
                        },
                        Edit::Track {
                            track,
                            name: None,
                            color: None,
                            muted: None,
                            solo: None,
                            gain: None,
                            pan: None,
                            reverb: Some(sound.reverb),
                            delay: Some(sound.delay),
                        },
                    ];
                    if propose {
                        self.session.propose(&label, author, edits, &library)?;
                        self.compare_selection = Some(self.selection.clone());
                        self.update_engine();
                    } else {
                        let change = self.session.stage(&edits, &library)?;
                        self.session.commit(&label, author, change.project)?;
                        self.changed();
                    }
                    self.select(Some(track), None, None, Some(Panel::Sound))?;
                    self.message(label);
                    self.summary()
                }
                Done::Exported(path) => {
                    self.message(format!("Exported · {}", file_label(&path)));
                    refresh = true;
                    json!({"path":path,"rendered_revision":revision})
                }
                Done::Imported(project, label, track) => {
                    ensure!(
                        revision == self.session.revision()
                            && self.preview.is_none()
                            && self.recording.is_none(),
                        "Song changed during import. Try again."
                    );
                    self.session.commit(&label, author, Arc::new(project))?;
                    self.select(Some(track), None, None, Some(Panel::Notes))?;
                    self.changed();
                    self.message(label);
                    self.summary()
                }
                Done::BackedUp => {
                    self.catalog.recovery = true;
                    Value::Null
                }
            };
            if refresh {
                self.schedule(Job::Files, Author::You, None);
            }
            Ok(data)
        });
        match answer {
            Ok(data) => {
                if let Some(call) = call {
                    call.respond(Response::success(self.session.revision(), data));
                }
            }
            Err(error) => self.report_error(call, format!("{error:#}")),
        }
    }

    pub fn summary(&self) -> Value {
        let p = self.session.project();
        let tracks: Vec<_> = p.tracks.iter().map(|t| {
            let clips: Vec<_> = t.clips.iter().enumerate().filter(|(i,c)|*i<16 || Some(c.id)==self.selection.clip)
                .map(|(_,c)|json!({"id":c.id,"name":c.name,"start":c.start,"length":c.length,"notes":c.notes.len(),"muted":c.muted})).collect();
            json!({"id":t.id,"name":t.name,"instrument":t.patch.instrument,"muted":t.muted,"solo":t.solo,
                "gain":t.gain,"pan":t.pan,"clip_count":t.clips.len(),"clips":clips})
        }).collect();
        let mut selection = self.selection.clone();
        let selected = selection.notes.len();
        selection.notes.truncate(256);
        let mut selection = json!(selection);
        selection["grid_fx"] = self.grid.is_effect().into();
        json!({
            "name":p.name, "bpm":p.bpm, "length":p.length, "swing":p.swing,"looping":p.looping,
            "loop_start":p.loop_start,"loop_end":p.loop_end,"master":p.master,"metronome":p.metronome,
            "next_id":self.session.next_id().max(p.next_id()), "tracks":tracks,
            "selection":selection, "selected_note_count":selected, "dragging":self.preview.is_some(),
            "transport":self.transport_state(),
            "view":{"start":self.ui.start,"beats":self.ui.beats,"grid":self.ui.grid,"param":self.ui.param,"octave":self.ui.octave},
            "undo":self.session.undoable(),"redo":self.session.redoable(),"dirty":self.session.dirty(),
            "variation":self.session.variation().map(|v|json!({"label":v.entry.label,"side":v.side,"author":v.entry.author})),
        })
    }
}

fn file_label(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn readable_track(t: &Track) -> Value {
    let mut track = t.clone();
    let sample = track.patch.sample.take();
    let mut value = json!(track);
    if let Some(sample) = sample {
        value["patch"]["sample"] = json!({"name":sample.name,"sample_rate":sample.sample_rate,"frame_count":sample.frames.len()});
    }
    value
}

fn readable_project(project: &Project) -> Value {
    let mut doc = project.clone();
    let tracks = std::mem::take(&mut doc.tracks);
    let mut value = json!(doc);
    value["tracks"] = tracks.iter().map(readable_track).collect();
    value
}
