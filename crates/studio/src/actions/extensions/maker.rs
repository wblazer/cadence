use super::{Author, Catalog, Job, Modal, Script, Studio, Task};
use anyhow::{Result, ensure};
use cadence_extensions::{Entry, MAX_BYTES, Params, install, previous, read_drop};
use rune::TextEdit;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(all(test, target_os = "linux"))]
mod tests;

pub(crate) struct Draft {
    pub origin: String,
    pub input: TextEdit,
    pub checked: Option<Checked>,
    pub confirming: bool,
}

pub(crate) struct Checked {
    pub source: String,
    pub result: Result<Arc<Script>, String>,
}

impl Checked {
    pub fn new(text: Result<String>) -> Self {
        let source = text.as_ref().cloned().unwrap_or_default();
        let result = text
            .and_then(|source| {
                for (i, line) in source.lines().enumerate() {
                    ensure!(
                        !line.chars().any(|c| c.is_control() && c != '\t'
                            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
                        "Line {}: remove invisible control characters",
                        i + 1
                    );
                }
                Script::parse(source)
            })
            .map(Arc::new)
            .map_err(|e| format!("{e:#}"));
        Self { source, result }
    }
}

impl Draft {
    pub fn new(origin: String, source: String) -> Self {
        let mut input = TextEdit::new(source).with_line_home_end(true);
        input.set_caret(0);
        input.focused = true;
        Self {
            origin,
            input,
            checked: None,
            confirming: false,
        }
    }

    pub fn validation(&self) -> Option<&Result<Arc<Script>, String>> {
        self.checked
            .as_ref()
            .filter(|v| self.input.text == v.source)
            .map(|v| &v.result)
    }
}

pub(crate) enum Source {
    Drop(PathBuf),
    Previous(Entry),
    Text(String),
}

pub(crate) enum Operation {
    Review {
        serial: u64,
        source: Source,
    },
    Save {
        serial: u64,
        script: Arc<Script>,
        expected: Option<Entry>,
    },
}

pub(crate) enum Reply {
    Review {
        serial: u64,
        catalog: Catalog,
        check: Checked,
        replace: bool,
    },
    Save {
        serial: u64,
        id: String,
        catalog: Result<Catalog>,
    },
}

impl Operation {
    pub(super) fn run(self, path: &Path) -> Reply {
        match self {
            Self::Review { serial, source } => {
                let replace = !matches!(source, Source::Text(_));
                let text = match source {
                    Source::Drop(path) => read_drop(&path),
                    Source::Previous(entry) => previous(path, &entry),
                    Source::Text(s) => Ok(s),
                };
                Reply::Review {
                    serial,
                    catalog: Catalog::refresh(path),
                    check: Checked::new(text),
                    replace,
                }
            }
            Self::Save {
                serial,
                script,
                expected,
            } => Reply::Save {
                serial,
                id: script.manifest.id.clone(),
                catalog: install(path, &script.source, expected.as_ref()),
            },
        }
    }
}

impl Studio {
    pub(crate) fn begin_review(&mut self, origin: String, source: Source) {
        if self.extensions.busy || self.ui.modal != Some(Modal::Extensions) {
            return;
        }
        self.extensions.serial += 1;
        let text = if let Source::Text(s) = &source {
            s.clone()
        } else {
            String::new()
        };
        self.extensions.draft = Some(Box::new(Draft::new(origin, text)));
        self.review(source);
    }

    fn review(&mut self, source: Source) {
        self.notice = None;
        let task = Operation::Review {
            serial: self.extensions.serial,
            source,
        };
        self.schedule(Job::Extension(Task::Maker(task)), Author::You, None);
    }

    pub(crate) fn check_draft(&mut self) {
        if let Some(draft) = &mut self.extensions.draft
            && !self.extensions.busy
            && !draft.confirming
            && draft.input.text.len() <= MAX_BYTES
        {
            let source = Source::Text(draft.input.text.clone());
            self.review(source);
        }
    }

    pub(crate) fn save_draft(&mut self) {
        let state = &mut self.extensions;
        if state.busy || self.ui.modal != Some(Modal::Extensions) {
            return;
        }
        let Some(draft) = state.draft.as_mut() else {
            return;
        };
        let Some(Ok(script)) = draft.validation() else {
            return;
        };
        let id = &script.manifest.id;
        if id.starts_with("cadence.") || state.catalog.duplicates.contains(id) {
            return;
        }
        let expected = state.catalog.get(id).ok().cloned();
        if let Some(entry) = &expected {
            if entry.script.source == script.source {
                let id = id.clone();
                self.use_extension(id);
                return;
            }
            if !draft.confirming {
                draft.confirming = true;
                return;
            }
        }
        let op = Operation::Save {
            serial: state.serial,
            script: script.clone(),
            expected,
        };
        self.notice = None;
        self.schedule(Job::Extension(Task::Maker(op)), Author::You, None);
    }

    pub(super) fn finish_review(&mut self, reply: Reply) -> Result<()> {
        let live = self.ui.modal == Some(Modal::Extensions) && self.extensions.draft.is_some();
        let state = &mut self.extensions;
        match reply {
            Reply::Review {
                serial,
                catalog,
                check,
                replace,
            } if live && serial == state.serial => {
                state.replace(Ok(catalog));
                let draft = state.draft.as_mut().unwrap();
                if replace {
                    **draft = Draft::new(draft.origin.clone(), check.source.clone());
                }
                draft.checked = Some(check);
            }
            Reply::Review { .. } => (),
            Reply::Save {
                serial,
                id,
                catalog,
            } => {
                let current = live && serial == state.serial;
                if current && let Some(draft) = &mut state.draft {
                    draft.confirming = false;
                }
                let catalog = match catalog {
                    Err(error) if current => {
                        if let Some(check) = state.draft.as_mut().and_then(|d| d.checked.as_mut()) {
                            check.result = Err(format!("{error:#}"));
                        }
                        return Ok(());
                    }
                    result => result?,
                };
                let available = catalog.get(&id).is_ok();
                state.replace(Ok(catalog));
                ensure!(
                    available,
                    "Saved, but the tool couldn't reload. Check local files"
                );
                if current {
                    self.use_extension(id);
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn fork(script: &Script, catalog: &Catalog, params: &Params) -> String {
    let m = &script.manifest;
    let stem = m.id.rsplit('.').next().unwrap();
    let stem = &stem[..stem.len().min(46)];
    let mut id = format!("local.{stem}");
    for i in 2.. {
        if id != m.id && catalog.get(&id).is_err() && !catalog.duplicates.contains(&id) {
            break;
        }
        id = format!("local.{stem}-{i}");
    }
    let name: String = m.name.chars().take(41).collect();
    let mut text = String::new();
    for line in script.source.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("@id") => text.push_str(&format!("@id {id}")),
            Some("@name") => text.push_str(&format!("@name {name} · Mine")),
            Some("@knob" | "@choice")
                if let Some(value) = words.next().and_then(|k| params.get(k)) =>
            {
                let (spec, label) = line.split_once('|').unwrap();
                let fields = spec.trim_end().rsplit_once(char::is_whitespace).unwrap().0;
                text.push_str(&format!("{fields} {value} |{label}"));
            }
            _ => text.push_str(line),
        }
        text.push('\n');
    }
    text
}
