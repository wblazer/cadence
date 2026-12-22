use super::*;
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default)]
pub struct Health {
    pub ready: bool,
    pub aligned_frames: usize,
    pub missed: u64,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Pool {
    routes: HashMap<u64, Arc<Link>>,
    delay: usize,
}

impl Pool {
    pub(crate) fn status(&self, track: u64) -> Option<Health> {
        let link = self.routes.get(&track)?;
        Some(Health {
            ready: link.ready.load(Ordering::Acquire),
            aligned_frames: self.delay,
            missed: link.missed.load(Ordering::Relaxed),
            error: link.error.lock().ok()?.clone(),
        })
    }

    pub(super) fn prepare(&mut self, project: &Project, rate: u32, board: Option<&mut Board>) {
        let Some(board) = board else {
            self.close();
            self.routes.clear();
            self.delay = 0;
            return;
        };
        self.delay = board.clock.beats.len();
        let mut next = HashMap::new();
        let generation = cadence_clap::generation();
        for &i in &board.active {
            let Some(lane) = &mut board.lanes[i].route else {
                continue;
            };
            let track = &project.tracks[i];
            let slots = &track.plugins;
            let route = if let Some(old) = self.routes.get(&track.id)
                && old.generation == generation
                && old.latency == lane.latency
                && old.reuse(slots)
            {
                self.routes.remove(&track.id).unwrap()
            } else {
                Link::start(slots, rate, generation, lane.latency)
            };
            lane.live = Some(route.clone());
            next.insert(track.id, route);
        }
        self.close();
        self.routes = next;
    }

    fn close(&self) {
        for link in self.routes.values() {
            link.stop.store(true, Ordering::Release);
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.close();
    }
}

pub(super) struct Link {
    generation: u64,
    latency: Option<usize>,
    settings: Mutex<Arc<[Plugin]>>,
    ready: AtomicBool,
    error: Mutex<Option<String>>,
    missed: AtomicU64,
    stop: AtomicBool,
    handoff: Mutex<Option<Endpoint>>,
}

pub(super) struct Endpoint {
    input: Producer<(u64, Block)>,
    output: Consumer<(u64, Frames)>,
    first_block: Option<u64>,
}

impl Link {
    fn reuse(&self, slots: &[Plugin]) -> bool {
        let Ok(mut previous) = self.settings.lock() else {
            return false;
        };
        if previous.len() != slots.len()
            || previous
                .iter()
                .zip(slots)
                .any(|(a, b)| a.id != b.id || a.bypass != b.bypass)
        {
            return false;
        }
        if previous.as_ref() != slots {
            if self.error.lock().is_ok_and(|e| e.is_some()) {
                return false;
            }
            *previous = slots.into();
        }
        true
    }

    fn start(slots: &[Plugin], rate: u32, generation: u64, latency: Option<usize>) -> Arc<Self> {
        let (input, receive) = RingBuffer::new(16);
        let (send, output) = RingBuffer::new(16);
        let link = Arc::new(Self {
            generation,
            latency,
            settings: Mutex::new(slots.into()),
            ready: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            error: Mutex::new(None),
            missed: AtomicU64::new(0),
            handoff: Mutex::new(Some(Endpoint {
                input,
                output,
                first_block: None,
            })),
        });
        if latency.is_none() {
            link.fail(EXCESS_LATENCY.into());
        } else if let Err(e) = cadence_clap::check(slots) {
            link.fail(e.to_string());
        } else {
            let run = link.clone();
            if let Err(e) = thread::Builder::new()
                .name("cadence-clap".into())
                .spawn(move || {
                    if let Err(e) = run.pump(rate, receive, send) {
                        run.fail(e.to_string());
                    }
                })
            {
                link.fail(e.to_string());
            }
        }
        link
    }

    fn fail(&self, msg: String) {
        self.ready.store(false, Ordering::Release);
        if let Ok(mut e) = self.error.lock() {
            *e = Some(msg);
        }
    }

    fn pump(
        &self,
        rate: u32,
        mut input: Consumer<(u64, Block)>,
        mut output: Producer<(u64, Frames)>,
    ) -> Result<()> {
        let desired = || self.settings.lock().unwrap().clone();
        let mut current = desired();
        let mut worker = Worker::open(&current, rate, self.latency.context(EXCESS_LATENCY)?)?;
        self.ready.store(true, Ordering::Release);
        let mut active = Instant::now();
        while !self.stop.load(Ordering::Acquire) && self.generation == cadence_clap::generation() {
            let Ok((seq, block)) = input.pop() else {
                let sleep = if active.elapsed() > Duration::from_millis(100) {
                    3000
                } else {
                    650
                };
                thread::sleep(Duration::from_micros(sleep));
                continue;
            };
            active = Instant::now();
            let next = desired();
            if !Arc::ptr_eq(&next, &current) {
                worker.update(&next)?;
                current = next;
            }
            let frames = worker.process(&block)?;
            let _ = output.push((seq, frames));
        }
        Ok(())
    }

    pub(super) fn take_endpoint(&self) -> Option<Endpoint> {
        self.handoff.try_lock().ok()?.take()
    }

    pub(super) fn read(&self, port: &mut Endpoint, seq: u64) -> Option<Frames> {
        if port.first_block.is_none_or(|first| seq < first) {
            return None;
        }
        for _ in 0..port.output.slots() {
            if port.output.peek().is_ok_and(|(id, _)| *id > seq) {
                break;
            }
            let Ok((id, frames)) = port.output.pop() else {
                break;
            };
            if id == seq {
                return Some(frames);
            }
        }
        if self.ready.load(Ordering::Relaxed) {
            self.missed.fetch_add(1, Ordering::Relaxed);
        }
        None
    }
}

impl Endpoint {
    pub(super) fn submit(&mut self, seq: u64, block: &Block) -> bool {
        self.first_block.get_or_insert(seq);
        self.input.push((seq, *block)).is_ok()
    }
}

#[test]
fn a_fresh_rack_only_owes_responses_for_its_own_blocks() {
    let link = Link::start(&[], 48000, 0, None);
    let mut port = link.take_endpoint().unwrap();
    let (mut send, output) = RingBuffer::new(4);
    port.output = output;
    link.ready.store(true, Ordering::Release);
    let block = Block::default();
    let wet = [[0.25, -0.25]; BLOCK];
    let usage = allocation_counter::measure(|| {
        assert!(port.submit(41, &block));
        send.push((41, wet)).unwrap();
        assert!(link.read(&mut port, 39).is_none());
        assert!(port.submit(42, &block));
        assert!(link.read(&mut port, 40).is_none());
        assert_eq!(link.missed.load(Ordering::Relaxed), 0);
        assert_eq!(link.read(&mut port, 41), Some(wet));
        assert!(link.read(&mut port, 42).is_none());
        assert_eq!(link.missed.load(Ordering::Relaxed), 1);
    });
    assert_eq!(usage.count_total, 0);
}
