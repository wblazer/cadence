use crate::{Project, Sample, Track};
use anyhow::{Context, Result, ensure};
use std::collections::HashSet;

impl Sample {
    pub(crate) fn check_print_end(&self, end: Option<u32>) -> Result<()> {
        if let Some(end) = end {
            ensure!(
                (1..=self.frame_count()).contains(&(end as usize))
                    && self.frame_count() - end as usize <= self.sample_rate as usize * 16,
                "Invalid print release"
            );
        }
        Ok(())
    }
}

impl Track {
    pub fn parked(&self, sources: &HashSet<u64>) -> bool {
        self.muted && (self.print_source.is_some() || sources.contains(&self.id))
    }
}

impl Project {
    pub fn print_sources(&self) -> HashSet<u64> {
        self.tracks.iter().filter_map(|t| t.print_source).collect()
    }

    pub fn print_source(&self, id: u64) -> Result<&Track> {
        let t = self.track(id).context("Select a track to print")?;
        ensure!(
            !self.tracks.iter().any(|s| s.routing.output == Some(id)
                || s.routing.sends.iter().any(|send| send.target == id)),
            "{} receives an output or send. Print its source tracks instead.",
            t.name
        );
        Ok(t)
    }

    pub fn transfer_part(&mut self, from: u64, to: u64) -> Result<()> {
        let solo = self.track(from).context("Source track not found")?.solo;
        let old = self.track_mut(from)?;
        old.muted = true;
        old.solo = false;
        let new = self.track_mut(to)?;
        new.muted = false;
        new.solo = solo;
        for track in &mut self.tracks {
            if let Some(duck) = &mut track.routing.duck
                && duck.source == from
            {
                duck.source = to;
            }
        }
        Ok(())
    }
}
