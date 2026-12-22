use super::*;
use crate::storage::{
    Source,
    source::{Audio, EXTENSIONS, FORMATS, Progress},
};
use rune::{FileDialogOptions, Key, KeyEvent};
use std::{path::Path, sync::Arc};

mod preview;
#[cfg(test)]
mod tests;
mod view;
pub(super) use view::{search, view};

#[derive(Clone, Copy, Default, PartialEq)]
enum Tab {
    #[default]
    Chosen,
    Imports,
    Song,
}

#[derive(Default)]
pub(super) struct Browser {
    files: Vec<PathBuf>,
    tab: Tab,
    first: usize,
    query: String,
    selected: Option<usize>,
    audio: Option<Audio>,
    pending: Option<Arc<Progress>>,
    percent: usize,
    problem: Option<String>,
    offset: f64,
    listening: bool,
}

impl Browser {
    fn clear(&mut self) {
        if let Some(ticket) = self.pending.take() {
            ticket.cancel();
        }
        self.selected = None;
        self.audio = None;
        self.offset = 0.;
        self.percent = 0;
        self.problem = None;
    }
}

struct Item<'a> {
    name: std::borrow::Cow<'a, str>,
    source: Source,
}

impl Item<'_> {
    fn midi(&self) -> bool {
        !matches!(self.source, Source::Ready(_))
            && self.name.rsplit_once('.').is_some_and(|(_, ext)| {
                ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi")
            })
    }
}

impl Studio {
    fn sources(&self) -> &Browser {
        &self.ui.dialog.sources
    }

    fn source_names(&self, mut f: impl FnMut(&str)) {
        match self.sources().tab {
            Tab::Chosen => {
                for path in &self.sources().files {
                    f(&path.file_name().unwrap_or_default().to_string_lossy());
                }
            }
            Tab::Imports => self.catalog.imports.iter().for_each(|n| f(n)),
            Tab::Song => self.project().sources().for_each(|s| f(&s.name)),
        }
    }

    fn matching_sources(&self) -> Vec<usize> {
        let query = self.ui.dialog.input.text.to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut matches = Vec::new();
        let mut index = 0;
        self.source_names(|name| {
            if terms.is_empty() || {
                let name = name.to_lowercase();
                terms.iter().all(|&term| name.contains(term))
            } {
                matches.push(index);
            }
            index += 1;
        });
        matches
    }

    fn source_item(&self, i: usize) -> Option<Item<'_>> {
        Some(match self.sources().tab {
            Tab::Chosen => {
                let path = self.sources().files.get(i)?;
                Item {
                    name: path.file_name()?.to_string_lossy(),
                    source: Source::Chosen(path.clone()),
                }
            }
            Tab::Imports => {
                let name = self.catalog.imports.get(i)?;
                Item {
                    name: name.as_str().into(),
                    source: Source::Managed(name.clone()),
                }
            }
            Tab::Song => {
                let sample = self.project().sources().nth(i)?;
                Item {
                    name: sample.name.as_str().into(),
                    source: Source::Ready(sample.clone()),
                }
            }
        })
    }

    pub(super) fn begin_sources(&mut self) {
        let b = &mut self.ui.dialog.sources;
        b.query.clear();
        if b.files.is_empty() && b.tab == Tab::Chosen && !self.catalog.imports.is_empty() {
            b.tab = Tab::Imports;
        }
        b.first = 0;
    }

    pub(super) fn close_sources(&mut self) {
        self.stop_source();
        self.ui.dialog.sources.clear();
    }

    pub(crate) fn imports_refreshed(&mut self) {
        if self.ui.modal == Some(Modal::Import) && self.sources().tab == Tab::Imports {
            self.close_sources();
            self.ui.dialog.sources.first = 0;
        }
    }

    fn source_tab(&mut self, tab: Tab) {
        self.close_sources();
        self.ui.dialog.input = TextEdit::new("");
        self.ui.dialog.sources.query.clear();
        self.ui.dialog.sources.tab = tab;
        self.ui.dialog.sources.first = 0;
    }

    fn choose_sources(&mut self, tx: &mut Tx) {
        self.stop_source();
        let options = FileDialogOptions {
            title: "Choose audio or MIDI to browse".into(),
            confirm_label: Some("Browse".into()),
            add_to_recent: false,
            ..Default::default()
        }
        .filter("Audio & MIDI", EXTENSIONS);
        tx.open_files(options, |s: &mut Studio, result, _| {
            if s.ui.modal != Some(Modal::Import) {
                return;
            }
            match result {
                Ok(Some(files)) => s.add_chosen(&files),
                Ok(None) => (),
                Err(_) => {
                    s.ui.dialog.sources.problem = Some(
                        "No system file picker. Drop files into this window or use Imports.".into(),
                    )
                }
            }
        });
    }

    pub(in crate::ui) fn drop_paths(&mut self, paths: &[PathBuf]) {
        let Some(first) = paths.first() else { return };
        if self.ui.dialog.waiting.is_some()
            || self.input.take.is_some()
            || self.input.editor.is_some()
            || self.launcher.active()
        {
            return;
        }
        let browsing = self.ui.modal == Some(Modal::Import);
        let missing = self.project().sources().any(|s| s.missing());
        if paths.len() == 1 && (!browsing || !supported(first) || missing) {
            self.drop_file(first.clone());
            return;
        }
        if !paths.iter().all(|p| supported(p)) {
            self.error(
                "Drop songs, tools or plug-ins one at a time. Browse audio or MIDI together.",
            );
            return;
        }
        if missing {
            self.error("Drop one matching audio file at a time to relink");
            return;
        }
        if !browsing {
            if !matches!(self.ui.modal, None | Some(Modal::Songbook)) {
                self.error("Close this dialog before browsing several files");
                return;
            }
            self.open(Modal::Import);
        }
        self.add_chosen(paths);
    }

    fn add_chosen(&mut self, paths: &[PathBuf]) {
        if !paths.iter().all(|p| supported(p)) {
            self.ui.dialog.sources.problem = Some(FORMATS.into());
            return;
        }
        self.source_tab(Tab::Chosen);
        let b = &mut self.ui.dialog.sources;
        let mut seen: std::collections::HashSet<_> = b.files.iter().collect();
        let added = paths
            .iter()
            .filter(|p| seen.insert(p))
            .cloned()
            .collect::<Vec<_>>();
        let first = b.files.len();
        b.files.extend(added);
        if let Some(i) = paths
            .first()
            .and_then(|p| b.files.iter().position(|file| file == p))
        {
            b.first = first.min(i);
            self.select_source(i);
        }
    }

    fn select_source(&mut self, i: usize) {
        self.close_sources();
        self.notice = None;
        self.ui.dialog.sources.query = self.ui.dialog.input.text.to_string();
        self.ui.dialog.sources.selected = Some(i);
        let Some(item) = self.source_item(i) else {
            return;
        };
        if item.midi() {
            return;
        }
        match item.source {
            Source::Ready(sample) => {
                self.ui.dialog.sources.audio = Some(Audio {
                    sample,
                    channels: 2,
                    format: "Song",
                })
            }
            source => {
                let ticket = Arc::new(Progress::default());
                let before = self.busy;
                self.schedule(
                    Job::PrepareSource(source, ticket.clone()),
                    Author::You,
                    None,
                );
                if self.busy > before {
                    self.ui.dialog.sources.pending = Some(ticket);
                }
            }
        }
    }

    pub(crate) fn source_ready(&mut self, ticket: Arc<Progress>, audio: anyhow::Result<Audio>) {
        let b = &mut self.ui.dialog.sources;
        if !b.pending.as_ref().is_some_and(|p| Arc::ptr_eq(p, &ticket)) {
            return;
        }
        b.pending = None;
        match audio {
            Ok(audio) => b.audio = Some(audio),
            Err(e) => b.problem = Some(format!("{e:#}")),
        }
    }

    fn place(&mut self, job: Job) {
        if self.recording.is_some() || self.session.variation().is_some() || self.hand_editing() {
            self.error("Finish the current edit, recording or A/B comparison before importing");
            return;
        }
        self.stop_source();
        let before = self.busy;
        self.schedule(job, Author::You, None);
        if self.busy > before {
            self.dismiss();
        }
    }

    fn stack_sources(&mut self) {
        let sources = self
            .matching_sources()
            .into_iter()
            .filter_map(|i| {
                if self.sources().selected == Some(i)
                    && let Some(audio) = &self.sources().audio
                {
                    Some(Source::Ready(audio.sample.clone()))
                } else {
                    self.source_item(i).map(|item| item.source)
                }
            })
            .collect();
        self.place(Job::StackSources {
            sources,
            beat: self.status.beat,
            next_id: self.session.next_id(),
        });
    }

    fn place_source(&mut self, track: Option<u64>, sampler: bool) {
        let b = self.sources();
        let source = if let Some(audio) = &b.audio {
            Source::Ready(audio.sample.clone())
        } else if let Some(item) = b
            .selected
            .and_then(|i| self.source_item(i))
            .filter(Item::midi)
        {
            item.source
        } else {
            return;
        };
        self.place(Job::Import {
            source,
            track,
            sampler,
            beat: self.status.beat,
            next_id: self.session.next_id(),
        });
    }

    pub(in crate::ui) fn source_key(&mut self, k: &KeyEvent, tx: &mut Tx) -> bool {
        if self.project().sources().any(|s| s.missing()) {
            return false;
        }
        match &k.key {
            Key::Command('f') => tx.focus("source-search", true),
            Key::Enter if k.mods.ctrl || k.mods.cmd => self.place_source(None, false),
            Key::Enter
                if self.sources().audio.is_some()
                    && tx.focused().is_some_and(|k| {
                        k.strip_prefix("source-")
                            .is_some_and(|n| n.parse::<usize>().is_ok())
                    }) =>
            {
                if !tx.key_repeat() {
                    self.toggle_source()
                }
            }
            Key::Down | Key::Up => {
                let matches = self.matching_sources();
                let selected = self
                    .sources()
                    .selected
                    .and_then(|i| matches.iter().position(|&n| n == i));
                let index = match selected {
                    Some(i) if k.key == Key::Down => i + 1,
                    Some(i) => i.saturating_sub(1),
                    None => 0,
                };
                if let Some(&i) = matches.get(index) {
                    let visible = view::rows(self, self.ui.live.layout.get().h);
                    let b = &mut self.ui.dialog.sources;
                    b.first = b.first.clamp((index + 1).saturating_sub(visible), index);
                    self.select_source(i);
                }
            }
            Key::Text(t)
                if t == " "
                    && tx.focused() != Some("source-search")
                    && self.sources().audio.is_some() =>
            {
                if !tx.key_repeat() {
                    self.toggle_source()
                }
            }
            _ => return false,
        }
        true
    }
}

fn supported(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}
