use crate::Project;
use anyhow::{Result, ensure};
use std::collections::{HashMap, HashSet};

pub const STREAM_PAGE: usize = 8192;
pub const STREAM_PAD: usize = 24;
pub const STREAM_PAGE_BYTES: usize = (STREAM_PAGE + 2 * STREAM_PAD) * size_of::<[f32; 2]>();
pub const REGION_CACHE_BYTES: usize = 128 * 1024 * 1024;
pub const REGION_CACHE_PAGES: usize = REGION_CACHE_BYTES / STREAM_PAGE_BYTES;
pub const STREAM_ROLLING: usize = 3;
pub const STREAM_ATTACK: usize = 2;

#[derive(Clone, Copy, Default)]
pub struct StreamDemand {
    pub pages: usize,
    pub ahead_seconds: f64,
}

impl StreamDemand {
    pub fn check(self) -> Result<()> {
        ensure!(
            self.pages <= REGION_CACHE_PAGES,
            "Overlapping audio needs {} MiB of disk buffers ({} MiB available). Mute some clips, stagger them or print a submix.",
            (self.pages * STREAM_PAGE_BYTES).div_ceil(1 << 20),
            REGION_CACHE_BYTES >> 20
        );
        Ok(())
    }
}

struct Read {
    source: usize,
    start: f64,
    end: f64,
}

impl Project {
    pub fn stream_demand(&self) -> StreamDemand {
        let mut sources = HashMap::new();
        let mut pages = Vec::new();
        for item in &self.media {
            if item.sample.disk.is_some() {
                sources.insert(item.id, pages.len());
                pages.push(item.sample.frame_count().div_ceil(STREAM_PAGE));
            }
        }
        if pages.is_empty() {
            return StreamDemand {
                pages: 0,
                ahead_seconds: 0.064,
            };
        }
        let mut reads = Vec::new();
        let mut cursors = HashSet::new();
        let prints = self.print_sources();
        for c in self
            .tracks
            .iter()
            .filter(|t| !t.parked(&prints))
            .flat_map(|t| &t.clips)
            .filter(|c| !c.muted)
        {
            if let Some(stack) = &c.takes
                && let Ok(axis) = crate::TakeAxis::new(self, c)
            {
                let start = self.seconds_at(c.start);
                let end = self.seconds_at(c.start + c.length);
                let pad = stack.blend * 0.5;
                let at = |x| start + (x - axis.origin) / axis.scale;
                for pick in &stack.picks {
                    let lane = &stack.lanes[pick.lane - 1];
                    let Some(&source) = sources.get(&lane.audio.source) else {
                        continue;
                    };
                    let a = at(pick.from - pad);
                    let b = at(pick.to + pad);
                    let lo = start.max(a.min(b) - 0.12);
                    let hi = end.min(a.max(b));
                    if hi > lo {
                        reads.push(Read {
                            source,
                            start: lo,
                            end: hi,
                        });
                    }
                }
            }
            if let Some(a) = c.audio
                && let Some(&source) = sources.get(&a.source)
                && c.length > 0.
                && cursors.insert((
                    source,
                    c.start.to_bits(),
                    c.length.to_bits(),
                    a.offset.to_bits(),
                    a.speed.to_bits(),
                    a.reverse,
                ))
            {
                reads.push(Read {
                    source,
                    start: self.seconds_at(c.start),
                    end: self.seconds_at(c.start + c.length),
                });
            }
        }
        let entry = self.seconds_at(self.loop_start);
        let wrap = self.seconds_at(self.loop_end);
        let mut edges = Vec::with_capacity(reads.len() * 2);
        let mut active = vec![0usize; pages.len()];
        let mut ahead = 0.064;
        loop {
            edges.clear();
            for &Read { source, start, end } in &reads {
                edges.push((start - ahead, true, source, STREAM_ROLLING));
                edges.push((end, false, source, STREAM_ROLLING));
                if self.looping && start <= entry + ahead && start < wrap && end > entry {
                    edges.push((wrap - ahead, true, source, STREAM_ATTACK));
                    edges.push((wrap, false, source, STREAM_ATTACK));
                }
            }
            edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut current = 0;
            let mut peak = 0;
            for &(_, start, source, charge) in &edges {
                let n = &mut active[source];
                current -= (*n).min(pages[source]);
                if start {
                    *n += charge;
                } else {
                    *n -= charge;
                }
                current += (*n).min(pages[source]);
                peak = peak.max(current);
            }
            if peak <= REGION_CACHE_PAGES || ahead <= 0.008 {
                return StreamDemand {
                    pages: peak,
                    ahead_seconds: ahead,
                };
            }
            ahead *= 0.5;
        }
    }
}
