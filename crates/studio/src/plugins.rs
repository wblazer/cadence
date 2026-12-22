use crate::Studio;
use anyhow::{Context, Result, ensure};
use cadence_core::*;
use serde_json::{Value, json};
use std::sync::Arc;

impl Studio {
    pub(crate) fn check_plugin_edits(&self, edits: &[Edit], author: Author) -> Result<()> {
        for edit in edits {
            let Edit::PluginRack { track, plugins } = edit else {
                continue;
            };
            validate_plugins(plugins)?;
            let existing = self.session.project().track(*track);
            for slot in plugins {
                if slot.bypass
                    && existing.is_some_and(|t| {
                        t.plugins.iter().any(|old| {
                            old.id == slot.id
                                && old.kind == slot.kind
                                && old.name == slot.name
                                && old.params == slot.params
                        })
                    })
                {
                    continue;
                }
                if author == Author::You && slot.bypass {
                    continue;
                }
                let entry = cadence_clap::lookup(&slot.id)
                    .context("Not on this musician’s approved CLAP shelf")?;
                entry.descriptor.check(slot)?;
            }
        }
        Ok(())
    }

    pub(crate) fn plugin_catalog(
        &self,
        id: Option<String>,
        offset: Option<usize>,
        limit: Option<usize>,
    ) -> Result<Value> {
        let offset = offset.unwrap_or(0);
        let limit = limit.unwrap_or(48);
        ensure!((1..=256).contains(&limit), "Use limit 1–256");
        if let Some(id) = id {
            let entry =
                cadence_clap::lookup(&id).context("Not on this musician’s approved CLAP shelf")?;
            let p = &entry.descriptor.params;
            let params = &p[offset.min(p.len())..offset.saturating_add(limit).min(p.len())];
            return Ok(
                json!({"slot":entry.slot(),"offset":offset,"total":p.len(),"params":params}),
            );
        }
        let shelf = cadence_clap::approved();
        let devices: Vec<_> = shelf.iter().skip(offset).take(limit).map(|p| json!({
            "id":p.id,"kind":p.descriptor.kind,"name":p.descriptor.name,
            "vendor":p.descriptor.vendor,"version":p.descriptor.version,"parameters":p.descriptor.params.len()
        })).collect();
        let tracks: Vec<_> = self
            .session
            .project()
            .tracks
            .iter()
            .filter(|t| !t.plugins.is_empty())
            .map(|t| {
                let state = self.engine.as_ref().and_then(|e| e.plugin_health(t.id));
                let health = match &state {
                    None => "inactive",
                    Some(h) if h.ready => "ready",
                    Some(h) if h.error.is_some() => "unavailable",
                    Some(_) => "starting",
                };
                json!({"track":t.id,"status":health,"missed_blocks":state.map_or(0,|h|h.missed)})
            })
            .collect();
        Ok(json!({"offset":offset,"total":shelf.len(),"devices":devices,"tracks":tracks}))
    }
}

pub fn print(project: &Project, track: u64, next: u64, rate: u32) -> Result<Project> {
    let index = project
        .tracks
        .iter()
        .position(|t| t.id == track)
        .context("Select a track to print")?;
    let sample = Arc::new(cadence_audio::print_plugins(project, track, rate)?);
    let mut result = project.clone();
    let mut target = result.tracks[index].clone();
    result.tracks[index].muted = true;
    result.tracks[index].solo = false;
    target.id = next;
    target.muted = false;
    target.name = sample.name.clone();
    target.plugins.clear();
    target.sample_source = None;
    target.patch = Patch {
        fx_graph: target.patch.fx_graph,
        fx_wet: target.patch.fx_wet,
        tone: target.patch.tone,
        resonance: target.patch.resonance,
        width: target.patch.width,
        morph: target.patch.morph,
        motion: target.patch.motion,
        ..Patch::default()
    };
    target.clips = vec![Clip {
        id: next + 1,
        length: project.length,
        name: sample.name.clone(),
        audio: Some(AudioRegion {
            source: next + 2,
            ..AudioRegion::default()
        }),
        ..Clip::default()
    }];
    result.media.push(Media {
        id: next + 2,
        sample,
    });
    result.tracks.insert(index + 1, target);
    result.validate()?;
    Ok(result)
}
