use super::maker::{Checked, fork};
use anyhow::{Context, Result, bail, ensure};
use cadence_extensions::{Catalog, Entry, Params, install, previous, read_drop};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Shelf {
    Review {
        path: Option<PathBuf>,
        source: Option<String>,
        previous: Option<String>,
        fork: Option<String>,
        #[serde(default)]
        params: Params,
    },
    Install {
        source: String,
        #[serde(default)]
        replace: bool,
    },
}

fn review(check: Checked, catalog: &Catalog) -> Value {
    let script = check.result.as_ref().ok();
    let id = script.map_or("", |s| s.manifest.id.as_str());
    let installed = catalog.get(id).ok().filter(|e| e.file.is_some()).map(|e| {
        let m = &e.script.manifest;
        json!({"file":e.file,"name":m.name,"version":m.version,"has_previous":e.has_previous,
            "same":e.script.source == check.source})
    });
    let blocked = if id.starts_with("cadence.") {
        "builtin"
    } else if catalog.duplicates.contains(id) {
        "duplicate"
    } else {
        ""
    };
    json!({
        "manifest":script.map(|s| &s.manifest),"writes":script.map(|s| &s.writes),
        "uses_seed":script.is_some_and(|s| s.uses_seed),"installed":installed,"blocked":blocked,
        "error":check.result.as_ref().err().map_or("", String::as_str),"source":check.source,
    })
}

impl Shelf {
    pub fn check(&self) -> Result<()> {
        if let Self::Review {
            path,
            source,
            previous,
            fork,
            params,
        } = self
        {
            let chosen = [
                path.is_some(),
                source.is_some(),
                previous.is_some(),
                fork.is_some(),
            ];
            ensure!(
                chosen.into_iter().filter(|&x| x).count() == 1,
                "Choose one tool to review"
            );
            ensure!(
                fork.is_some() || params.is_empty(),
                "Settings only apply to a copy"
            );
        }
        Ok(())
    }

    pub(super) fn run(self, folder: &Path) -> (Option<Catalog>, Result<Value>) {
        let catalog = Catalog::refresh(folder);
        match self {
            Self::Install { source, replace } => match add(folder, catalog, source, replace) {
                Ok((catalog, data)) => (Some(catalog), Ok(data)),
                Err(error) => (None, Err(error)),
            },
            Self::Review {
                path,
                source,
                previous: old,
                fork: base,
                params,
            } => {
                let text = if let Some(path) = path {
                    read_drop(&path)
                } else if let Some(id) = old {
                    catalog.get(&id).and_then(|entry| previous(folder, entry))
                } else if let Some(id) = base {
                    catalog
                        .get(&id)
                        .map(|entry| fork(&entry.script, &catalog, &params))
                } else {
                    source.context("Choose one tool to review")
                };
                let data = review(Checked::new(text), &catalog);
                (None, Ok(data))
            }
        }
    }
}

fn add(folder: &Path, catalog: Catalog, source: String, replace: bool) -> Result<(Catalog, Value)> {
    let script = match Checked::new(Ok(source)).result {
        Ok(script) => script,
        Err(error) => bail!(error),
    };
    let id = &script.manifest.id;
    ensure!(
        !id.starts_with("cadence."),
        "Clone a built-in with your own ID"
    );
    let old: Option<Entry> = catalog.get(id).ok().cloned();
    let same = old
        .as_ref()
        .is_some_and(|e| e.script.source == script.source);
    ensure!(
        old.is_none() || same || replace,
        "{id} is already installed with different source. Confirm to replace it"
    );
    let catalog = if same {
        catalog
    } else {
        install(folder, &script.source, old.as_ref())?
    };
    let file = &catalog
        .get(id)
        .context("Saved, but the tool couldn't reload. Check local files")?
        .file;
    let data = json!({"id":id,"file":file});
    Ok((catalog, data))
}
