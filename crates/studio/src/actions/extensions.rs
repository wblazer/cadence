use super::{Outcome, Studio};
use crate::{storage::Job, ui::Modal};
use anyhow::{Context, Result, ensure};
use cadence_core::{Author, Command, Panel, Project};
use cadence_extensions::{API, Catalog, Diagnostic, Params, Plan, Script};
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) mod maker;
pub(crate) mod shelf;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct State {
    pub catalog: Catalog,
    pub generation: u64,
    pub busy: bool,
    pub selected: String,
    pub params: Params,
    pub seed: u32,
    pub draft: Option<Box<maker::Draft>>,
    pub serial: u64,
}

impl State {
    pub fn choose(&mut self, id: String) {
        self.selected = id;
        self.params.clear();
        self.seed = 0;
        self.serial += 1;
    }

    fn replace(&mut self, catalog: Result<Catalog>) {
        let new = catalog.unwrap_or_else(|e| Catalog {
            issues: vec![Diagnostic {
                file: "extensions".into(),
                error: format!("{e:#}"),
            }],
            ..Catalog::default()
        });
        let old = self.catalog.get(&self.selected).ok();
        let next = new.get(&self.selected).ok();
        if old
            .zip(next)
            .is_none_or(|(a, b)| a.script.source != b.script.source)
        {
            self.choose(self.selected.clone());
        }
        self.catalog = new;
        self.generation += 1;
    }

    fn list(&self) -> Value {
        let entries:Vec<_> = self.catalog.entries.iter().map(|e|{
            let m = &e.script.manifest;
            json!({"id":m.id,"name":m.name,"version":m.version,"target":m.target,"about":m.about,
                "writes":e.script.writes,"uses_seed":e.script.uses_seed,
                "builtin":e.file.is_none(),"file":e.file,"params":m.controls.iter().map(|c|&c.key).collect::<Vec<_>>()})
        }).collect();
        json!({"api":API,"generation":self.generation,"folder":crate::storage::home().join("extensions"),"extensions":entries,"issues":self.catalog.issues})
    }
}

pub(crate) enum Task {
    Refresh,
    Maker(maker::Operation),
    Shelf(shelf::Shelf),
    Check {
        source: String,
        clip: u64,
        notes: Vec<u64>,
        params: Params,
        seed: u32,
        next_id: u64,
    },
    Run {
        script: Arc<Script>,
        selection: Focus,
        params: Params,
        seed: u32,
    },
}

pub(crate) struct Focus {
    clip: u64,
    notes: Vec<u64>,
    generation: u64,
    serial: u64,
}

pub(crate) enum Answer {
    Refreshed(Result<Catalog>),
    Maker(maker::Reply),
    Shelf(Option<Catalog>, Result<Value>),
    Checked(Result<Value>),
    Ran {
        selection: Focus,
        name: String,
        id: String,
        plan: Result<Plan>,
    },
}

impl Task {
    pub(crate) fn run(self, project: &Project, path: &std::path::Path) -> Answer {
        match self {
            Self::Refresh => Answer::Refreshed(Catalog::managed(path)),
            Self::Maker(op) => Answer::Maker(op.run(path)),
            Self::Shelf(shelf) => {
                let (catalog, data) = shelf.run(path);
                Answer::Shelf(catalog, data)
            }
            Self::Check {
                source,
                clip,
                notes,
                params,
                seed,
                next_id,
            } => Answer::Checked((|| {
                let script = Script::parse(source)?;
                let plan = script.plan(project, clip, &notes, &params, seed)?;
                let change = project.apply(&plan.edits, next_id, &[])?;
                ensure!(
                    change.project.as_ref() != project,
                    "Take B would be identical to A"
                );
                Ok(
                    json!({"manifest":script.manifest,"summary":plan.summary,"clip":clip,"notes":notes,"staged":false,
                        "writes":script.writes,"uses_seed":script.uses_seed}),
                )
            })()),
            Self::Run {
                script,
                selection,
                params,
                seed,
            } => {
                let plan = script.plan(project, selection.clip, &selection.notes, &params, seed);
                Answer::Ran {
                    selection,
                    name: script.manifest.name.clone(),
                    id: script.manifest.id.clone(),
                    plan,
                }
            }
        }
    }
}

impl Studio {
    fn check_focus(&self, focus: &Focus) -> Result<()> {
        ensure!(
            focus.generation == self.extensions.generation,
            "Extension catalog changed. Read the extension again before trying it."
        );
        let mut current = self.selection.notes.clone();
        current.sort_unstable();
        ensure!(
            self.selection.clip == Some(focus.clip) && current == focus.notes,
            "Stale clip or note selection. Inspect the current selection and rebuild the request."
        );
        Ok(())
    }

    pub(super) fn extension_command(&self, command: Command, author: Author) -> Result<Outcome> {
        let state = &self.extensions;
        let task = match command {
            Command::Extensions { refresh } => {
                if !refresh && state.generation > 0 {
                    return Ok(Outcome::Ready(state.list()));
                }
                ensure!(
                    author == Author::You || self.ui.modal != Some(Modal::Extensions),
                    "The musician is adjusting an extension. Wait before refreshing."
                );
                Task::Refresh
            }
            Command::Extension { id } => {
                let entry = state.catalog.get(&id)?;
                return Ok(Outcome::Ready(json!({
                    "generation":state.generation,"file":entry.file,"builtin":entry.file.is_none(),
                    "writes":entry.script.writes,"uses_seed":entry.script.uses_seed,
                    "manifest":entry.script.manifest,"source":entry.script.source,"selection":self.selection
                })));
            }
            Command::CheckExtension {
                source,
                params,
                seed,
            } => {
                ensure!(
                    source.len() <= cadence_extensions::MAX_BYTES,
                    "Source exceeds 64 KiB"
                );
                Task::Check {
                    source,
                    params,
                    seed,
                    clip: self.selection.clip.context("Select a clip to dry-run")?,
                    notes: self.selection.notes.clone(),
                    next_id: self.session.next_id(),
                }
            }
            Command::RunExtension {
                id,
                generation,
                clip,
                mut notes,
                params,
                seed,
            } => {
                self.no_pending()?;
                ensure!(!self.hand_editing(), "Finish the current hand edit first");
                ensure!(
                    notes.len() <= cadence_core::MAX_NOTES,
                    "Too many selected notes"
                );
                notes.sort_unstable();
                let selection = Focus {
                    clip,
                    notes,
                    generation,
                    serial: state.serial,
                };
                self.check_focus(&selection)?;
                Task::Run {
                    script: state.catalog.get(&id)?.script.clone(),
                    selection,
                    params,
                    seed,
                }
            }
            _ => unreachable!(),
        };
        ensure!(!state.busy, "Extension already working");
        Ok(Outcome::Later(Job::Extension(task)))
    }

    pub(super) fn finish_extension(
        &mut self,
        answer: Answer,
        author: Author,
        can_stage: bool,
        revision: u64,
    ) -> Result<Value> {
        self.extensions.busy = false;
        match answer {
            Answer::Maker(reply) => {
                ensure!(
                    author == Author::You,
                    "Only local reviews can change extensions"
                );
                self.finish_review(reply)?;
                Ok(Value::Null)
            }
            Answer::Shelf(catalog, data) => {
                ensure!(
                    author == Author::You,
                    "Only local reviews can change extensions"
                );
                if let Some(catalog) = catalog {
                    self.extensions.replace(Ok(catalog));
                }
                let mut data = data?;
                data["generation"] = self.extensions.generation.into();
                Ok(data)
            }
            Answer::Refreshed(catalog) => {
                self.extensions.replace(catalog);
                if author == Author::You && !self.headless {
                    return Ok(Value::Null);
                }
                Ok(self.extensions.list())
            }
            Answer::Checked(result) => {
                let mut data = result?;
                data["revision"] = revision.into();
                Ok(data)
            }
            Answer::Ran {
                selection,
                name,
                id,
                plan,
            } => {
                if author == Author::You
                    && (!self.showing(Modal::Extensions)
                        || self.extensions.serial != selection.serial)
                {
                    return Ok(Value::Null);
                }
                ensure!(
                    can_stage,
                    "Song or hand edit changed while running {name}. Inspect again."
                );
                self.check_focus(&selection)?;
                let plan = plan?;
                let label = format!("Extension · {name}");
                self.session.propose(&label, author, plan.edits, &[])?;
                self.prepare_comparison(None);
                if author == Author::You {
                    if let Some(&lane) = plan.summary.lanes.first() {
                        self.selection.panel = Panel::Automation;
                        self.ui.param = lane;
                    } else if !plan.summary.mix.is_empty() {
                        self.selection.panel = Panel::Mix;
                    } else {
                        self.selection.panel = Panel::Notes;
                    }
                    self.dismiss();
                }
                self.normalize_selection();
                self.update_engine();
                self.message(if author == Author::You {
                    format!("{name} · Compare A and B")
                } else {
                    format!("Agent · {name}")
                });
                Ok(
                    json!({"id":id,"label":label,"side":"b","summary":plan.summary,"cue":self.cue.as_ref().map(|c|c.state())}),
                )
            }
        }
    }
}
