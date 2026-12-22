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
    pub missed: u64,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Pool {
    routes: HashMap<u64, Arc<Link>>,
}

impl Pool {
    pub(crate) fn status(&self, track: u64) -> Option<Health> {
        let link = self.routes.get(&track)?;
        Some(Health {
            ready: link.ready.load(Ordering::Acquire),
            missed: link.missed.load(Ordering::Relaxed),
            error: link.error.lock().ok()?.clone(),
        })
    }

    pub(super) fn prepare(&mut self, project: &Project, rate: u32) {
        let mut next = HashMap::new();
        let generation = cadence_clap::generation();
        for track in &project.tracks {
            let slots = &track.plugins;
            if track.muted || !slots.iter().any(|s| !s.bypass) {
                continue;
            }
            let route = if let Some(old) = self.routes.get(&track.id)
                && old.generation == generation
                && old.reuse(slots)
            {
                self.routes.remove(&track.id).unwrap()
            } else {
                Link::start(slots, rate, generation)
            };
            next.insert(track.id, route);
        }
        self.close();
        self.routes = next;
    }

    pub(super) fn get(&self, id: u64) -> Option<Arc<Link>> {
        self.routes.get(&id).cloned()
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

    fn start(slots: &[Plugin], rate: u32, generation: u64) -> Arc<Self> {
        let (input, receive) = RingBuffer::new(16);
        let (send, output) = RingBuffer::new(16);
        let link = Arc::new(Self {
            generation,
            settings: Mutex::new(slots.into()),
            ready: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            error: Mutex::new(None),
            missed: AtomicU64::new(0),
            handoff: Mutex::new(Some(Endpoint { input, output })),
        });
        if let Err(e) = cadence_clap::check(slots) {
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
        let mut worker = Worker::open(&current, rate)?;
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

    pub(super) fn read(&self, port: &mut Endpoint, seq: u64, out: &mut [Frame]) {
        for _ in 0..port.output.slots() {
            if port.output.peek().is_ok_and(|(id, _)| *id > seq) {
                break;
            }
            let Ok((id, frames)) = port.output.pop() else {
                break;
            };
            if id == seq {
                out.copy_from_slice(&frames);
                return;
            }
        }
        if self.ready.load(Ordering::Relaxed) {
            self.missed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Endpoint {
    pub(super) fn submit(&mut self, seq: u64, block: &Block) -> bool {
        self.input.push((seq, *block)).is_ok()
    }
}
