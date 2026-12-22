#![forbid(unsafe_code)]

mod catalog;
mod compiler;
mod manifest;
mod score;
mod vm;

use anyhow::{Result, ensure};
use cadence_core::Project;
pub use catalog::{Catalog, Diagnostic, Entry, TEMPLATE, install, previous, read_drop};
pub use manifest::{Control, Manifest, Target};
pub use score::{Plan, Summary};
use std::collections::BTreeMap;

pub const API: u32 = 1;
pub const MAX_BYTES: usize = 64 * 1024;
pub type Params = BTreeMap<String, f64>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Write {
    AddNotes,
    ChangeNotes,
    RemoveNotes,
    ClipAutomation,
    TrackMix,
}

pub struct Script {
    pub manifest: Manifest,
    pub source: String,
    pub writes: Vec<Write>,
    pub uses_seed: bool,
    program: compiler::Program,
}

impl Script {
    pub fn parse(source: String) -> Result<Self> {
        use compiler::{Function, Op};
        ensure!(source.len() <= MAX_BYTES, "Source exceeds 64 KiB");
        let (manifest, header) = manifest::parse(&source)?;
        let program = compiler::compile(&source, header, &manifest)?;
        let mut writes = Vec::new();
        let mut uses_seed = false;
        for &(op, _) in &program.code {
            let write = match op {
                Op::Emit => Write::AddNotes,
                Op::Set => Write::ChangeNotes,
                Op::Drop => Write::RemoveNotes,
                Op::Point => Write::ClipAutomation,
                Op::Mix => Write::TrackMix,
                Op::Call(Function::Random, _) => {
                    uses_seed = true;
                    continue;
                }
                Op::Load(i) => {
                    uses_seed |= compiler::INPUTS.get(i) == Some(&"seed");
                    continue;
                }
                _ => continue,
            };
            if !writes.contains(&write) {
                writes.push(write);
            }
        }
        Ok(Self {
            manifest,
            source,
            writes,
            uses_seed,
            program,
        })
    }

    pub fn plan(
        &self,
        project: &Project,
        clip: u64,
        notes: &[u64],
        params: &Params,
        seed: u32,
    ) -> Result<Plan> {
        let mut score = score::Score::new(project, clip, notes, self.manifest.target)?;
        let values = self.manifest.values(params)?;
        vm::run(&self.program, &mut score, &values, seed)?;
        score.finish()
    }
}

#[cfg(test)]
mod tests;
