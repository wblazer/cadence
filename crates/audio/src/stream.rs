use crate::{
    dsp::{Frame, SILENCE},
    voice::interpolate,
};
use anyhow::{Result, bail};
use cadence_core::{REGION_CACHE_PAGES, STREAM_PAD as PAD, STREAM_PAGE as PAGE, Sample};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    ops::{BitAndAssign, Range},
    sync::Arc,
    thread,
    time::Duration,
};
#[cfg(test)]
mod tests;

mod cache;
pub(crate) use cache::Cache;

const SAMPLER_PAGES: usize = 512;
const QUEUE: usize = REGION_CACHE_PAGES + SAMPLER_PAGES;
const NONE: usize = usize::MAX;
const PAGE_EDGE: usize = PAGE / 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Primed {
    pub now: bool,
    pub ahead: bool,
}

impl Primed {
    pub const READY: Self = Self {
        now: true,
        ahead: true,
    };

    pub fn later(self) -> Self {
        Self {
            now: true,
            ahead: self.now & self.ahead,
        }
    }

    pub fn all(self) -> bool {
        self.now & self.ahead
    }
}

impl BitAndAssign for Primed {
    fn bitand_assign(&mut self, other: Self) {
        self.now &= other.now;
        self.ahead &= other.ahead;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Key {
    token: u64,
    page: usize,
}

impl Key {
    fn start(self) -> usize {
        (self.page * PAGE).saturating_sub(PAD)
    }
}

struct Job {
    sample: Arc<Sample>,
    key: Key,
    slot: usize,
    data: Vec<Frame>,
}

struct Ready {
    slot: usize,
    data: Vec<Frame>,
}

struct Worker {
    send: Producer<Job>,
    recv: Consumer<Ready>,
}

fn read(key: Key, sample: &Sample, data: &mut Vec<Frame>) -> Result<()> {
    let end = ((key.page + 1) * PAGE + PAD).min(sample.frame_count());
    if data.capacity() < PAGE + PAD * 2 {
        data.reserve_exact(PAGE + PAD * 2 - data.len());
    }
    data.resize(end - key.start(), SILENCE);
    sample.read_frames(key.start(), data)
}

impl Worker {
    fn spawn() -> Self {
        let (send, mut jobs) = RingBuffer::<Job>::new(QUEUE);
        let (mut ready, recv) = RingBuffer::<Ready>::new(QUEUE);
        let _ = thread::Builder::new()
            .name("cadence-disk".into())
            .spawn(move || {
                let mut idle = 0u32;
                while !jobs.is_abandoned() {
                    if let Ok(mut job) = jobs.pop() {
                        idle = 0;
                        if read(job.key, &job.sample, &mut job.data).is_err() {
                            job.data.clear();
                        }
                        if ready
                            .push(Ready {
                                slot: job.slot,
                                data: job.data,
                            })
                            .is_err()
                        {
                            break;
                        }
                    } else {
                        idle = idle.saturating_add(1);
                        thread::sleep(Duration::from_millis(if idle < 450 { 1 } else { 8 }));
                    }
                }
            });
        Self { send, recv }
    }
}

#[cfg(test)]
pub(crate) struct SlowDisk {
    jobs: Consumer<Job>,
    ready: Producer<Ready>,
    waiting: std::collections::VecDeque<(u64, Ready)>,
    clock: u64,
    pub latency: u64,
}

#[cfg(test)]
impl SlowDisk {
    pub fn advance(&mut self, frames: u64) {
        let start = self.clock;
        self.clock += frames;
        while let Ok(mut job) = self.jobs.pop() {
            read(job.key, &job.sample, &mut job.data).unwrap();
            let from = self
                .waiting
                .back()
                .map_or(start, |(due, _)| start.max(*due));
            self.waiting.push_back((
                from + self.latency,
                Ready {
                    slot: job.slot,
                    data: job.data,
                },
            ));
        }
        while self
            .waiting
            .front()
            .is_some_and(|(due, _)| *due <= self.clock)
        {
            let (_, done) = self.waiting.pop_front().unwrap();
            assert!(self.ready.push(done).is_ok());
        }
    }
}

impl Cache {
    pub fn prepare(pages: usize, sampler: bool) -> Self {
        Self::new(pages.min(REGION_CACHE_PAGES) + if sampler { SAMPLER_PAGES } else { 0 })
    }
}

pub(crate) struct Reader {
    worker: Option<Worker>,
    cache: Cache,
    pending: usize,
    pub underruns: u64,
    pub errors: u64,
    error: Option<anyhow::Error>,
}

impl Reader {
    pub fn new(offline: bool, cache: Cache) -> Self {
        Self {
            worker: (!offline).then(Worker::spawn),
            cache,
            pending: 0,
            underruns: 0,
            errors: 0,
            error: None,
        }
    }

    #[cfg(test)]
    pub fn simulated(cache: Cache, latency: u64) -> (Self, SlowDisk) {
        let (send, jobs) = RingBuffer::new(QUEUE);
        let (ready, recv) = RingBuffer::new(QUEUE);
        let mut reader = Self::new(true, cache);
        reader.worker = Some(Worker { send, recv });
        (
            reader,
            SlowDisk {
                jobs,
                ready,
                waiting: Default::default(),
                clock: 0,
                latency,
            },
        )
    }

    pub fn grow(&mut self, space: &mut Cache) {
        self.cache.grow(space);
    }

    pub fn check(&self) -> Result<()> {
        if let Some(err) = &self.error {
            bail!("Cannot render audio: {err:#}");
        }
        Ok(())
    }

    pub fn pump(&mut self) -> bool {
        self.cache.advance();
        if let Some(worker) = &mut self.worker {
            while let Ok(done) = worker.recv.pop() {
                self.pending -= 1;
                let slot = &mut self.cache.slots[done.slot];
                slot.pending = false;
                if done.data.is_empty() {
                    self.errors += 1;
                }
                slot.data = done.data;
                self.cache.available(done.slot);
            }
            return self.pending == 0 || worker.send.is_abandoned();
        }
        true
    }

    #[cold]
    fn load(&mut self, sample: &Arc<Sample>, key: Key) -> Option<usize> {
        if let Some(worker) = &self.worker {
            if worker.send.is_abandoned() {
                self.errors += 1;
                return None;
            }
            if worker.send.slots() == 0 {
                return None;
            }
        }
        let i = self.cache.claim(key)?;
        let s = &mut self.cache.slots[i];
        if let Some(worker) = &mut self.worker {
            let job = Job {
                sample: sample.clone(),
                slot: i,
                key,
                data: std::mem::take(&mut s.data),
            };
            s.pending = worker.send.push(job).is_ok();
            self.pending += usize::from(s.pending);
        } else {
            if let Err(error) = read(key, sample, &mut s.data) {
                s.data.clear();
                self.errors += 1;
                self.error = Some(error);
            }
            self.cache.available(i);
        }
        Some(i)
    }

    fn page(&mut self, sample: &Arc<Sample>, key: Key) -> Option<usize> {
        self.cache.find(key).or_else(|| self.load(sample, key))
    }

    pub fn prime(&mut self, sample: &Arc<Sample>, at: usize, rev: bool) -> Primed {
        self.request(sample, at, rev).unwrap_or(Primed::READY)
    }

    pub fn ready(&mut self, sample: &Arc<Sample>, at: usize, rev: bool) -> Result<bool, ()> {
        self.request(sample, at, rev).map(Primed::all)
    }

    fn request(&mut self, sample: &Arc<Sample>, at: usize, rev: bool) -> Result<Primed, ()> {
        let Some(token) = sample.disk.as_ref().and_then(|d| d.token()) else {
            return Ok(Primed::READY);
        };
        if self.worker.is_none() || at >= sample.frame_count() {
            return Ok(Primed::READY);
        }
        if self.worker.as_ref().is_some_and(|w| w.send.is_abandoned()) {
            self.errors = self.errors.max(1);
            return Err(());
        }
        let page = at / PAGE;
        let mut loaded = |page| match self.page(sample, Key { token, page }) {
            None => Ok(false),
            Some(i) if self.cache.slots[i].pending => Ok(false),
            Some(i) if self.cache.slots[i].data.is_empty() => Err(()),
            Some(_) => Ok(true),
        };
        let mut ready = Primed {
            now: loaded(page)?,
            ahead: true,
        };
        let next = if rev {
            page.checked_sub(1)
        } else {
            Some(page + 1)
        };
        if let Some(page) = next
            && page * PAGE < sample.frame_count()
        {
            let next = loaded(page)?;
            let left = if rev { at % PAGE } else { PAGE - at % PAGE };
            if left <= PAGE_EDGE {
                ready.now &= next;
            }
            ready.ahead = next;
        }
        Ok(ready)
    }

    fn page_data(&mut self, sample: &Arc<Sample>, key: Key) -> &[Frame] {
        let Some(i) = self.page(sample, key) else {
            self.underruns += 1;
            if self.worker.is_none() && self.error.is_none() {
                self.error = Some(anyhow::anyhow!("Not enough disk buffer space"));
            }
            return &[];
        };
        let s = &self.cache.slots[i];
        if s.pending {
            self.underruns += 1;
            return &[];
        }
        &s.data
    }

    pub fn aligned(&mut self, sample: &Arc<Sample>, at: usize, gain: f32) -> Option<Frame> {
        let frame = if let Some(disk) = &sample.disk {
            let key = Key {
                token: disk.token()?,
                page: at / PAGE,
            };
            self.page_data(sample, key).get(at - key.start())?
        } else {
            sample.frames.get(at)?
        };
        Some(frame.map(|s| s * gain))
    }

    #[inline]
    pub fn interpolate(
        &mut self,
        sample: &Arc<Sample>,
        range: Range<usize>,
        position: f64,
        stride: f64,
        fade: f32,
    ) -> Option<Frame> {
        let Some(disk) = &sample.disk else {
            return interpolate(sample.frames.get(range)?, position, stride, fade);
        };
        let token = disk.token()?;
        if position >= range.len() as f64 {
            return None;
        }
        let at = range.start + position as usize;
        let key = Key {
            token,
            page: at / PAGE,
        };
        let data = self.page_data(sample, key);
        if data.is_empty() {
            return Some(SILENCE);
        }
        let start = key.start();
        let lo = range.start.max(start);
        let hi = range.end.min(start + data.len());
        let local = position - (lo - range.start) as f64;
        interpolate(&data[lo - start..hi - start], local, stride, fade)
    }
}
