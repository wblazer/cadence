use super::*;
use anyhow::{Context, bail};
use cpal::{
    Device, ErrorKind, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, StreamTrait},
};
use std::sync::atomic::AtomicU32;

#[derive(Clone, Copy, Debug)]
pub struct OutputInfo {
    pub backend: &'static str,
    pub channels: u16,
    pub sample_rate: u32,
    pub frames: u32,
    pub xruns: u64,
}

#[derive(Default)]
struct Health {
    frames: AtomicU32,
    callbacks: AtomicU32,
    retired: AtomicBool,
    xruns: Arc<AtomicU64>,
    failed: Arc<AtomicBool>,
}

pub struct PreparedOutput {
    stream: Option<Stream>,
    handoff: Producer<Box<Callback>>,
    health: Arc<Health>,
    config: StreamConfig,
    name: String,
    backend: &'static str,
}

impl PreparedOutput {
    pub fn open(request: &devices::Output) -> anyhow::Result<Self> {
        let device = devices::resolve(request.port.as_ref(), false)?;
        let supported = if let Some(rate) = request.rate {
            devices::choose_format(device.supported_output_configs()?, 1, Some(rate))
                .with_context(|| format!("Output doesn't support {rate} Hz. Try Auto."))?
        } else {
            device
                .default_output_config()
                .context("Could not read output format")?
        };
        ensure!(
            (8000..=192000).contains(&supported.sample_rate()) && supported.channels() > 0,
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
        let output = devices::open(&supported, request.profile, |config| build(&device, config))
            .context("Could not start output")?;
        let started = Instant::now();
        while output.health.callbacks.load(Ordering::Acquire) < 2 {
            ensure!(
                !output.health.failed.load(Ordering::Acquire)
                    && started.elapsed() < Duration::from_millis(1500),
                "No response from output. Check the connection or try the system default."
            );
            thread::sleep(Duration::from_millis(2));
        }
        Ok(output)
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &Device,
        config: StreamConfig,
    ) -> Result<Self, cpal::Error> {
        let channels = config.channels as usize;
        let name = device
            .description()
            .map(|d| d.name().to_owned())
            .unwrap_or_else(|_| "Default output".into());
        let backend = device.id().map_or("Audio", |id| id.host().name());
        let (handoff, mut next) = RingBuffer::<Box<Callback>>::new(1);
        let mut callback = None;
        let health = Arc::new(Health::default());
        let state = health.clone();
        let errors = health.clone();
        let stream = device.build_output_stream(
            config,
            move |data: &mut [T], info| {
                if callback.is_none() {
                    callback = next.pop().ok();
                }
                if let Some(renderer) = &mut callback
                    && !state.retired.load(Ordering::Acquire)
                {
                    let t = info.timestamp();
                    renderer.punch.latency = t
                        .playback
                        .saturating_duration_since(t.callback)
                        .min(Duration::from_secs(2));
                    renderer.render(data, channels);
                } else {
                    data.fill(T::EQUILIBRIUM);
                }
                state
                    .frames
                    .store((data.len() / channels) as u32, Ordering::Relaxed);
                state.callbacks.fetch_add(1, Ordering::Release);
            },
            move |error| match error.kind() {
                ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {}
                ErrorKind::Xrun => {
                    errors.xruns.fetch_add(1, Ordering::Relaxed);
                }
                _ => errors.failed.store(true, Ordering::Release),
            },
            Some(Duration::from_millis(500)),
        )?;
        stream.play()?;
        Ok(Self {
            stream: Some(stream),
            handoff,
            health,
            config,
            name,
            backend,
        })
    }

    pub(super) fn attach(mut self, project: Arc<Project>) -> anyhow::Result<Session> {
        let rate = self.config.sample_rate;
        let (remote, callback) = Callback::pair(project, rate);
        ensure!(
            !self.health.failed.load(Ordering::Acquire)
                && self.handoff.push(Box::new(callback)).is_ok(),
            "Output disconnected before it was ready"
        );
        Ok(Session {
            remote,
            failed: self.health.failed.clone(),
            xruns: self.health.xruns.clone(),
            previous_xruns: 0,
            device: Some(self.name.clone()),
            output: Some(self),
            rate,
            heartbeat: Instant::now(),
        })
    }

    pub(super) fn info(&self) -> OutputInfo {
        OutputInfo {
            backend: self.backend,
            channels: self.config.channels,
            sample_rate: self.config.sample_rate,
            frames: self.health.frames.load(Ordering::Relaxed),
            xruns: self.health.xruns.load(Ordering::Relaxed),
        }
    }
}

impl Drop for PreparedOutput {
    fn drop(&mut self) {
        self.health.retired.store(true, Ordering::Release);
        if let Some(stream) = self.stream.take() {
            let _ = thread::Builder::new()
                .name("cadence-close-output".into())
                .spawn(move || drop(stream));
        }
    }
}
