use crate::{
    devices::{self, Input, Profile},
    dsp::{Frame, SILENCE, finite},
};
use anyhow::{Context, Result, bail, ensure};
use cadence_core::{MAX_SAMPLE_FRAMES, Sample, WAV_FRAMES};
use cpal::{
    Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub struct RecordingStatus {
    pub started: Option<Instant>,
    pub seconds: f64,
    pub peak: Frame,
    pub full: bool,
    pub failed: bool,
    pub dropped_frames: u64,
    pub channels: u16,
    pub sample_rate: u32,
    pub block_frames: u32,
}

#[derive(Default)]
struct Levels {
    started: std::sync::OnceLock<Instant>,
    captured: AtomicU64,
    stop: AtomicBool,
    peak: [AtomicU32; 2],
    failed: AtomicBool,
    dropped: AtomicU64,
    block: AtomicU32,
}

struct Capture {
    ring: Producer<Frame>,
    levels: Arc<Levels>,
    rate: u32,
    remaining: usize,
    indices: [usize; 2],
    meter_only: bool,
}

impl Capture {
    fn accept<T: SizedSample>(&mut self, samples: &[T], channels: usize)
    where
        f32: FromSample<T>,
    {
        if self.remaining == 0
            || self.levels.failed.load(Ordering::Relaxed)
            || self.levels.stop.load(Ordering::Acquire)
        {
            return;
        }
        self.levels
            .block
            .store((samples.len() / channels) as u32, Ordering::Relaxed);
        let wanted = (samples.len() / channels).min(self.remaining);
        let count = if self.meter_only {
            wanted
        } else {
            wanted.min(self.ring.slots())
        };
        let mut peak = SILENCE;
        for frame in samples.chunks_exact(channels).take(count) {
            let mut pair = SILENCE;
            for i in 0..2 {
                let raw = frame[self.indices[i].min(channels - 1)].to_sample::<f32>();
                pair[i] = finite(raw).clamp(-1., 1.);
                peak[i] = peak[i].max(pair[i].abs());
            }
            if !self.meter_only && self.ring.push(pair).is_err() {
                self.levels.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
        let decay = (-3.5 * count as f32 / self.rate as f32).exp();
        for (meter, value) in self.levels.peak.iter().zip(peak) {
            let before = f32::from_bits(meter.load(Ordering::Relaxed));
            meter.store(value.max(before * decay).to_bits(), Ordering::Relaxed);
        }
        self.remaining -= count;
        self.levels
            .captured
            .fetch_add(count as u64, Ordering::Release);
        if count < wanted {
            self.levels
                .dropped
                .fetch_add((wanted - count) as u64, Ordering::Relaxed);
            self.levels.failed.store(true, Ordering::Release);
        }
    }
}

pub struct Recorder {
    stream: Option<Stream>,
    fixture: Option<std::thread::JoinHandle<()>>,
    ring: Consumer<Frame>,
    levels: Arc<Levels>,
    rate: u32,
    limit: usize,
    channels: u16,
    progress: Cell<Option<(usize, Instant)>>,
}

#[derive(Clone, Copy)]
enum Mode {
    Memory,
    Stream,
    Meter,
}

impl Recorder {
    pub fn start(max_seconds: u32) -> Result<Self> {
        let recorder = Self::prepare(max_seconds as f64, MAX_SAMPLE_FRAMES)?;
        recorder.begin()?;
        Ok(recorder)
    }

    pub fn prepare(max_seconds: f64, max_frames: usize) -> Result<Self> {
        Self::configure(
            max_seconds,
            max_frames.min(MAX_SAMPLE_FRAMES),
            Mode::Memory,
            &Input::default(),
            None,
        )
    }

    pub fn prepare_stream(max_seconds: f64, max_frames: usize) -> Result<Self> {
        Self::configure(
            max_seconds,
            max_frames.min(WAV_FRAMES),
            Mode::Stream,
            &Input::default(),
            None,
        )
    }

    pub fn prepare_input(
        max_seconds: f64,
        max_frames: usize,
        input: &Input,
        profile: Profile,
    ) -> Result<Self> {
        Self::configure(
            max_seconds,
            max_frames.min(WAV_FRAMES),
            Mode::Stream,
            input,
            Some(profile),
        )
    }

    pub fn meter(input: &Input, profile: Profile) -> Result<Self> {
        Self::configure(8., WAV_FRAMES, Mode::Meter, input, Some(profile))
    }

    fn configure(
        max_seconds: f64,
        max_frames: usize,
        mode: Mode,
        input: &Input,
        profile: Option<Profile>,
    ) -> Result<Self> {
        ensure!(
            max_seconds > 0. && max_seconds.is_finite() && max_frames > 0,
            "Set a positive recording duration"
        );
        let required = input.channels.required()?;
        let device = devices::resolve(input.port.as_ref(), true)?;
        let mut supported = device
            .default_input_config()
            .context("Unable to read the input format")?;
        if supported.channels() < required {
            supported = devices::choose_format(device.supported_input_configs()?, required, None)
                .with_context(|| {
                format!(
                    "{} unavailable. Choose Auto or a lower channel.",
                    input.channels.label()
                )
            })?;
        }
        let config = supported.config();
        let indices = input.channels.indices(config.channels)?;
        ensure!(
            (8000..=192000).contains(&config.sample_rate) && config.channels > 0,
            "Unsupported input format"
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
            format => bail!("Unsupported input format: {format:?}"),
        };
        let limit = ((max_seconds * config.sample_rate as f64) as usize).min(max_frames);
        ensure!(limit > 0, "No space left for an audio take");
        let open = |config| build(&device, config, limit, mode, indices);
        match profile {
            Some(profile) => devices::open(&supported, profile, open),
            None => open(config),
        }
        .context("Unable to open the audio input")
    }

    pub fn begin(&self) -> Result<()> {
        if let Some(stream) = &self.stream {
            stream.play().context("Unable to start recording")?;
            self.progress.set(Some((0, Instant::now())));
        }
        Ok(())
    }

    pub fn limit_seconds(&self) -> f64 {
        self.limit as f64 / self.rate as f64
    }

    fn pair(limit: usize, rate: u32) -> (Self, Capture) {
        Self::buffered(limit, rate, false)
    }

    fn buffered(limit: usize, rate: u32, stream: bool) -> (Self, Capture) {
        let (write, ring) = RingBuffer::new(if stream {
            limit.min(rate as usize * 3)
        } else {
            limit
        });
        let levels = Arc::new(Levels::default());
        let capture = Capture {
            ring: write,
            levels: levels.clone(),
            rate,
            remaining: limit,
            indices: [0, 1],
            meter_only: false,
        };
        (
            Self {
                stream: None,
                fixture: None,
                ring,
                levels,
                rate,
                limit,
                channels: 2,
                progress: Cell::default(),
            },
            capture,
        )
    }

    fn build<T: SizedSample>(
        device: &Device,
        config: StreamConfig,
        limit: usize,
        mode: Mode,
        indices: [usize; 2],
    ) -> Result<Self, cpal::Error>
    where
        f32: FromSample<T>,
    {
        let capacity = if matches!(mode, Mode::Meter) {
            1
        } else {
            limit
        };
        let (mut recorder, mut capture) =
            Self::buffered(capacity, config.sample_rate, matches!(mode, Mode::Stream));
        recorder.limit = limit;
        recorder.channels = config.channels;
        capture.remaining = limit;
        capture.meter_only = matches!(mode, Mode::Meter);
        capture.indices = indices;
        let channels = config.channels as usize;
        let levels = recorder.levels.clone();
        let stream = device.build_input_stream(
            config,
            move |data: &[T], info| {
                if !data.is_empty() && capture.levels.started.get().is_none() {
                    let t = info.timestamp();
                    let lag = t
                        .callback
                        .saturating_duration_since(t.capture)
                        .min(Duration::from_secs(2));
                    let _ = capture.levels.started.set(Instant::now() - lag);
                }
                capture.accept(data, channels)
            },
            move |error| match error.kind() {
                ErrorKind::RealtimeDenied => {}
                _ => levels.failed.store(true, Ordering::Release),
            },
            Some(Duration::from_millis(500)),
        )?;
        recorder.stream = Some(stream);
        Ok(recorder)
    }

    pub fn from_fixture(sample: Arc<Sample>) -> Result<Self> {
        ensure!(
            (8_000..=192_000).contains(&sample.sample_rate),
            "Unsupported fixture sample rate"
        );
        ensure!(
            (1..=WAV_FRAMES).contains(&sample.frame_count()) && !sample.missing(),
            "Invalid fixture length"
        );
        let (mut recorder, mut capture) = if sample.disk.is_some() {
            Self::buffered(sample.frame_count(), sample.sample_rate, true)
        } else {
            ensure!(
                sample.frames.len() <= MAX_SAMPLE_FRAMES,
                "Invalid embedded fixture length"
            );
            Self::pair(sample.frames.len(), sample.sample_rate)
        };
        recorder.fixture = Some(
            std::thread::Builder::new()
                .name("cadence-fixture".into())
                .spawn(move || {
                    let start = Instant::now();
                    let _ = capture.levels.started.set(start);
                    let mut offset = 0;
                    let mut block = vec![[0.; 2]; 8192];
                    while offset < sample.frame_count()
                        && !capture.ring.is_abandoned()
                        && !capture.levels.stop.load(Ordering::Acquire)
                    {
                        let count =
                            (start.elapsed().as_secs_f64() * sample.sample_rate as f64) as usize;
                        let end = count.min(sample.frame_count()).min(offset + block.len());
                        if end > offset {
                            let part = &mut block[..end - offset];
                            if sample.read_frames(offset, part).is_err() {
                                capture.levels.failed.store(true, Ordering::Release);
                                break;
                            }
                            capture.accept(part.as_flattened(), 2);
                            offset = end;
                        }
                        std::thread::sleep(Duration::from_millis(3));
                    }
                })?,
        );
        Ok(recorder)
    }

    pub fn status(&self) -> RecordingStatus {
        let n = self.levels.captured.load(Ordering::Acquire) as usize;
        if let Some((last, when)) = self.progress.get() {
            if n != last {
                self.progress.set(Some((n, Instant::now())));
            } else if n < self.limit && when.elapsed() > Duration::from_millis(1500) {
                self.levels.failed.store(true, Ordering::Release);
            }
        }
        RecordingStatus {
            started: self.levels.started.get().copied(),
            seconds: n as f64 / self.rate as f64,
            full: n == self.limit,
            peak: std::array::from_fn(|i| {
                f32::from_bits(self.levels.peak[i].load(Ordering::Relaxed))
            }),
            failed: self.levels.failed.load(Ordering::Acquire),
            dropped_frames: self.levels.dropped.load(Ordering::Relaxed),
            channels: self.channels,
            sample_rate: self.rate,
            block_frames: self.levels.block.load(Ordering::Relaxed),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    pub fn drain(&mut self, writer: &mut crate::MediaWriter) -> Result<()> {
        let n = self.ring.slots();
        if n == 0 {
            return Ok(());
        }
        let chunk = self
            .ring
            .read_chunk(n)
            .map_err(|_| anyhow::anyhow!("Input queue changed"))?;
        let (a, b) = chunk.as_slices();
        writer.write(a)?;
        if !b.is_empty() {
            writer.write(b)?;
        }
        chunk.commit_all();
        Ok(())
    }

    pub fn stop_into(mut self, writer: &mut crate::MediaWriter) -> Result<RecordingStatus> {
        self.levels.stop.store(true, Ordering::Release);
        if let Some(fixture) = self.fixture.take() {
            fixture
                .join()
                .map_err(|_| anyhow::anyhow!("Fixture worker stopped"))?;
        }
        drop(self.stream.take());
        self.drain(writer)?;
        Ok(self.status())
    }

    pub fn finish(mut self, name: String) -> Result<Arc<Sample>> {
        drop(self.stream.take());
        let n = self.ring.slots();
        ensure!(n > 0, "No audio captured");
        let mut frames = Vec::with_capacity(n);
        for _ in 0..n {
            if let Ok(frame) = self.ring.pop() {
                frames.push(frame);
            }
        }
        Ok(Arc::new(Sample {
            disk: None,
            name,
            sample_rate: self.rate,
            frames,
        }))
    }
}

#[cfg(test)]
mod long_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_channels_drive_both_wav_and_meters_without_allocating() {
        let data = [0.99, -0.25, 0.125, -0.75, 0.9, 0.5, -0.6, 0.1];
        for (channels, expected) in [
            (devices::Channels::Mono(2), [[-0.25; 2], [0.5; 2]]),
            (devices::Channels::Stereo(3), [[0.125, -0.75], [-0.6, 0.1]]),
        ] {
            let (recorder, mut capture) = Recorder::pair(2, 48_000);
            capture.indices = channels.indices(4).unwrap();
            let stats = allocation_counter::measure(|| capture.accept(&data, 4));
            assert_eq!(stats.count_total, 0);
            let status = recorder.status();
            assert_eq!(status.block_frames, 2);
            assert!(status.full && !status.failed);
            assert_eq!(
                status.peak,
                std::array::from_fn(|i| f32::abs(expected[0][i]).max(expected[1][i].abs()))
            );
            assert_eq!(recorder.finish("take".into()).unwrap().frames, expected);
        }
    }

    #[test]
    fn check_has_a_hard_stop_and_never_queues_pcm() {
        let (recorder, mut capture) = Recorder::pair(2, 48_000);
        capture.meter_only = true;
        capture.accept(&[0.5, 0.25, 0., 0., 1., 1.], 2);
        capture.accept(&[1., 1.], 2);
        assert!(recorder.status().full);
        assert_eq!(recorder.status().peak, [0.5, 0.25]);
        assert_eq!(recorder.ring.slots(), 0);
        assert!(recorder.finish("meter".into()).is_err());
    }

    #[test]
    fn stalled_input_finishes_the_contiguous_partial_take() {
        let (recorder, mut capture) = Recorder::pair(2, 48_000);
        capture.accept(&[0.2, 0.8], 2);
        recorder
            .progress
            .set(Some((1, Instant::now() - Duration::from_secs(2))));
        assert!(recorder.status().failed);
        capture.accept(&[0.7, 0.1], 2);
        assert_eq!(recorder.finish("take".into()).unwrap().frames, [[0.2, 0.8]]);
    }

    #[test]
    fn mono_capture_is_bounded_and_allocation_free_and_recovers_partial_takes() {
        let (recorder, mut capture) = Recorder::pair(4, 48_000);
        let stats = allocation_counter::measure(|| {
            capture.accept(&[i16::MAX, i16::MIN, 0], 1);
            capture.accept(&[f32::NAN, 0.7], 1);
            capture.accept(&[0.1, 0.2], 2);
        });
        assert_eq!(stats.count_total, 0);
        assert_eq!(stats.count_current, 0);
        assert!(recorder.status().full);
        capture.levels.failed.store(true, Ordering::Release);
        assert!(recorder.status().failed);
        let sample = recorder.finish("test".into()).unwrap();
        assert_eq!(sample.frames.len(), 4);
        assert!(sample.frames[0][0] > 0.99);
        assert_eq!(sample.frames[1], [-1.; 2]);
        assert_eq!(sample.frames[3], SILENCE);
    }

    #[test]
    fn fixture_preserves_stereo_without_input_hardware() {
        let sample = Arc::new(Sample {
            disk: None,
            name: "virtual".into(),
            sample_rate: 44100,
            frames: vec![[0.2, -0.7]; 2205],
        });
        let recorder = Recorder::from_fixture(sample.clone()).unwrap();
        let start = Instant::now();
        while !recorder.status().full {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(4));
        }
        let status = recorder.status();
        assert_eq!(status.seconds, 0.05);
        assert_eq!(status.peak, [0.2, 0.7]);
        assert!(!status.failed);
        assert_eq!(status.dropped_frames, 0);
        assert_eq!(recorder.finish("virtual".into()).unwrap(), sample);
    }
}
