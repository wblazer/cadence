use crate::render::{Meters, Plan, Renderer};
use cadence_core::Project;
use cpal::{
    BufferSize, Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    cell::RefCell,
    sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}},
    thread,
    time::{Duration, Instant},
};
use triple_buffer::{Input, Output, TripleBuffer, triple_buffer};

const SILENT_RATE: u32 = 48_000;
const BLOCK: u32 = 256;
const KEY_QUEUE: usize = 512;

#[derive(Clone, Debug)]
pub struct Status {
    pub playing: bool,
    pub beat: f64,
    pub device: Option<String>,
    pub sample_rate: u32,
    pub master: [f32; 2],
    pub tracks: Vec<[f32; 2]>,
}

#[derive(Clone, Copy, Default)]
struct Request {
    play_id: u64,
    playing: bool,
    seek_id: u64,
    beat: f64,
    reset_id: u64,
}

#[derive(Clone, Copy)]
struct Key {
    track: u64,
    pitch: u8,
    velocity: f32,
    epoch: u64,
}

struct Remote {
    plans: Input<Option<Plan>>,
    requests: Input<Request>,
    desired: Request,
    keys: Producer<Key>,
    status: Output<(Request, Meters)>,
}

struct Callback {
    plans: Output<Option<Plan>>,
    requests: Output<Request>,
    applied: Request,
    keys: Consumer<Key>,
    status: Input<(Request, Meters)>,
    renderer: Renderer,
}

impl Callback {
    fn pair(project: Arc<Project>, sr: u32) -> (Remote, Self) {
        let renderer = Renderer::new(Plan::new(project, sr as f32), sr as f32, false);
        let (plans, incoming) = TripleBuffer::<Option<Plan>>::default().split();
        let (requests, commands) = triple_buffer(&Request::default());
        let (keys, events) = RingBuffer::new(KEY_QUEUE);
        let (snapshot, status) = triple_buffer(&(Request::default(), renderer.meters()));
        (
            Remote { plans, requests, desired: Request::default(), keys, status },
            Self {
                plans: incoming, requests: commands, applied: Request::default(),
                keys: events, status: snapshot, renderer,
            },
        )
    }

    fn begin(&mut self) {
        if self.plans.update() && let Some(next) = self.plans.output_buffer_mut() {
            self.renderer.replace(next);
        }
        let req = *self.requests.read();
        if req.reset_id != self.applied.reset_id {
            self.renderer.panic();
        }
        if req.seek_id != self.applied.seek_id {
            self.renderer.seek(req.beat);
        }
        if req.play_id != self.applied.play_id {
            if req.playing {
                self.renderer.play();
            } else {
                self.renderer.pause();
            }
        }
        self.applied = req;
        for _ in 0..self.keys.slots() {
            let Ok(event) = self.keys.peek() else { break };
            if event.epoch > req.reset_id {
                break;
            }
            if let Ok(key) = self.keys.pop() && key.epoch == req.reset_id {
                if key.velocity > 0. {
                    self.renderer.note_on(key.track, key.pitch, key.velocity);
                } else {
                    self.renderer.note_off(key.track, key.pitch);
                }
            }
        }
    }

    fn render<T: SizedSample + FromSample<f32>>(&mut self, samples: &mut [T], channels: usize) {
        self.begin();
        for frame in samples.chunks_mut(channels) {
            let [left, right] = self.renderer.frame();
            if frame.len() == 1 {
                frame[0] = T::from_sample((left + right) * 0.5);
            } else {
                frame[0] = T::from_sample(left);
                frame[1] = T::from_sample(right);
                frame[2..].fill(T::EQUILIBRIUM);
            }
        }
        self.status.write((self.applied, self.renderer.meters()));
    }
}

struct Session {
    remote: Remote,
    _stream: Option<Stream>,
    failed: Arc<AtomicBool>,
    xruns: Arc<AtomicU64>,
    device: Option<String>,
    rate: u32,
    heartbeat: Instant,
}

impl Session {
    fn silent(project: Arc<Project>) -> Self {
        let (remote, mut callback) = Callback::pair(project, SILENT_RATE);
        thread::spawn(move || {
            let mut scratch = [0f32; BLOCK as usize * 2];
            let period = Duration::from_secs_f64(BLOCK as f64 / SILENT_RATE as f64);
            let mut deadline = Instant::now();
            while !callback.keys.is_abandoned() {
                callback.render(&mut scratch, 2);
                deadline += period;
                let now = Instant::now();
                if deadline > now {
                    thread::sleep(deadline - now);
                } else if now - deadline > Duration::from_millis(120) {
                    deadline = now;
                }
            }
        });
        Self {
            remote, _stream: None, failed: Arc::default(), xruns: Arc::default(), device: None,
            rate: SILENT_RATE, heartbeat: Instant::now(),
        }
    }

    fn open(project: Arc<Project>) -> Option<Self> {
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let mut config = supported.config();
        if !(8000..=192000).contains(&config.sample_rate) || config.channels == 0 {
            return None;
        }
        for buffer in [BufferSize::Fixed(BLOCK), BufferSize::Default] {
            config.buffer_size = buffer;
            let session = match supported.sample_format() {
                SampleFormat::I8 => Self::build::<i8>,
                SampleFormat::I16 => Self::build::<i16>,
                SampleFormat::I24 => Self::build::<cpal::I24>,
                SampleFormat::I32 => Self::build::<i32>,
                SampleFormat::I64 => Self::build::<i64>,
                SampleFormat::U8 => Self::build::<u8>,
                SampleFormat::U16 => Self::build::<u16>,
                SampleFormat::U32 => Self::build::<u32>,
                SampleFormat::U64 => Self::build::<u64>,
                SampleFormat::F32 => Self::build::<f32>,
                SampleFormat::F64 => Self::build::<f64>,
                _ => return None,
            };
            if let Ok(output) = session(&device, config, project.clone()) {
                return Some(output);
            }
        }
        None
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &Device, config: StreamConfig, project: Arc<Project>,
    ) -> Result<Self, cpal::Error> {
        let channels = config.channels as usize;
        let rate = config.sample_rate;
        let name = device.description().map(|d| d.name().to_owned()).unwrap_or_else(|_| "Default output".into());
        let (remote, mut callback) = Callback::pair(project, rate);
        let failed = Arc::new(AtomicBool::new(false));
        let xruns = Arc::new(AtomicU64::new(0));
        let fatal = failed.clone();
        let glitches = xruns.clone();
        let stream = device.build_output_stream(
            config,
            move |data: &mut [T], _| callback.render(data, channels),
            move |error| match error.kind() {
                ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {}
                ErrorKind::Xrun => { glitches.fetch_add(1, Ordering::Relaxed); }
                _ => fatal.store(true, Ordering::Release),
            },
            Some(Duration::from_millis(500)),
        )?;
        stream.play()?;
        Ok(Self { remote, _stream: Some(stream), failed, xruns, device: Some(name), rate, heartbeat: Instant::now() })
    }

    fn status(&mut self) -> Status {
        if self.remote.status.update() {
            self.heartbeat = Instant::now();
        }
        let (applied, meters) = self.remote.status.output_buffer();
        let desired = self.remote.desired;
        Status {
            playing: if desired.play_id == applied.play_id { meters.playing } else { desired.playing },
            beat: if desired.seek_id == applied.seek_id { meters.beat } else { desired.beat },
            sample_rate: self.rate, device: self.device.clone(),
            master: meters.master, tracks: meters.tracks[..meters.len].to_vec(),
        }
    }
}

pub struct Engine {
    session: RefCell<Session>,
    project: Arc<Project>,
}

impl Engine {
    pub fn new(project: Arc<Project>, silent: bool) -> Self {
        let session = if silent { None } else { Session::open(project.clone()) }
            .unwrap_or_else(|| Session::silent(project.clone()));
        Self { session: RefCell::new(session), project }
    }

    pub fn update(&mut self, project: Arc<Project>) {
        let session = self.session.get_mut();
        session.remote.plans.write(Some(Plan::new(project.clone(), session.rate as f32)));
        self.project = project;
    }

    fn request(&mut self, f: impl FnOnce(&mut Request)) {
        let remote = &mut self.session.get_mut().remote;
        f(&mut remote.desired);
        remote.requests.write(remote.desired);
    }

    pub fn play(&mut self) {
        self.request(|req| {
            req.playing = true;
            req.play_id += 1;
        });
    }

    pub fn pause(&mut self) {
        self.request(|req| {
            req.playing = false;
            req.play_id += 1;
            req.reset_id += 1;
        });
    }

    pub fn seek(&mut self, beat: f64) {
        let beat = if beat.is_finite() { beat.clamp(0., self.project.length) } else { 0. };
        self.request(|req| {
            req.beat = beat;
            req.seek_id += 1;
            req.reset_id += 1;
        });
    }

    pub fn note_on(&mut self, track: u64, pitch: u8, velocity: f32) {
        let remote = &mut self.session.get_mut().remote;
        let key = Key { track, pitch: pitch.min(127), velocity, epoch: remote.desired.reset_id };
        if remote.keys.push(key).is_err() {
            self.panic();
        }
    }

    pub fn note_off(&mut self, track: u64, pitch: u8) {
        self.note_on(track, pitch, 0.);
    }

    pub fn panic(&mut self) {
        self.request(|req| req.reset_id += 1);
    }

    pub fn xruns(&self) -> u64 {
        self.session.borrow().xruns.load(Ordering::Relaxed)
    }

    pub fn status(&self) -> Status {
        let mut session = self.session.borrow_mut();
        let status = session.status();
        if session.device.is_some() && (session.failed.load(Ordering::Acquire) || session.heartbeat.elapsed() > Duration::from_secs(1)) {
            let mut fallback = Session::silent(self.project.clone());
            let request = Request { playing: status.playing, play_id: 1, beat: status.beat, seek_id: 1, reset_id: 1 };
            fallback.remote.desired = request;
            fallback.remote.requests.write(request);
            *session = fallback;
            return session.status();
        }
        status
    }
}
