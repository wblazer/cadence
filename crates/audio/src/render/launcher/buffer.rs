use super::{Lane, LaunchMove, Packet, Project, Reader, Span};
use cadence_core::{REGION_CACHE_PAGES, STREAM_ATTACK, STREAM_PAGE, STREAM_ROLLING};

struct Source {
    pages: usize,
    reserved: usize,
}

pub(super) struct Buffer {
    sources: Vec<Source>,
    pages: usize,
    pub limit: usize,
    waiting: usize,
}

impl Buffer {
    pub fn new(project: &Project, lanes: &[Lane]) -> Self {
        let sources: Vec<_> = project
            .media
            .iter()
            .map(|m| Source {
                pages: if m.sample.disk.is_some() {
                    m.sample.frame_count().div_ceil(STREAM_PAGE)
                } else {
                    0
                },
                reserved: 0,
            })
            .collect();
        let rolling: usize = lanes
            .iter()
            .map(|lane| {
                lane.spans
                    .iter()
                    .flatten()
                    .map(|s| sources[s.media].pages.min(STREAM_ROLLING + STREAM_ATTACK))
                    .max()
                    .unwrap_or(0)
            })
            .sum();
        let limit = (3 * rolling)
            .min(sources.iter().map(|s| s.pages).sum())
            .min(REGION_CACHE_PAGES);
        Self {
            sources,
            pages: 0,
            limit,
            waiting: 0,
        }
    }

    fn change(&mut self, span: Span, once: bool, add: bool) {
        let s = &mut self.sources[span.media];
        let windows = STREAM_ROLLING + if once { 0 } else { STREAM_ATTACK };
        self.pages -= s.reserved.min(s.pages);
        if add {
            s.reserved += windows;
        } else {
            s.reserved -= windows;
        }
        self.pages += s.reserved.min(s.pages);
    }

    pub fn release(&mut self, span: Option<Span>, once: bool) {
        if let Some(span) = span {
            self.change(span, once, false);
        }
    }

    pub fn prepare(
        &mut self,
        project: &Project,
        reader: &mut Reader,
        lanes: &[Lane],
        batch: (&[Packet], &[Packet]),
        frames: usize,
        timeout: usize,
    ) -> Option<Result<(), &'static str>> {
        let starts = batch.0.iter().chain(batch.1).filter_map(|packet| {
            let LaunchMove::Fire { once, .. } = packet.action else {
                return None;
            };
            Some((lanes[packet.track].spans[packet.source?]?, once))
        });
        for (span, once) in starts.clone() {
            self.change(span, once, true);
        }
        let result = if self.pages > self.limit {
            Some(Err(
                "Scene needs more disk buffers · Stop or cancel some file-backed clips first",
            ))
        } else {
            let ready = starts.clone().try_fold(true, |all, (span, _)| {
                span.ready(project, reader).map(|loaded| all & loaded)
            });
            match ready {
                Ok(true) => Some(Ok(())),
                Err(()) => Some(Err(
                    "Cannot read scene audio · Reopen and relink the source",
                )),
                Ok(false) if self.waiting >= timeout => Some(Err(
                    "Disk too slow to cue the scene · Try again or launch fewer files",
                )),
                Ok(false) => None,
            }
        };
        if result != Some(Ok(())) {
            for (span, once) in starts {
                self.change(span, once, false);
            }
        }
        self.waiting = if result.is_none() {
            self.waiting + frames
        } else {
            0
        };
        result
    }
}
