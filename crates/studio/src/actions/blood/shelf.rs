use anyhow::Result;
use cadence_clap::Candidate;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Shelf {
    Find {
        #[serde(default)]
        installed: bool,
    },
    Inspect {
        path: PathBuf,
    },
    Trust {
        path: PathBuf,
        sha256: String,
    },
    Forget {
        device: String,
    },
}

impl Shelf {
    pub fn run(self) -> Result<Value> {
        match self {
            Self::Find { installed } => {
                let (folder, files) = crate::ui::plugins::find_files(installed)?;
                Ok(json!({"folder":folder,"files":files,"installed":installed}))
            }
            Self::Inspect { path } => {
                let file = Candidate::inspect(&path)?;
                Ok(json!({"path":file.path,"sha256":file.sha256,"format":file.format()}))
            }
            Self::Trust { path, sha256 } => {
                let devices = Candidate { path, sha256 }.approve()?;
                Ok(json!({"devices":devices}))
            }
            Self::Forget { device } => {
                cadence_clap::forget(&device)?;
                Ok(json!({"forgotten":device}))
            }
        }
    }
}
