use crate::render::{Meters, Peaks, Plan, Renderer};
use anyhow::{Context, bail, ensure};
use cadence_core::{Expression, Project};
use cpal::{
    BufferSize, Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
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

enum LiveEvent {
    Note(Key),
    Expression {
        track: u64,
        pitches: u128,
        state: Expression,
        epoch: u64,
    },
}

impl LiveEvent {
    fn epoch(&self) -> u64 {
        match self {
            Self::Note(key) => key.epoch,
            Self::Expression { epoch, .. } => *epoch,
        }
    }
}

struct Keys(Producer<LiveEvent>);

impl Keys {
    fn push(&mut self, key: Key) -> Result<(), rtrb::PushError<LiveEvent>> {
        self.0.push(LiveEvent::Note(key))
    }
}

struct Remote {
    plugins: crate::render::plugins::Pool,
    plans: Input<Option<Plan>>,
    requests: Input<Request>,
    desired: Request,
    keys: Keys,
    status: Output<(Request, Meters)>,
    peaks: Peaks,
    voice_warning: Option<&'static str>,
}

impl Remote {
    fn update(&mut self, plan: Plan) {
        self.peaks = plan.peaks();
        self.voice_warning = plan.voice_warning();
        self.plans.write(Some(plan));
    }
}

struct Callback {
    plans: Output<Option<Plan>>,
    requests: Output<Request>,
    applied: Request,
    keys: Consumer<LiveEvent>,
    status: Input<(Request, Meters)>,
    renderer: Renderer,
}

impl Callback {
    fn pair(project: Arc<Project>, sr: u32) -> (Remote, Self) {
        let mut plugins = crate::render::plugins::Pool::default();
        let plan = Plan::live(project, sr, &mut plugins);
        let voice_warning = plan.voice_warning();
        let renderer = Renderer::new(plan, sr as f32, false);
        let (plans, incoming) = TripleBuffer::<Option<Plan>>::default().split();
        let (requests, commands) = triple_buffer(&Request::default());
        let (keys, events) = RingBuffer::new(KEY_QUEUE);
        let (snapshot, status) = triple_buffer(&(Request::default(), renderer.meters()));
        (
            Remote {
                plugins,
                plans,
                requests,
                desired: Request::default(),
                keys: Keys(keys),
                status,
                peaks: renderer.peaks(),
                voice_warning,
            },
            Self {
                plans: incoming,
                requests: commands,
                applied: Request::default(),
                keys: events,
                status: snapshot,
                renderer,
            },
        )
    }

    fn begin(&mut self) {
        if self.plans.update()
            && let Some(next) = self.plans.output_buffer_mut()
        {
            self.renderer.replace(next);
        }
        let req = *self.requests.read();
        let transport_changed = req.play_id != self.applied.play_id;
        if transport_changed && !req.playing {
            self.renderer.pause();
        }
        if req.seek_id != self.applied.seek_id {
            self.renderer.seek(req.beat);
        } else if req.reset_id != self.applied.reset_id && (req.playing || !transport_changed) {
            self.renderer.panic();
        }
        if transport_changed && req.playing {
            self.renderer.play();
        }
        self.applied = req;
        for _ in 0..self.keys.slots() {
            let Ok(event) = self.keys.peek() else { break };
            if event.epoch() > req.reset_id {
                break;
            }
            if let Ok(event) = self.keys.pop()
                && event.epoch() == req.reset_id
            {
                match event {
                    LiveEvent::Note(key) if key.velocity > 0. => {
                        self.renderer.note_on(key.track, key.pitch, key.velocity)
                    }
                    LiveEvent::Note(key) => self.renderer.note_off(key.track, key.pitch),
                    LiveEvent::Expression {
                        track,
                        pitches,
                        state,
                        ..
                    } => self.renderer.express(track, pitches, state),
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
            remote,
            _stream: None,
            failed: Arc::default(),
            xruns: Arc::default(),
            device: None,
            rate: SILENT_RATE,
            heartbeat: Instant::now(),
        }
    }

    fn open(project: Arc<Project>) -> anyhow::Result<Self> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .context("No default audio output")?;
        let supported = device
            .default_output_config()
            .context("Could not read output format")?;
        let mut config = supported.config();
        ensure!(
            (8000..=192000).contains(&config.sample_rate) && config.channels > 0,
            "Unsupported audio output configuration"
        );
        let build = match supported.sample_format() {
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
            format => bail!("Unsupported output format: {format:?}"),
        };
        #[cfg(target_os = "linux")]
        if matches!(config.sample_rate, 44_100 | 48_000)
            && config.channels <= 2
            && let cpal::SupportedBufferSize::Range { min, max } = *supported.buffer_size()
            && (min..=max).contains(&128)
            && std::env::var("CADENCE_LOW_LATENCY").as_deref() == Ok("1")
        {
            config.buffer_size = BufferSize::Fixed(128);
            match build(&device, config, project.clone()) {
                Err(err) if err.kind() == ErrorKind::UnsupportedConfig => {}
                result => return result.context("Could not open the default audio output"),
            }
        }
        config.buffer_size = BufferSize::Fixed(BLOCK);
        build(&device, config, project.clone())
            .or_else(|_| {
                config.buffer_size = BufferSize::Default;
                build(&device, config, project)
            })
            .context("Could not open the default audio output")
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &Device,
        config: StreamConfig,
        project: Arc<Project>,
    ) -> Result<Self, cpal::Error> {
        let channels = config.channels as usize;
        let rate = config.sample_rate;
        let name = device
            .description()
            .map(|d| d.name().to_owned())
            .unwrap_or_else(|_| "Default output".into());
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
                ErrorKind::Xrun => {
                    glitches.fetch_add(1, Ordering::Relaxed);
                }
                _ => fatal.store(true, Ordering::Release),
            },
            Some(Duration::from_millis(500)),
        )?;
        stream.play()?;
        Ok(Self {
            remote,
            _stream: Some(stream),
            failed,
            xruns,
            device: Some(name),
            rate,
            heartbeat: Instant::now(),
        })
    }

    fn status(&mut self) -> Status {
        if self.remote.status.update() {
            self.heartbeat = Instant::now();
        }
        let (applied, meters) = self.remote.status.output_buffer();
        let desired = self.remote.desired;
        Status {
            playing: if desired.play_id == applied.play_id {
                meters.playing
            } else {
                desired.playing
            },
            beat: if desired.seek_id == applied.seek_id {
                meters.beat
            } else {
                desired.beat
            },
            sample_rate: self.rate,
            device: self.device.clone(),
            master: meters.master,
            tracks: self.remote.peaks.read(),
        }
    }

    fn resume_at(&mut self, status: &Status) {
        let request = Request {
            playing: status.playing,
            play_id: 1,
            beat: status.beat,
            seek_id: 1,
            reset_id: 1,
        };
        self.remote.desired = request;
        self.remote.requests.write(request);
    }
}

pub struct Engine {
    session: RefCell<Session>,
    project: Arc<Project>,
    silent: bool,
}

impl Engine {
    pub fn new(project: Arc<Project>, silent: bool) -> Self {
        let session = if silent {
            None
        } else {
            Session::open(project.clone()).ok()
        }
        .unwrap_or_else(|| Session::silent(project.clone()));
        Self {
            session: RefCell::new(session),
            project,
            silent,
        }
    }

    pub fn reconnect(&mut self) -> anyhow::Result<()> {
        ensure!(!self.silent, "Audio output is disabled in silent mode");
        if self.status().device.is_some() {
            return Ok(());
        }
        let mut output = Session::open(self.project.clone())?;
        let current = self.session.get_mut();
        output.resume_at(&current.status());
        output
            .xruns
            .fetch_add(current.xruns.load(Ordering::Relaxed), Ordering::Relaxed);
        *current = output;
        Ok(())
    }

    pub fn update(&mut self, project: Arc<Project>) {
        if Arc::ptr_eq(&self.project, &project) {
            return;
        }
        self.project = project;
        self.refresh_plugins();
    }

    pub fn refresh_plugins(&mut self) {
        let session = self.session.get_mut();
        let plan = Plan::live(
            self.project.clone(),
            session.rate,
            &mut session.remote.plugins,
        );
        session.remote.update(plan);
    }

    pub fn plugin_health(&self, track: u64) -> Option<crate::PluginHealth> {
        self.session.borrow().remote.plugins.status(track)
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
        let beat = if beat.is_finite() {
            beat.clamp(0., self.project.length)
        } else {
            0.
        };
        self.request(|req| {
            req.beat = beat;
            req.seek_id += 1;
            req.reset_id += 1;
        });
    }

    pub fn note_on(&mut self, track: u64, pitch: u8, velocity: f32) {
        let remote = &mut self.session.get_mut().remote;
        let key = Key {
            track,
            pitch: pitch.min(127),
            velocity,
            epoch: remote.desired.reset_id,
        };
        if remote.keys.push(key).is_err() {
            self.panic();
        }
    }

    pub fn note_off(&mut self, track: u64, pitch: u8) {
        self.note_on(track, pitch, 0.);
    }

    pub fn express(&mut self, track: u64, pitches: u128, state: Expression) {
        let remote = &mut self.session.get_mut().remote;
        let event = LiveEvent::Expression {
            track,
            pitches,
            state,
            epoch: remote.desired.reset_id,
        };
        if remote.keys.0.push(event).is_err() {
            self.panic();
        }
    }

    pub fn panic(&mut self) {
        self.request(|req| req.reset_id += 1);
    }

    pub fn xruns(&self) -> u64 {
        self.session.borrow().xruns.load(Ordering::Relaxed)
    }

    pub fn voice_warning(&self) -> Option<&'static str> {
        self.session.borrow().remote.voice_warning
    }

    pub fn media_status(&self) -> (u64, u64) {
        self.session.borrow().remote.status.output_buffer().1.media
    }

    pub fn duck_reduction_db(&self, index: usize) -> f32 {
        let gain = self.session.borrow().remote.peaks.duck_gain(index);
        (-20. * gain.log10()).max(0.)
    }

    pub fn status(&self) -> Status {
        let mut session = self.session.borrow_mut();
        let mut status = session.status();
        let gap = session.heartbeat.elapsed();
        if session.device.is_some()
            && (session.failed.load(Ordering::Acquire) || gap > Duration::from_secs(1))
        {
            let applied = session.remote.status.output_buffer().0;
            let desired = session.remote.desired;
            if status.playing
                && applied.play_id == desired.play_id
                && applied.seek_id == desired.seek_id
            {
                let before_end = status.beat < self.project.loop_end;
                status.beat = self.project.beat_after(status.beat, gap.as_secs_f64());
                if self.project.looping && before_end && status.beat >= self.project.loop_end {
                    let p = &self.project;
                    let span = p.seconds_between(p.loop_start, p.loop_end);
                    let carry = p.seconds_between(p.loop_end, status.beat).rem_euclid(span);
                    status.beat = p.beat_after(p.loop_start, carry);
                } else if status.beat >= self.project.length {
                    status.playing = false;
                    status.beat = self.project.length;
                }
            }
            let mut fallback = Session::silent(self.project.clone());
            fallback.xruns = session.xruns.clone();
            fallback.resume_at(&status);
            *session = fallback;
            return session.status();
        }
        status
    }
}

#[cfg(test)]
mod scale;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::project;
    use cadence_core::{Effect, EffectKind, Instrument};

    #[test]
    fn stereo_grid_effects_process_and_swap_without_callback_allocations() {
        let mut p = project();
        p.tracks = vec![p.tracks[0].clone(); 32];
        for (i, track) in p.tracks.iter_mut().enumerate() {
            track.gain = 0.15;
            track.clips[0].notes[0].pitch = 38 + i as u8;
            track.clips[0].notes[0].length = 4.;
            track.patch.graph = Some(Arc::new(cadence_grid::Graph::default()));
        }
        p.number_objects();
        let (mut ui, mut callback) = Callback::pair(Arc::new(p.clone()), SILENT_RATE);
        let mut out = [0f32; 512];
        let effects = cadence_grid::effect_presets();
        let mut elapsed = [0.; 128];
        for (i, (label, graph)) in std::iter::once(("Dry", None))
            .chain(
                effects
                    .iter()
                    .take(3)
                    .map(|(name, g)| (name.as_str(), Some(Arc::new(g.clone())))),
            )
            .chain(std::iter::once(("Removed", None)))
            .enumerate()
        {
            for track in &mut p.tracks {
                track.patch.fx_graph = graph.clone();
            }
            ui.requests.write(Request {
                playing: true,
                play_id: 1,
                seek_id: i as u64 + 1,
                ..Default::default()
            });
            let mut peak = 0f32;
            for (n, duration) in elapsed.iter_mut().enumerate() {
                if n % 32 == 0 {
                    p.tracks[0].patch.fx_wet = (n as f32 / 32.) / 3.;
                    ui.plans
                        .write(Some(Plan::new(Arc::new(p.clone()), SILENT_RATE as f32)));
                }
                let stats = allocation_counter::measure(|| {
                    let start = Instant::now();
                    callback.render(&mut out, 2);
                    *duration = start.elapsed().as_secs_f64() * 1e3;
                });
                assert_eq!((stats.count_total, stats.count_current), (0, 0));
                for v in out {
                    assert!(v.is_finite() && v.abs() <= 0.971);
                    peak = peak.max(v.abs());
                }
            }
            assert!(peak > 0.01);
            elapsed.sort_by(f64::total_cmp);
            println!(
                "{label}: 32 voices at {SILENT_RATE} Hz, 128 × 256 frames, render ms p50 {:.3} p95 {:.3} max {:.3}",
                elapsed[64], elapsed[121], elapsed[127]
            );
        }
    }

    #[test]
    fn callback_swaps_plans_without_allocating_or_deallocating() {
        let mut project = project();
        project.inserts = EffectKind::ALL
            .iter()
            .map(|&kind| Effect {
                kind,
                ..Default::default()
            })
            .collect();
        let (mut ui, mut callback) = Callback::pair(Arc::new(project.clone()), SILENT_RATE);
        let mut out = [0f32; 512];
        for i in 0..12 {
            project.bpm = 110. + i as f64;
            project.tracks[0].patch.instrument = Instrument::ALL[i % Instrument::ALL.len()];
            project.tracks[0].patch.graph =
                (i >= 10).then(|| Arc::new(cadence_grid::Graph::default()));
            ui.plans.write(Some(Plan::new(
                Arc::new(project.clone()),
                SILENT_RATE as f32,
            )));
            ui.requests.write(Request {
                playing: true,
                play_id: 1,
                beat: 0.01,
                seek_id: i as u64,
                reset_id: 0,
            });
            assert!(
                ui.keys
                    .push(Key {
                        track: 1,
                        pitch: 55,
                        velocity: 0.7,
                        epoch: 0
                    })
                    .is_ok()
            );
            let stats = allocation_counter::measure(|| {
                callback.render(&mut out, 2);
                callback.render(&mut out, 1);
                callback.render(&mut out, 6);
            });
            assert_eq!(stats.count_total, 0);
            assert_eq!(stats.count_current, 0);
            assert!(out.iter().all(|x| x.is_finite()));
        }
    }

    #[test]
    fn combined_pause_and_seek_restores_an_idle_playhead_past_the_loop() {
        let mut p = project();
        p.length = 64.;
        p.looping = true;
        p.loop_start = 0.;
        p.loop_end = 16.;
        let (mut ui, mut callback) = Callback::pair(Arc::new(p), SILENT_RATE);
        ui.requests.write(Request {
            play_id: 1,
            playing: true,
            ..Default::default()
        });
        let mut out = [0f32; 512];
        callback.render(&mut out, 2);
        assert!(ui.status.read().1.playing);
        ui.requests.write(Request {
            play_id: 2,
            playing: false,
            seek_id: 1,
            beat: 52.,
            reset_id: 2,
        });
        callback.render(&mut out, 2);
        let (_, stopped) = ui.status.read();
        assert!(!stopped.playing);
        assert_eq!(stopped.beat, 52.);
    }

    #[test]
    fn stale_keys_cannot_survive_an_emergency_stop() {
        let (mut ui, mut callback) = Callback::pair(Arc::new(project()), SILENT_RATE);
        for _ in 0..KEY_QUEUE {
            assert!(
                ui.keys
                    .push(Key {
                        track: 1,
                        pitch: 60,
                        velocity: 1.,
                        epoch: 0
                    })
                    .is_ok()
            );
        }
        ui.requests.write(Request {
            reset_id: 1,
            ..Default::default()
        });
        let mut out = [0f32; 512];
        callback.render(&mut out, 2);
        assert!(out.iter().all(|v| *v == 0.));
        assert!(
            ui.keys
                .push(Key {
                    track: 1,
                    pitch: 60,
                    velocity: 1.,
                    epoch: 1
                })
                .is_ok()
        );
        callback.render(&mut out, 2);
        assert!(out.iter().any(|v| *v != 0.));
    }

    #[test]
    fn live_callback_and_offline_render_match_when_split_into_unusual_blocks() {
        let mut p = project();
        p.tracks[0].delay = 0.57;
        p.tracks[0].reverb = 0.25;
        p.tracks[0].patch.graph = Some(Arc::new(cadence_grid::Graph::default()));
        p.inserts.push(Effect {
            kind: EffectKind::Chorus,
            ..Default::default()
        });
        let p = Arc::new(p);
        let mut offline = Renderer::new(
            Plan::new(p.clone(), SILENT_RATE as f32),
            SILENT_RATE as f32,
            true,
        );
        offline.play();
        let (mut ui, mut callback) = Callback::pair(p, SILENT_RATE);
        ui.requests.write(Request {
            playing: true,
            play_id: 1,
            ..Default::default()
        });
        let mut samples = [0f32; 1024];
        for n in [1, 76, 127, 256, 511, 31, 317]
            .into_iter()
            .cycle()
            .take(400)
        {
            callback.render(&mut samples[..n * 2], 2);
            for frame in samples[..n * 2].as_chunks::<2>().0 {
                assert_eq!(*frame, offline.frame());
            }
        }
    }

    #[test]
    #[ignore = "release callback timing study, entirely in memory"]
    fn callback_timing() {
        let mut stress = project();
        stress.length = 64.;
        stress.tracks[0].clips[0].length = 64.;
        stress.tracks[0].clips[0].notes[0].length = 64.;
        stress.tracks[0].patch.instrument = Instrument::Pad;
        stress.tracks[0].patch.layer = Some(Instrument::Keys);
        stress.tracks[0].inserts = vec![
            Effect::default(),
            Effect {
                kind: EffectKind::Chorus,
                ..Default::default()
            },
        ];
        stress.tracks = vec![stress.tracks[0].clone(); 32];
        for (i, track) in stress.tracks.iter_mut().enumerate() {
            track.gain = 0.18;
            track.clips[0].notes[0].pitch = 35 + i as u8;
        }
        stress.name = "32 x Pad + Keys, 64 inserts".into();
        stress.number_objects();
        let mut projects = cadence_core::library::songs();
        projects.push(stress.clone());
        stress.name = "32 x Pad + Keys, 192 mixing inserts".into();
        for t in &mut stress.tracks {
            use EffectKind::*;
            t.inserts = [LowCut, BellEq, Tape, Pump, AutoPan, Phaser]
                .map(Effect::new)
                .into();
        }
        projects.push(stress);
        for p in projects {
            let title = p.name.clone();
            let (mut ui, mut callback) = Callback::pair(Arc::new(p), SILENT_RATE);
            ui.requests.write(Request {
                playing: true,
                play_id: 1,
                ..Default::default()
            });
            let mut scratch = [0f32; 512];
            let mut samples = Vec::with_capacity(2048);
            let mut peak = 0f32;
            let mut sum = 0f64;
            for _ in 0..2048 {
                let start = Instant::now();
                callback.render(&mut scratch, 2);
                samples.push(start.elapsed().as_secs_f64() * 1e3);
                for x in scratch {
                    assert!(x.is_finite() && x.abs() <= 0.971);
                    peak = peak.max(x.abs());
                    sum += (x as f64).powi(2);
                }
            }
            samples.sort_by(f64::total_cmp);
            let avg = samples.iter().sum::<f64>() / samples.len() as f64;
            let budget = 256. / 48.;
            let rms = (sum / (2048. * 512.)).sqrt();
            println!(
                "{title}: avg {avg:.3} p50 {:.3} p99 {:.3} max {:.3} ms, {} over budget ({budget:.3} ms); {:.1}x realtime, peak {:.2} dBFS, RMS {:.2} dBFS",
                samples[1024],
                samples[2027],
                samples[2047],
                samples.iter().filter(|t| **t > budget).count(),
                budget / avg,
                20. * peak.log10(),
                20. * rms.log10()
            );
        }
    }
}
