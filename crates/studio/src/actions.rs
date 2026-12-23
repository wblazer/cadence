use crate::{
    storage::{Done, Job, Origin},
    studio::{Completion, Selection, Studio, Work, presets, songs},
};
use anyhow::{Context, Result, bail, ensure};
use cadence_bridge::Call;
use cadence_core::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) mod blood;
pub(crate) mod extensions;
mod inspection;
pub(crate) mod phrase;

#[cfg(test)]
mod tests;

enum Outcome {
    Ready(Value),
    Later(Job),
    WaitForPrint,
}

impl Studio {
    pub(crate) fn suggested_name(&self) -> &str {
        self.saved
            .as_ref()
            .map(|file| file.name.as_str())
            .or(self.ui.dropped_name.as_deref())
            .unwrap_or(&self.session.project().name)
    }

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
                | Command::Tracks { .. }
                | Command::Project
                | Command::Launcher { .. }
                | Command::Conductor { .. }
                | Command::Library
                | Command::Extension { .. }
                | Command::CheckExtension { .. }
                | Command::Plugins { .. }
                | Command::Track { .. }
                | Command::Clip { .. }
                | Command::Takes { .. }
                | Command::ChordPalette { .. }
                | Command::FormChart { .. }
                | Command::History
                | Command::Variation { .. }
                | Command::Phrases { .. }
        );
        self.execute(command, Author::Agent, Some(call));
        changed
    }

    fn execute(&mut self, command: Command, author: Author, call: Option<Call>) {
        match self.run_command(command, author) {
            Ok(Outcome::Later(job)) => self.schedule(job, author, call),
            Ok(Outcome::WaitForPrint) => self.printing.reply = call,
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
        let observing = matches!(
            command,
            Command::Status
                | Command::Tracks { .. }
                | Command::Project
                | Command::Launcher { .. }
                | Command::Conductor { .. }
                | Command::Track { .. }
                | Command::Clip { .. }
                | Command::Takes { .. }
                | Command::ChordPalette { .. }
                | Command::FormChart { .. }
                | Command::Library
                | Command::Extensions { .. }
                | Command::Extension { .. }
                | Command::CheckExtension { .. }
                | Command::Plugins { .. }
                | Command::History
                | Command::Variation { .. }
                | Command::Phrases { .. }
                | Command::Files
                | Command::Listen { .. }
        );
        if self.launcher.active()
            && !observing
            && !matches!(
                command,
                Command::Launch { .. } | Command::Panic | Command::NoteOff { .. }
            )
        {
            bail!("Clip launcher owns playback. Finish the jam or go back to the timeline first.");
        }
        if self.input.take.is_some() && !observing {
            bail!(
                "A musician is recording or reviewing audio. Wait until the take is added or discarded."
            );
        }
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
                    | Command::SelectClips { .. }
                    | Command::View { .. }
            )
        {
            bail!("A musician is recording. Wait for the take to finish.");
        }
        if (self.hand_editing() || self.ui.editing_dialog() || self.midi_input.performing())
            && author == Author::Agent
            && !observing
            && !matches!(command, Command::Panic | Command::NoteOff { .. })
        {
            bail!(
                "A hand edit is in progress. Wait for the musician to finish and inspect status."
            );
        }
        if self.recording.is_some()
            && command.requires_revision()
            && !matches!(command, Command::Record { enabled: false })
        {
            bail!("Stop recording before changing the song");
        }
        let data = match command {
            Command::Status => self.summary(),
            Command::Launcher { offset, limit } => {
                self.launcher_info(offset.unwrap_or(0), limit.unwrap_or(48))?
            }
            Command::Launch { generation, action } => self.launch(generation, action, author)?,
            Command::Extensions { .. }
            | Command::Extension { .. }
            | Command::RunExtension { .. }
            | Command::CheckExtension { .. } => {
                return self.extension_command(command, author);
            }
            Command::Tracks { offset, limit } => {
                let offset = offset.unwrap_or(0);
                let limit = limit.unwrap_or(48);
                ensure!((1..=256).contains(&limit), "limit must be 1–256");
                let project = self.session.project();
                let total = project.tracks.len();
                let rows: Vec<_> = project.tracks.iter().enumerate().skip(offset).take(limit)
                    .map(|(index,t)| json!({
                        "index":index, "id":t.id, "name":t.name, "instrument":t.patch.instrument,
                        "muted":t.muted, "solo":t.solo, "gain":t.gain, "pan":t.pan,
                        "output":t.routing.output, "send_count":t.routing.sends.len(),
                        "duck_source": t.routing.duck.map(|d| d.source),
                        "print_source": t.print_source,
                        "clip_count":t.clips.len(), "peak":self.status.tracks.get(index),
                    })).collect();
                let end = offset + rows.len();
                json!({"total":total, "offset":offset, "tracks":rows,
                    "voice_warning":self.engine.as_ref().and_then(|engine| engine.voice_warning()),
                    "next_offset":(end < total).then_some(end),"next_id":self.session.next_id().max(project.next_id())})
            }
            Command::Project => readable_project(self.session.project()),
            command @ Command::Conductor { .. } => self.conductor_info(command)?,
            Command::FormChart { bars } => {
                serde_json::to_value(form::chart(self.session.project(), bars)?)?
            }
            Command::ChordPalette { clip, key } => serde_json::to_value(harmony::palette(
                self.session.project(),
                clip.or(self.selection.clip),
                key.as_deref(),
            )?)?,
            Command::Track { track } => {
                let t = self
                    .session
                    .project()
                    .track(track)
                    .context("No such track")?;
                readable_track(self.session.project(), t)
            }
            Command::Takes {
                clip,
                offset,
                limit,
            } => crate::takes::describe(
                self.session.project(),
                clip,
                offset.unwrap_or(0),
                limit.unwrap_or(48),
            )?,
            Command::Clip {
                clip,
                offset,
                limit,
            } => {
                let (t, c) = self.session.project().clip(clip).context("No such clip")?;
                let mut v = inspection::clip_page(c, offset, limit)?;
                v["track"] = t.id.into();
                if let Some(a) = c.audio
                    && let Some(sample) = self.session.project().sample(a.source)
                {
                    v["media"] = sample_info(sample);
                    v["media"]["id"] = a.source.into();
                }
                v
            }
            Command::Plugins { id, offset, limit } => self.plugin_catalog(id, offset, limit)?,
            Command::PrintPlugins { track } => {
                self.no_pending()?;
                self.start_print(track, cadence_audio::PrintSpan::Plugins, author)?;
                return Ok(Outcome::WaitForPrint);
            }
            Command::PrintTrack { track } => {
                self.no_pending()?;
                self.start_print(track, cadence_audio::PrintSpan::Track, author)?
            }
            Command::CancelPrint { job } => self.cancel_print(job, author)?,
            Command::ReturnToSource { track, source } => {
                self.no_pending()?;
                self.return_to_source(track, source, author)?;
                return Ok(Outcome::WaitForPrint);
            }
            Command::Library => json!({
                "songs":songs().iter().map(|p|json!({"name":p.name,"bpm":p.bpm,"tracks":p.tracks.len(),"beats":p.length})).collect::<Vec<_>>(),
                "presets":presets().iter().map(|(name,p)| {
                    let mut item = json!({"name":name,"instrument":p.instrument});
                    if let Some(graph) = &p.graph {
                        item["grid_nodes"] = graph.nodes.len().into();
                    }
                    if let Some(fx) = &p.fx_graph {
                        item["fx_grid"] = json!(fx.name);
                    }
                    item
                }).collect::<Vec<_>>(),
                "graphs":cadence_grid::presets().into_iter().map(|(name,g)|json!({"name":name,"graph":g})).collect::<Vec<_>>(),
                "fx_graphs":cadence_grid::effect_presets().into_iter().map(|(name,g)|json!({"name":name,"graph":g})).collect::<Vec<_>>(),
            }),
            Command::Files => return Ok(Outcome::Later(Job::Files)),
            Command::Listen {
                start,
                beats,
                side,
                audio,
            } => {
                let pending = self.session.variation();
                ensure!(
                    side.is_none() || pending.is_some(),
                    "No A/B take to listen to"
                );
                let length = pending.map_or(self.session.project().length, |v| {
                    v.change.project.length.max(self.session.original().length)
                });
                let start = start
                    .or_else(|| side.and_then(|_| self.cue.as_ref().map(|c| c.start)))
                    .unwrap_or_else(|| self.clip().map_or(0., |c| c.start));
                let beats = beats.unwrap_or(8.);
                ensure!(
                    (0. ..length).contains(&start) && beats.is_finite() && beats > 0.,
                    "Use a start inside the song and a positive beat span"
                );
                let variation = pending.map(|v| (side.unwrap_or(v.side), v.entry.label.clone()));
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
            Command::Variation {
                clip,
                offset,
                limit,
            } => inspection::variation(
                &self.session,
                self.cue.as_ref(),
                review::ReviewPage {
                    clip,
                    offset,
                    limit,
                },
            )?,
            Command::Phrases {
                phrase,
                clip,
                start,
                beats,
                clips,
            } => phrase::read(&self.session, phrase, clip, start, beats, &clips)?,
            Command::Phrase { action } => self.phrase(action, author)?,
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
            Command::Recover { slot } => {
                self.no_pending()?;
                return Ok(Outcome::Later(Job::Recover(slot)));
            }
            Command::Save { name, overwrite } => {
                self.no_pending()?;
                let expected = if name.is_none() && overwrite {
                    Some(self.saved.clone().context(
                        "No file is bound to this song. Choose a name before overwriting.",
                    )?)
                } else {
                    None
                };
                let name = name.unwrap_or_else(|| self.suggested_name().to_owned());
                return Ok(Outcome::Later(Job::Save {
                    name,
                    overwrite,
                    expected,
                }));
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
                range,
                if_side,
                start,
                end,
                tail,
                max_zip_bytes,
                preview,
                overwrite,
            } => {
                ensure!(
                    max_zip_bytes.is_none() || (format == Format::Stems && !preview),
                    "Use max_zip_bytes only when writing a stems ZIP, not during preview."
                );
                let p = self.session.project();
                let side = self.session.variation().map_or(Side::A, |v| v.side);
                ensure!(
                    if_side.is_none_or(|wanted| wanted == side),
                    "The active side changed. Inspect the comparison and export again."
                );
                let (span, clips) = self.export_span(range, start, end)?;
                let plan = crate::storage::export::Export {
                    format,
                    max_zip_bytes,
                    rate: sample_rate.unwrap_or(48000),
                    range,
                    span,
                    tail: tail.unwrap_or(if range == ExportRange::Song && format != Format::Midi {
                        ExportTail::Release
                    } else {
                        ExportTail::Exact
                    }),
                    clips,
                    variation: self
                        .session
                        .variation()
                        .map(|v| (v.side, v.entry.label.clone())),
                };
                plan.validate(p)?;
                if preview {
                    ensure!(!overwrite, "Do not set overwrite for an export preview.");
                    return Ok(Outcome::Ready(
                        json!({"preview":true,"bounce":plan.describe(p, &crate::storage::home().join("exports"))?}),
                    ));
                }
                ensure!(
                    !overwrite || name.is_some() || self.suggested_name() == p.name,
                    "The file and song have different names. Specify the export name to overwrite."
                );
                return Ok(Outcome::Later(Job::Export {
                    name: name.unwrap_or_else(|| self.suggested_name().to_owned()),
                    plan,
                    overwrite,
                }));
            }
            Command::Import {
                name,
                track,
                beat,
                sampler,
                alongside,
            } => {
                self.no_pending()?;
                let beat = beat.unwrap_or(0.);
                ensure!(
                    (0. ..MAX_BEATS).contains(&beat),
                    "Choose a beat inside the song"
                );
                if !alongside.is_empty() {
                    ensure!(
                        track.is_none() && !sampler,
                        "Stack audio on new tracks only"
                    );
                    let sources = std::iter::once(name)
                        .chain(alongside)
                        .map(crate::storage::Source::Managed)
                        .collect();
                    return Ok(Outcome::Later(Job::StackSources {
                        sources,
                        beat,
                        next_id: self.session.next_id(),
                    }));
                }
                return Ok(Outcome::Later(Job::Import {
                    source: crate::storage::Source::Managed(name),
                    sampler,
                    track,
                    beat,
                    next_id: self.session.next_id(),
                }));
            }
            Command::Edit { label, edits } => {
                self.check_plugin_edits(&edits, author)?;
                ensure!(
                    author != Author::Agent
                        || !edits.iter().any(|e| matches!(e, Edit::Comp { .. })),
                    "Use propose to audition a comp before keeping it"
                );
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
                    self.focus_batch(
                        matches!(edits.as_slice(), [Edit::Arrange { .. }]),
                        &change.created,
                    );
                    self.changed();
                    if author == Author::Agent {
                        self.message(format!("Agent · {label}"));
                    }
                }
                json!({"changed":changed,"created":change.created,"undo":self.session.undoable()})
            }
            Command::Propose { label, edits } => {
                let group = matches!(edits.as_slice(), [Edit::Arrange { .. }]);
                self.check_plugin_edits(&edits, author)?;
                self.session.propose(&label, author, edits, presets())?;
                self.prepare_comparison(None);
                let created = self.session.variation().unwrap().change.created.clone();
                self.focus_batch(group, &created);
                self.normalize_selection();
                self.update_engine();
                let review = self
                    .session
                    .review(Default::default())?
                    .map(review::Review::brief);
                json!({"label":label,"side":"b","created":created,"cue":self.cue.as_ref().map(|c|c.state()),"review":review})
            }
            Command::Sketch {
                cells,
                start,
                repeats,
            } => {
                ensure!(
                    self.headless,
                    "Sketch needs the Blood studio and cadence-notation"
                );
                self.no_pending()?;
                ensure!(cells.len() <= 120, "Use up to 120 bytes of score cells");
                ensure!(
                    (0.0..self.project().length).contains(&start),
                    "Start inside the song"
                );
                return Ok(Outcome::Later(Job::Sketch {
                    cells,
                    start,
                    repeats: repeats.unwrap_or(1),
                    next_id: self.session.next_id(),
                }));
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
                self.stage_idea(idea, author)?
            }
            Command::Form { order } => {
                self.no_pending()?;
                let idea = form::plan(self.session.original(), self.session.next_id(), &order)?;
                let start = idea.start;
                let mut data = self.stage_idea(idea, author)?;
                self.focus_form_at(start);
                data["length"] = self.session.project().length.into();
                data["cue"] = self.cue.as_ref().map(|cue| cue.state()).into();
                data
            }
            Command::Chords {
                clip,
                key,
                degrees,
                feel,
            } => {
                self.no_pending()?;
                let idea = harmony::plan(
                    self.session.original(),
                    self.session.next_id(),
                    clip.or(self.selection.clip),
                    key.as_deref(),
                    &degrees,
                    feel,
                )?;
                self.stage_idea(idea, author)?
            }
            Command::Melody { clip, snap } => {
                self.no_pending()?;
                ensure!(
                    !self.melody_busy,
                    "Already finding a melody. Wait for that pass to finish."
                );
                ensure!(
                    !self.hand_editing(),
                    "Finish your hand edit before finding a melody."
                );
                let target = clip
                    .or(self.selection.clip)
                    .context("Select an audio clip first")?;
                ensure!(
                    !self
                        .session
                        .project()
                        .clip(target)
                        .is_some_and(|(_, c)| c.takes.is_some()),
                    "Print the comp before extracting Melody"
                );
                ensure!(
                    self.session
                        .project()
                        .clip(target)
                        .is_some_and(|(_, c)| c.audio.is_some()),
                    "Select an audio clip with a single voice, whistle or lead."
                );
                return Ok(Outcome::Later(Job::Melody {
                    clip: target,
                    snap,
                    next_id: self.session.next_id(),
                    implicit: clip.is_none(),
                }));
            }
            Command::Stretch(request) => {
                self.no_pending()?;
                self.start_stretch(request, author)?
            }
            Command::CancelStretch { job } => self.cancel_stretch(job, author)?,
            Command::Compare { side } => {
                let previous = self.session.variation().map(|v| v.side);
                self.session.compare(side)?;
                if previous != Some(side)
                    && let Some(other) = &mut self.compare_selection
                {
                    std::mem::swap(&mut self.selection, other);
                    self.ui.clip_focus = !self.selection.clips.is_empty();
                    let viewport = (self.ui.start, self.ui.beats);
                    self.ui.focus_clip(self.session.project(), &self.selection);
                    (self.ui.start, self.ui.beats) = viewport;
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
                self.ui.clip_focus = !self.selection.clips.is_empty();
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
                self.ui.clip_focus = !self.selection.clips.is_empty();
                self.normalize_selection();
                self.update_engine();
                self.message("Restored original");
                json!({"discarded":true})
            }
            Command::SelectClips { clips, anchor } => {
                self.select_clips(&clips, anchor)?;
                self.summary()["selection"].take()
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
                track_offset,
                follow,
                grid,
                record_snap,
                param,
                octave,
            } => {
                self.directed += u64::from(author == Author::Agent);
                if let Some(v) = start {
                    ensure!(
                        (0. ..self.timeline().length).contains(&v),
                        "Invalid start beat"
                    );
                }
                if let Some(v) = beats {
                    ensure!((0.25..=MAX_BEATS).contains(&v), "Invalid visible length");
                }
                if let Some(row) = track_offset {
                    ensure!(row < self.project().tracks.len(), "Invalid track offset");
                }
                if let Some(v) = grid {
                    ensure!((1. / 64. ..=4.).contains(&v), "Grid must be 1/64–4 beats");
                }
                if let Some(v) = octave {
                    ensure!((-1..=8).contains(&v), "Octave must be -1–8");
                }
                if let Some(v) = start {
                    self.ui.start = v;
                }
                if let Some(v) = beats {
                    self.ui.beats = v;
                }
                if let Some(row) = track_offset {
                    let last_page = self
                        .project()
                        .tracks
                        .len()
                        .saturating_sub(self.ui.live.layout.get().visible);
                    self.ui.track_offset.set(row.min(last_page));
                }
                self.ui.follow =
                    follow.unwrap_or(self.ui.follow && start.is_none() && beats.is_none());
                if let Some(v) = grid {
                    self.ui.grid = v;
                }
                if let Some(v) = record_snap {
                    self.ui.record_snap = v;
                }
                if let Some(v) = param {
                    self.ui.param = v;
                }
                if let Some(v) = octave {
                    self.ui.octave = v;
                }
                self.normalize_selection();
                if follow == Some(true) {
                    self.follow_playhead();
                }
                self.view_state()
            }
            Command::Undo | Command::Redo => {
                let undo = matches!(command, Command::Undo);
                let switches_song = if undo {
                    self.session.undoable()
                } else {
                    self.session.redoable()
                }
                .is_some_and(|entry| entry.switches_song);
                let before = self.session.project().name.clone();
                let label = if undo {
                    self.session.undo()?
                } else {
                    self.session.redo()?
                };
                if switches_song {
                    self.score = None;
                    self.midi_input = Default::default();
                    self.opened_at = self.session.revision();
                    self.stop(true);
                    self.selection = Selection::first(self.session.project());
                    self.ui = crate::ui::Ui::new(self.session.project());
                }
                if switches_song || self.session.project().name != before {
                    self.saved = None;
                }
                self.changed();
                if !switches_song {
                    self.restore_phrase(undo);
                }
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

    fn stage_idea(&mut self, idea: ideas::Idea, author: Author) -> Result<Value> {
        self.session
            .propose(&idea.label, author, idea.edits, presets())?;
        self.prepare_comparison(Some((idea.start, idea.start + idea.beats)));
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
        Ok(
            json!({"label":idea.label,"summary":idea.summary,"start":idea.start,"beats":idea.beats,
            "side":"b","created":created}),
        )
    }

    fn focus_batch(&mut self, group: bool, created: &Created) {
        if group && !created.clips.is_empty() {
            let _ = self.select_clips(&created.clips, None);
        } else {
            self.focus_created(created);
        }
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
                self.ui.clip_focus = false;
            }
        }
    }

    pub(crate) fn focus_form_at(&mut self, beat: f64) {
        let preferred = self.compare_selection.as_ref().and_then(|s| s.track);
        let measure = self.session.project().measure(beat);
        let bar = form::Block {
            start: measure.start,
            beats: measure.end - measure.start,
            mute: vec![],
        };
        let target = bar
            .phrases(self.session.project())
            .filter(|p| p.clip.start + p.clip.length > beat)
            .min_by_key(|p| (p.clip.start > beat, Some(p.track.id) != preferred))
            .map(|p| (p.clip.id, p.clip.start, p.clip.length));
        if let Some((id, start, length)) = target {
            let _ = self.select(None, Some(id), None, None);
            let visible = self.ui.note_beats;
            if beat >= start + visible {
                self.ui.note_start = ((beat - start) / visible).floor() * visible;
                self.ui.note_start = self.ui.note_start.min((length - visible).max(0.));
            }
        }
    }

    pub(crate) fn replace(
        &mut self,
        project: Project,
        label: &str,
        author: Author,
        saved: Option<crate::storage::Saved>,
    ) -> Result<()> {
        self.no_pending()?;
        self.session.open_document(label, author, project)?;
        self.score = None;
        self.native_clean = Arc::downgrade(self.session.original());
        self.midi_input = Default::default();
        self.saved = saved;
        self.opened_at = self.session.revision();
        self.stop(true);
        self.selection = Selection::first(self.session.project());
        self.ui = crate::ui::Ui::new(self.session.project());
        self.grid = Default::default();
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
        let snapshot = match &job {
            Job::Backup => self.session.original().clone(),
            Job::Listen {
                variation: Some((side, _)),
                ..
            } if self.session.variation().is_some() => {
                let a = self.session.original();
                let b = &self.session.variation().unwrap().change.project;
                let mut projected = match side {
                    Side::A => a,
                    Side::B => b,
                }
                .clone();
                let length = a.length.max(b.length);
                if projected.length < length {
                    Arc::make_mut(&mut projected).length = length;
                }
                projected
            }
            _ => self.session.project().clone(),
        };
        let melody = matches!(job, Job::Melody { .. });
        let extension = matches!(job, Job::Extension(_));
        let work = Work {
            job,
            revision: self.session.revision(),
            snapshot,
            author,
            call,
        };
        match services.submit.try_send(work) {
            Ok(()) => {
                self.busy += 1;
                self.melody_busy |= melody;
                self.extensions.busy |= extension;
            }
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
            let can_stage = revision == self.session.revision()
                && !self.launcher.active()
                && Arc::ptr_eq(&snapshot, self.session.project())
                && self.session.variation().is_none()
                && !self.hand_editing()
                && (author != Author::Agent
                    || !(self.ui.editing_dialog() || self.midi_input.performing()))
                && self.recording.is_none()
                && self.input.take.is_none();
            let data = match done {
                Done::Extension(answer) => self.finish_extension(answer, author, can_stage, revision)?,
                Done::Sketch(idea) => {
                    ensure!(can_stage, "Song changed while reading the sketch. Inspect the latest revision before trying again.");
                    self.stage_idea(idea, author)?
                }
                Done::Melody { result, selection } => {
                    self.melody_busy = false;
                    if author == Author::You && !self.showing(crate::ui::Modal::Melody) {
                        return Ok(Value::Null);
                    }
                    ensure!(can_stage, "Song changed while finding the melody. Inspect the latest revision and try again.");
                    ensure!(selection.is_none() || selection == self.selection.clip, "Selected clip changed. Choose the phrase again.");
                    let melody = result?;
                    let mut response = self.stage_idea(melody.idea,author)?;
                    if let (Some(cue),Some(take)) = (&mut self.cue,self.session.variation()) {
                        cue.attach_melody(melody.analysis.clone(), &take.change.created.notes);
                    }
                    response["analysis"] = melody.analysis;
                    if author == Author::You {
                        self.dismiss();
                    }
                    response
                }
                Done::Heard(mut value) => {
                    value["revision"] = revision.into();
                    value
                }
                Done::Files(catalog) => {
                    if self.catalog.imports != catalog.imports {
                        self.imports_refreshed();
                    }
                    self.catalog = catalog;
                    serde_json::to_value(&self.catalog)?
                }
                Done::Printed(project,id) => {
                    ensure!(can_stage, "Song changed during print. Try again.");
                    self.session.commit("Print comp", author, Arc::new(project))?;
                    self.changed();
                    self.select(None,Some(id),Some(vec![]),Some(Panel::Notes))?;
                    self.message("Printed · Editable comp muted underneath");
                    self.summary()
                }
                Done::Opened(project, origin) => {
                    ensure!(
                        can_stage,
                        "Song changed while opening. Try again."
                    );
                    let (saved, suggested) = match origin {
                        Origin::Managed(saved) => (Some(saved), None),
                        Origin::Copy(name) => (None, name),
                    };
                    self.replace(project, "Open session", author, saved)?;
                    self.ui.dropped_name = suggested;
                    let missing = self.project().sources().find(|s| s.missing()).map(|s| s.name.clone());
                    if let Some(name) = missing {
                        self.error(format!("Missing audio · {name} · Drop the original or open Import to relink"));
                    }
                    self.summary()
                }
                Done::Saved(path, saved) => {
                    let sidecar = snapshot.sources().any(|s| s.disk.is_some())
                        .then(|| crate::storage::media_folder(&path));
                    if revision >= self.opened_at {
                        self.native_clean = Arc::downgrade(&snapshot);
                        self.session.mark_saved(snapshot);
                        self.saved = Some(saved);
                        self.ui.dropped_name = None;
                    }
                    self.message(if sidecar.is_some() {
                        format!("Saved with media · Move {} and its .media folder together", file_label(&path))
                    } else {
                        format!("Saved · {}", file_label(&path))
                    });
                    refresh = true;
                    json!({"path":path,"saved_revision":revision,"media_folder":sidecar})
                }
                Done::PatchSaved(path, sidecar) => {
                    let suffix = if sidecar.is_some() { " + .media folder" } else { "" };
                    self.message(format!("Saved sound · {}{suffix}", file_label(&path)));
                    refresh = true;
                    json!({"path":path,"saved_revision":revision,"media_folder":sidecar})
                }
                Done::PatchLoaded(sound, track, propose) => {
                    ensure!(
                        can_stage,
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
                        Edit::PluginRack {
                            track,
                            plugins: sound.plugins,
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
                    self.check_plugin_edits(&edits, author)?;
                    if propose {
                        self.session.propose(&label, author, edits, &library)?;
                        self.prepare_comparison(None);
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
                Done::Exported(path, mut result) => {
                    self.message(format!("Exported · {}", file_label(&path)));
                    refresh = true;
                    result["path"] = json!(path);
                    result["rendered_revision"] = revision.into();
                    result
                }
                Done::Relinked(project, count) => {
                    ensure!(can_stage, "Song changed during relink. Try again.");
                    self.session.commit("Relink audio", author, Arc::new(project))?;
                    self.changed();
                    let left = self.project().sources().filter(|s| s.missing()).count();
                    self.message(if left == 0 {
                        "Audio restored · Save As to collect a complete copy".to_owned()
                    } else {
                        format!("Relinked {count} · {left} missing")
                    });
                    self.summary()
                }
                Done::PreparedSource(ticket, audio) => {
                    self.source_ready(ticket, audio);
                    Value::Null
                }
                Done::Imported(project, label, track) => {
                    ensure!(
                        can_stage,
                        "Song changed during import. Try again."
                    );
                    let clip = project.track(track).and_then(|t| {
                        t.clips
                            .iter()
                            .find(|c| self.session.project().clip(c.id).is_none())
                            .map(|c| c.id)
                    });
                    self.session.commit(&label, author, Arc::new(project))?;
                    self.select(Some(track), clip, None, Some(Panel::Notes))?;
                    self.changed();
                    self.message(label);
                    self.summary()
                }
                Done::BackedUp(slots) => {
                    self.catalog.recovery = !slots.is_empty();
                    self.catalog.recovery_slots = slots;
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

    fn view_state(&self) -> Value {
        let ui = &self.ui;
        let layout = ui.live.layout.get();
        let mut view = json!({
            "start":ui.start, "beats":ui.beats, "grid":ui.grid, "record_snap":ui.record_snap,
            "param":ui.param, "octave":ui.octave, "follow":ui.follow,
            "track_offset":layout.offset(self), "visible_tracks":layout.visible,
        });
        if let Some(roll) = self.roll_status() {
            view["roll"] = roll;
        }
        view
    }

    pub fn summary(&self) -> Value {
        let p = self.session.project();
        let tracks: Vec<_> = p.tracks.iter().map(|t| {
            let clips: Vec<_> = t.clips.iter().enumerate().filter(|(i,c)|*i<16 || Some(c.id)==self.selection.clip)
                .map(|(_,c)| {
                    let mut v = json!({"id":c.id,"name":c.name,"start":c.start,"length":c.length,"notes":c.notes.len(),"muted":c.muted});
                    if !c.performance.is_empty() {
                        v["performance_points"] = c.performance.len().into();
                    }
                    if let Some(a) = c.audio {
                        v["audio"] = json!(a);
                    }
                    if let Some(stack)=&c.takes {
                        v["take_count"]=stack.lanes.len().into();
                        v["phrase_count"]=stack.picks.len().into();
                    }
                    v
                }).collect();
            json!({"id":t.id,"name":t.name,"instrument":t.patch.instrument,"muted":t.muted,"solo":t.solo,
                "gain":t.gain,"pan":t.pan,"clip_count":t.clips.len(),"clips":clips})
        }).collect();
        let mut selection = self.selection.clone();
        let selected = selection.notes.len();
        selection.notes.truncate(256);
        let mut selection = json!(selection);
        selection["grid_fx"] = self.grid.is_effect().into();
        selection["clips"] = json!(self.clip_ids());
        let mut status = json!({
            "name":p.name, "bpm":p.bpm, "length":p.length, "swing":p.swing,"looping":p.looping,
            "save_name":self.suggested_name(),"save_bound":self.saved.is_some(),
            "seconds":p.seconds_at(p.length),"bars":p.bars_until(p.length),
            "tempo_changes":p.conductor.tempos().len(),"meter_changes":p.conductor.meters().len(),
            "loop_start":p.loop_start,"loop_end":p.loop_end,"master":p.master,"metronome":p.metronome,
            "next_id":self.session.next_id().max(p.next_id()), "tracks":tracks,
            "selection":selection, "selected_note_count":selected, "dragging":self.hand_editing() || self.midi_input.performing(),
            "melody_busy":self.melody_busy,
            "stretch":self.stretch.status(self.session.revision()),
            "print":self.printing.status(self.session.revision()),
            "transport":self.transport_state(),
            "view":self.view_state(),
            "undo":self.session.undoable(),"redo":self.session.redoable(),"dirty":self.dirty(),
            "variation":self.session.variation().map(|v|json!({"label":v.entry.label,"side":v.side,"author":v.entry.author})),
        });
        if let Some(link) = &self.score {
            status["score"] = json!({"path":link.path(),"status":link.status(),"trouble":link.trouble(),"conflict":link.conflict()});
        }
        if self.ui.editing_dialog() {
            status["editing_dialog"] = true.into();
        }
        if let Some(e) = &self.input.editor {
            let progress = self
                .input
                .take
                .as_ref()
                .and_then(|t| t.levels)
                .and_then(|l| e.progress(l.seconds));
            status["take_editor"] = json!({
                "clip":e.clip,"range":e.range,"view":e.view,"lane_count":e.count(),
                "phrase_count":e.stack().map_or(0,|t|t.picks.len()),"selected_lane":e.selected,
                "setup":e.setup,"cycle":e.cycle,"count_left":e.count_left(),"pass_progress":progress,
                "audition":e.listening.map(|l|match l{crate::takes::Listen::Comp=>"comp".to_string(),crate::takes::Listen::Lane(id)=>format!("lane {id}")}),
                "draft":e.changed()
            });
        }
        let missing: Vec<_> = p
            .sources()
            .filter(|s| s.missing())
            .map(|s| sample_info(s))
            .collect();
        if !missing.is_empty() {
            status["missing_media"] = missing.into();
            status["relink"] = json!(
                "Import the matching original audio or collected WAV for each missing source, then save under a new name."
            );
        }
        status
    }
}

fn file_label(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn sample_info(sample: &Sample) -> Value {
    let mut info = json!({"name":sample.name,"sample_rate":sample.sample_rate,"frame_count":sample.frame_count(),"seconds":sample.seconds()});
    if let Some(disk) = &sample.disk {
        info["disk"] = json!({"file":disk.filename(),"bytes":disk.bytes(),"online":disk.online()});
    }
    info
}

fn readable_track(project: &Project, t: &Track) -> Value {
    let mut track = t.clone();
    track.patch.sample = None;
    let mut value = json!(track);
    if let Some(sample) = project.sampler(t) {
        value["patch"]["sample"] = sample_info(sample);
        if let Some(id) = t.key_source() {
            value["patch"]["sample"]["id"] = id.into();
        }
    }
    value
}

fn readable_project(project: &Project) -> Value {
    let mut doc = project.clone();
    let tracks = std::mem::take(&mut doc.tracks);
    let media = std::mem::take(&mut doc.media);
    let mut value = json!(doc);
    value["tracks"] = tracks.iter().map(|t| readable_track(project, t)).collect();
    if !media.is_empty() {
        value["media"] = media
            .iter()
            .map(|m| json!({"id":m.id,"sample":sample_info(&m.sample)}))
            .collect();
    }
    value
}
