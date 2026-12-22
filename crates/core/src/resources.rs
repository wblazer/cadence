use crate::{Effect, EffectKind, Project, Track};
use anyhow::{Result, ensure};
use serde::de::{Deserializer, Error, SeqAccess, Visitor};
use std::{fmt, mem::size_of_val};

const MIB: usize = 1 << 20;
const SCORE_BYTES: usize = 32 * MIB;
const FX_BYTES_AT_48K: usize = 160 * MIB;

#[derive(Default)]
pub(crate) struct Resources {
    pub score: usize,
    fx: usize,
    aligned: bool,
    alignment_bytes: usize,
}

impl Resources {
    fn inserts(&mut self, inserts: &[Effect]) {
        self.score += size_of_val(inserts);
        for effect in inserts {
            self.fx += 512
                + match effect.kind {
                    EffectKind::Delay => 2 * 96_002 * size_of::<f32>(),
                    EffectKind::Reverb => 76 * 1024,
                    EffectKind::Chorus => 2 * 2402 * size_of::<f32>(),
                    EffectKind::Tape => 2 * 148 * size_of::<f32>(),
                    _ => 0,
                };
        }
    }

    fn add(&mut self, track: &Track) {
        self.score +=
            size_of::<Track>() + track.name.len() + size_of_val(track.patch.mods.as_slice());
        self.score +=
            size_of_val(track.clips.as_slice()) + size_of_val(track.automation.as_slice());
        self.score += size_of_val(track.plugins.as_slice());
        for slot in &track.plugins {
            self.score += slot.id.len() + slot.name.len() + size_of_val(slot.params.as_slice());
        }
        self.alignment_bytes += 6400;
        self.aligned |= !track.muted && track.print_latency.is_some();
        if !track.muted && track.plugins.iter().any(|slot| !slot.bypass) {
            self.aligned = true;
            self.fx += 160 * 1024;
        }
        self.score += size_of_val(track.routing.sends.as_slice());
        self.fx += track.routing.plan_bytes();
        for clip in &track.clips {
            self.score += clip.name.len()
                + size_of_val(clip.notes.as_slice())
                + size_of_val(clip.performance.as_slice());
            if let Some(takes) = &clip.takes {
                self.score += takes.bytes();
            }
        }
        for lane in &track.automation {
            self.score += size_of_val(lane.points.as_slice());
        }
        for graph in [&track.patch.graph, &track.patch.fx_graph]
            .into_iter()
            .flatten()
        {
            self.score += size_of_val(graph.nodes.as_slice());
            self.fx += graph.nodes.len() * 96;
        }
        if track.patch.fx_graph.is_some() {
            self.fx += 2048;
        }
        self.inserts(&track.inserts);
    }

    pub fn check(&self) -> Result<()> {
        ensure!(
            self.score <= SCORE_BYTES,
            "Score exceeds 32 MiB in memory. Thin dense automation or split the song."
        );
        ensure!(
            self.fx
                + if self.aligned {
                    self.alignment_bytes
                } else {
                    0
                }
                <= FX_BYTES_AT_48K,
            "Rack memory exceeds 160 MiB at 48 kHz. Remove unused time effects or use the shared Delay and Space sends."
        );
        Ok(())
    }
}

impl Project {
    pub(crate) fn resources(&self) -> Resources {
        let mut usage = Resources::default();
        usage.score += size_of_val(self.midi.mappings.as_slice());
        usage.inserts(&self.inserts);
        for track in &self.tracks {
            usage.add(track);
        }
        usage
    }
}

pub(crate) fn tracks<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Track>, D::Error> {
    struct TrackList;

    impl<'de> Visitor<'de> for TrackList {
        type Value = Vec<Track>;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an array of tracks")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            let mut usage = Resources::default();
            while let Some(track) = seq.next_element::<Track>()? {
                usage.add(&track);
                usage.check().map_err(A::Error::custom)?;
                out.push(track);
            }
            Ok(out)
        }
    }

    d.deserialize_seq(TrackList)
}
