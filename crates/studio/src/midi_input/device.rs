use super::{Event, Message};
use midir::{Ignore, MidiInput};
use rtrb::{Consumer, Producer, RingBuffer};
use rune::Waker;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const CAPACITY: usize = 512;
pub(super) const DISCONNECTED: &str = "MIDI input disconnected. Reconnect and refresh.";

#[derive(Clone, PartialEq)]
pub(super) struct Port {
    pub id: String,
    pub name: String,
}

impl Port {
    pub fn label(&self) -> &str {
        #[cfg(target_os = "linux")]
        if let Some((client, port)) = self.name.split_once(':')
            && port.starts_with(client)
        {
            return port;
        }
        &self.name
    }
}

pub(super) type Updates<T> = Receiver<Result<T, String>>;

pub(super) fn worker<T: Send + 'static>(
    wake: Waker,
    run: impl FnOnce(&dyn Fn(T)) -> Result<(), String> + Send + 'static,
) -> Result<Updates<T>, String> {
    let (tx, rx) = mpsc::sync_channel(2);
    thread::Builder::new()
        .name("cadence-midi".into())
        .spawn(move || {
            let notify = |result| {
                if tx.try_send(result).is_ok() {
                    wake();
                }
            };
            match catch_unwind(AssertUnwindSafe(|| run(&|value| notify(Ok(value))))) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => notify(Err(error)),
                Err(_) => notify(Err("MIDI service stopped. Refresh to try again.".into())),
            }
        })
        .map_err(|e| format!("Couldn't start MIDI service: {e}"))?;
    Ok(rx)
}

fn client() -> Result<MidiInput, String> {
    MidiInput::new("Cadence")
        .map_err(|_| "MIDI unavailable. Check device permissions or use the typing keys.".into())
}

pub(super) fn scan(wake: Waker) -> Result<Updates<Vec<Port>>, String> {
    worker(wake, |ready| {
        let input = client()?;
        ready(
            input
                .ports()
                .into_iter()
                .filter_map(|port| {
                    Some(Port {
                        name: input.port_name(&port).ok()?,
                        id: port.id(),
                    })
                })
                .collect(),
        );
        Ok(())
    })
}

#[derive(Default)]
struct Signal {
    pending: AtomicBool,
    overflow: AtomicBool,
    closed: AtomicBool,
}

pub(super) struct Callback {
    queue: Producer<Event>,
    signal: Arc<Signal>,
    wake: Waker,
    clock: Option<(u64, Instant)>,
}

impl Callback {
    fn packet(&mut self, micros: u64, bytes: &[u8]) {
        let now = Instant::now();
        let at = self
            .clock
            .filter(|&(previous, _)| micros > previous)
            .and_then(|(previous, at)| at.checked_add(Duration::from_micros(micros - previous)))
            .filter(|&at| at <= now && now.duration_since(at) < Duration::from_secs(1))
            .unwrap_or(now);
        self.clock = (micros != 0).then_some((micros, at));
        self.receive(bytes, at);
    }

    pub fn receive(&mut self, bytes: &[u8], at: Instant) {
        let Some(message) = Message::packet(bytes) else {
            return;
        };
        if self.signal.overflow.load(Ordering::Acquire) || self.queue.is_abandoned() {
            return;
        }
        if self.queue.push(Event { message, at }).is_err() {
            self.signal.overflow.store(true, Ordering::Release);
        }
        if !self.signal.pending.swap(true, Ordering::AcqRel) {
            (self.wake)();
        }
    }
}

impl Drop for Callback {
    fn drop(&mut self) {
        if !self.queue.is_abandoned() {
            self.signal.closed.store(true, Ordering::Release);
            (self.wake)();
        }
    }
}

pub(super) struct Connection {
    pub port: Port,
    pub ready: bool,
    updates: Updates<()>,
    _stop: Sender<()>,
    signal: Arc<Signal>,
    queue: Consumer<Event>,
    since: Instant,
}

impl Connection {
    pub fn open(port: Port, wake: Waker) -> Result<Self, String> {
        Self::start(port.clone(), wake, move |callback, stop, ready| {
            let mut input = client()?;
            let monitor = client()?;
            let source = input
                .find_port_by_id(&port.id)
                .filter(|p| input.port_name(p).ok().as_ref() == Some(&port.name))
                .ok_or("MIDI input changed. Refresh and choose it again.")?;
            input.ignore(Ignore::All);
            if stop.try_recv() == Err(TryRecvError::Disconnected) {
                return Ok(());
            }
            let _connection = input
                .connect(
                    &source,
                    "Cadence keys",
                    |micros, bytes, callback| callback.packet(micros, bytes),
                    callback,
                )
                .map_err(|e| format!("Couldn't connect MIDI input: {e}"))?;
            ready(());
            while stop.recv_timeout(Duration::from_millis(350)) == Err(RecvTimeoutError::Timeout) {
                if monitor.port_name(&source).ok().as_ref() != Some(&port.name) {
                    return Err(DISCONNECTED.into());
                }
            }
            Ok(())
        })
    }

    pub fn start(
        port: Port,
        wake: Waker,
        run: impl FnOnce(Callback, Receiver<()>, &dyn Fn(())) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, String> {
        let (tx, stop) = mpsc::channel();
        let (queue, events) = RingBuffer::new(CAPACITY);
        let signal = Arc::<Signal>::default();
        let callback = Callback {
            queue,
            signal: signal.clone(),
            wake: wake.clone(),
            clock: None,
        };
        let since = Instant::now();
        let updates = worker(wake, move |ready| run(callback, stop, ready))?;
        Ok(Self {
            port,
            ready: false,
            updates,
            _stop: tx,
            signal,
            queue: events,
            since,
        })
    }

    pub fn poll(&mut self) -> Result<usize, String> {
        loop {
            match self.updates.try_recv() {
                Ok(Ok(())) => self.ready = true,
                Ok(Err(error)) => return Err(error),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Err("MIDI input stopped. Refresh to try again.".into());
                }
            }
        }
        if !self.ready {
            return Ok(0);
        }
        if self.signal.closed.load(Ordering::Acquire) {
            return Err(DISCONNECTED.into());
        }
        self.signal.pending.swap(false, Ordering::AcqRel);
        Ok(self.queue.slots())
    }

    pub fn overflowed(&self) -> bool {
        self.signal.overflow.load(Ordering::Acquire)
    }

    pub fn reset(&mut self) {
        self.since = Instant::now();
        self.signal.pending.swap(false, Ordering::AcqRel);
        for _ in 0..self.queue.slots() {
            let _ = self.queue.pop();
        }
        self.signal.overflow.store(false, Ordering::Release);
    }

    pub fn pop(&mut self) -> Option<Event> {
        self.queue.pop().ok().filter(|e| e.at >= self.since)
    }
}
