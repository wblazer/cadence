use crate::{
    dsp::{Frame, SILENCE},
    voice::interpolate,
};
use anyhow::{Result, bail};
use cadence_core::Sample;
use rtrb::{Consumer, Producer, RingBuffer};
use std::{ops::Range, sync::Arc, thread, time::Duration};
#[cfg(test)]
mod tests;

const PAGE: usize = 8192;
const PAD: usize = 24;
const SLOTS: usize = 512;
const BUCKETS: usize = 1024;
const NONE: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Key {
    token: u64,
    page: usize,
}

impl Key {
    fn bucket(self) -> usize {
        let x = self.token.wrapping_mul(0x9e3779b97f4a7c15)
            ^ (self.page as u64).wrapping_mul(0x517cc1b727220a95);
        (x >> 54) as usize
    }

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
        let (send, mut jobs) = RingBuffer::<Job>::new(SLOTS);
        let (mut ready, recv) = RingBuffer::<Ready>::new(SLOTS);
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

#[derive(Default)]
struct Slot {
    key: Key,
    next: usize,
    used: u64,
    pending: bool,
    data: Vec<Frame>,
}

pub(crate) struct Reader {
    worker: Option<Worker>,
    slots: Vec<Slot>,
    table: Vec<usize>,
    clock: u64,
    pub underruns: u64,
    pub errors: u64,
    error: Option<anyhow::Error>,
}

impl Reader {
    pub fn new(offline: bool) -> Self {
        Self {
            worker: (!offline).then(Worker::spawn),
            slots: (0..SLOTS).map(|_| Slot::default()).collect(),
            table: vec![NONE; BUCKETS],
            clock: 0,
            underruns: 0,
            errors: 0,
            error: None,
        }
    }

    pub fn check(&self) -> Result<()> {
        if let Some(err) = &self.error {
            bail!("Cannot render audio: {err:#}");
        }
        Ok(())
    }

    pub fn pump(&mut self) -> bool {
        let mut received = false;
        if let Some(worker) = &mut self.worker {
            while let Ok(done) = worker.recv.pop() {
                received = true;
                let slot = &mut self.slots[done.slot];
                slot.pending = false;
                if done.data.is_empty() {
                    self.errors += 1;
                }
                slot.data = done.data;
            }
            received |= worker.send.is_abandoned();
        }
        received
    }

    #[inline]
    fn find(&mut self, key: Key) -> Option<usize> {
        let mut i = self.table[key.bucket()];
        while i != NONE {
            let s = &mut self.slots[i];
            if s.key == key {
                self.clock = self.clock.wrapping_add(1);
                s.used = self.clock;
                return Some(i);
            }
            i = s.next;
        }
        None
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
        let i = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.pending)
            .min_by_key(|(_, s)| s.used)?
            .0;
        let old = self.slots[i].key;
        if old.token != 0 {
            let bucket = old.bucket();
            let next = self.slots[i].next;
            let mut p = self.table[bucket];
            if p == i {
                self.table[bucket] = next;
            } else {
                while self.slots[p].next != i {
                    p = self.slots[p].next;
                }
                self.slots[p].next = next;
            }
        }
        let s = &mut self.slots[i];
        s.key = key;
        s.next = self.table[key.bucket()];
        self.table[key.bucket()] = i;
        self.clock = self.clock.wrapping_add(1);
        s.used = self.clock;
        if let Some(worker) = &mut self.worker {
            let job = Job {
                sample: sample.clone(),
                slot: i,
                key,
                data: std::mem::take(&mut s.data),
            };
            s.pending = worker.send.push(job).is_ok();
        } else if let Err(error) = read(key, sample, &mut s.data) {
            s.data.clear();
            self.errors += 1;
            self.error = Some(error);
        }
        Some(i)
    }

    fn page(&mut self, sample: &Arc<Sample>, key: Key) -> Option<usize> {
        self.find(key).or_else(|| self.load(sample, key))
    }

    pub fn prime(&mut self, sample: &Arc<Sample>, at: usize, rev: bool) -> bool {
        let Some(token) = sample.disk.as_ref().and_then(|d| d.token()) else {
            return true;
        };
        if self.worker.is_none() || at >= sample.frame_count() {
            return true;
        }
        if self.worker.as_ref().is_some_and(|w| w.send.is_abandoned()) {
            self.errors = self.errors.max(1);
            return true;
        }
        let page = at / PAGE;
        let mut pending = self
            .page(sample, Key { token, page })
            .is_none_or(|i| self.slots[i].pending);
        let next = if rev {
            page.checked_sub(1)
        } else {
            Some(page + 1)
        };
        if let Some(page) = next
            && page * PAGE < sample.frame_count()
        {
            pending |= self
                .page(sample, Key { token, page })
                .is_none_or(|i| self.slots[i].pending);
        }
        !pending
    }

    fn page_data(&mut self, sample: &Arc<Sample>, key: Key) -> &[Frame] {
        if let Some(i) = self.page(sample, key)
            && !self.slots[i].pending
        {
            return &self.slots[i].data;
        }
        self.underruns += 1;
        &[]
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
