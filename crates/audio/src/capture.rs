use crate::dsp::{Frame, SILENCE, finite};
use anyhow::{Context, Result, bail, ensure};
use cadence_core::{MAX_SAMPLE_FRAMES, Sample};
use cpal::{
    Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub struct RecordingStatus {
    pub seconds: f64,
    pub peak: Frame,
    pub full: bool,
    pub failed: bool,
    pub dropped_frames: u64,
}

#[derive(Default)]
struct Levels {
    peak: [AtomicU32; 2],
    failed: AtomicBool,
    dropped: AtomicU64,
}

struct Capture {
    ring: Producer<Frame>,
    levels: Arc<Levels>,
    rate: u32,
}

impl Capture {
    fn accept<T: SizedSample>(&mut self, samples: &[T], channels: usize)
    where
        f32: FromSample<T>,
    {
        let available = self.ring.slots();
        if available == 0 {
            return;
        }
        let count = (samples.len() / channels).min(available);
        let mut peak = SILENCE;
        for frame in samples.chunks_exact(channels).take(count) {
            let mut pair = SILENCE;
            for i in 0..2 {
                let raw = frame[i.min(channels - 1)].to_sample::<f32>();
                pair[i] = finite(raw).clamp(-1., 1.);
                peak[i] = peak[i].max(pair[i].abs());
            }
            if self.ring.push(pair).is_err() {
                self.levels.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
        let decay = (-3.5 * count as f32 / self.rate as f32).exp();
        for (meter, value) in self.levels.peak.iter().zip(peak) {
            let before = f32::from_bits(meter.load(Ordering::Relaxed));
            meter.store(value.max(before * decay).to_bits(), Ordering::Relaxed);
        }
    }
}

pub struct Recorder {
    stream: Option<Stream>,
    ring: Consumer<Frame>,
    levels: Arc<Levels>,
    rate: u32,
    limit: usize,
}

impl Recorder {
    pub fn start(max_seconds: u32) -> Result<Self> {
        let recorder = Self::prepare(max_seconds as f64, MAX_SAMPLE_FRAMES)?;
        recorder.begin()?;
        Ok(recorder)
    }

    pub fn prepare(max_seconds: f64, max_frames: usize) -> Result<Self> {
        ensure!(
            max_seconds > 0. && max_seconds.is_finite() && max_frames > 0,
            "Set a positive recording duration"
        );
        let device = cpal::default_host()
            .default_input_device()
            .context("No default audio input")?;
        let supported = device
            .default_input_config()
            .context("Unable to read the default input format")?;
        let config = supported.config();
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
        let limit = ((max_seconds * config.sample_rate as f64) as usize)
            .min(max_frames)
            .min(MAX_SAMPLE_FRAMES);
        ensure!(limit > 0, "No space left for an audio take");
        build(&device, config, limit)
    }

    pub fn begin(&self) -> Result<()> {
        if let Some(stream) = &self.stream {
            stream.play().context("Unable to start recording")?;
        }
        Ok(())
    }

    pub fn limit_seconds(&self) -> f64 {
        self.limit as f64 / self.rate as f64
    }

    fn pair(limit: usize, rate: u32) -> (Self, Capture) {
        let (write, ring) = RingBuffer::new(limit);
        let levels = Arc::new(Levels::default());
        let capture = Capture {
            ring: write,
            levels: levels.clone(),
            rate,
        };
        (
            Self {
                stream: None,
                ring,
                levels,
                rate,
                limit,
            },
            capture,
        )
    }

    fn build<T: SizedSample>(device: &Device, config: StreamConfig, limit: usize) -> Result<Self>
    where
        f32: FromSample<T>,
    {
        let (mut recorder, mut capture) = Self::pair(limit, config.sample_rate);
        let channels = config.channels as usize;
        let levels = recorder.levels.clone();
        let stream = device
            .build_input_stream(
                config,
                move |data: &[T], _| capture.accept(data, channels),
                move |error| match error.kind() {
                    ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {}
                    _ => levels.failed.store(true, Ordering::Release),
                },
                Some(Duration::from_millis(500)),
            )
            .context("Unable to open the audio input")?;
        recorder.stream = Some(stream);
        Ok(recorder)
    }

    pub fn from_fixture(sample: Arc<Sample>) -> Result<Self> {
        ensure!(
            (8_000..=192_000).contains(&sample.sample_rate),
            "Unsupported fixture sample rate"
        );
        ensure!(
            (1..=MAX_SAMPLE_FRAMES).contains(&sample.frames.len()),
            "Invalid fixture length"
        );
        let (recorder, mut capture) = Self::pair(sample.frames.len(), sample.sample_rate);
        std::thread::Builder::new()
            .name("cadence-fixture".into())
            .spawn(move || {
                let start = Instant::now();
                let mut offset = 0;
                while offset < sample.frames.len() && !capture.ring.is_abandoned() {
                    let count =
                        (start.elapsed().as_secs_f64() * sample.sample_rate as f64) as usize;
                    let end = count.min(sample.frames.len());
                    if end > offset {
                        capture.accept(sample.frames[offset..end].as_flattened(), 2);
                        offset = end;
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
            })?;
        Ok(recorder)
    }

    pub fn status(&self) -> RecordingStatus {
        let n = self.ring.slots();
        RecordingStatus {
            seconds: n as f64 / self.rate as f64,
            full: n == self.limit,
            peak: std::array::from_fn(|i| {
                f32::from_bits(self.levels.peak[i].load(Ordering::Relaxed))
            }),
            failed: self.levels.failed.load(Ordering::Acquire),
            dropped_frames: self.levels.dropped.load(Ordering::Relaxed),
        }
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
mod tests {
    use super::*;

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
