use crate::{Project, Sample};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, Metadata},
    io::{Read, Seek, Write},
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

mod demand;
pub use demand::*;

pub const WAV_FRAMES: usize = (u32::MAX as usize - 44) / 8;
const MAX_BINS: usize = 32_768;
type Frame = [f32; 2];

#[derive(Clone, Copy, Default)]
pub struct Peaks {
    pub lo: Frame,
    pub hi: Frame,
}

impl Peaks {
    fn add(&mut self, [a, b]: Frame) {
        self.lo[0] = self.lo[0].min(a);
        self.lo[1] = self.lo[1].min(b);
        self.hi[0] = self.hi[0].max(a);
        self.hi[1] = self.hi[1].max(b);
    }

    pub fn height(self) -> f32 {
        self.hi[0].max(self.hi[1]).max(-self.lo[0]).max(-self.lo[1])
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Bin([i16; 4]);

impl Bin {
    fn from_peak(p: Peaks) -> Self {
        Self([p.lo[0], p.lo[1], p.hi[0], p.hi[1]].map(|v| (v * 8191.).round() as i16))
    }

    fn peaks(self) -> Peaks {
        let [a, b, c, d] = self.0.map(|i| i as f32 / 8191.);
        Peaks {
            lo: [a, b],
            hi: [c, d],
        }
    }

    fn merge(&mut self, b: Self) {
        self.0[0] = self.0[0].min(b.0[0]);
        self.0[1] = self.0[1].min(b.0[1]);
        self.0[2] = self.0[2].max(b.0[2]);
        self.0[3] = self.0[3].max(b.0[3]);
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
struct Stamp {
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    fn read(meta: Metadata) -> Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        ensure!(meta.is_file(), "Not a regular media file");
        Ok(Self {
            modified: meta.modified()?,
            len: meta.len(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        })
    }
}

#[derive(Debug)]
struct Source {
    file: File,
    stamp: Stamp,
    copies: Mutex<Vec<Stamp>>,
    token: u64,
    width: usize,
    bins: Vec<Bin>,
    coarse: Vec<Bin>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskAudio {
    id: String,
    frames: usize,
    crc32: u32,
    #[serde(skip)]
    source: Option<Arc<Source>>,
}

impl PartialEq for DiskAudio {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.frames == other.frames
            && self.crc32 == other.crc32
            && self.online() == other.online()
    }
}

impl Sample {
    pub fn read_frames(&self, start: usize, dst: &mut [Frame]) -> Result<()> {
        if let Some(disk) = &self.disk {
            return disk.read_frames(start, dst);
        }
        dst.copy_from_slice(
            self.frames
                .get(start..start.saturating_add(dst.len()))
                .context("Read outside recording")?,
        );
        Ok(())
    }

    pub fn frame_count(&self) -> usize {
        self.disk
            .as_ref()
            .map_or(self.frames.len(), |disk| disk.frames)
    }

    pub fn peaks(&self, range: Range<usize>) -> Peaks {
        if let Some(disk) = &self.disk {
            return disk.peaks(range);
        }
        let mut peak = Peaks::default();
        for frame in self.frames.get(range).unwrap_or_default() {
            peak.add(*frame);
        }
        peak
    }

    pub fn missing(&self) -> bool {
        self.disk.as_ref().is_some_and(|d| !d.online())
    }

    pub(crate) fn validate_storage(&self) -> Result<()> {
        if let Some(disk) = &self.disk {
            ensure!(
                self.frames.is_empty(),
                "Audio cannot be both embedded and linked"
            );
            disk.validate()?;
        } else {
            ensure!(!self.frames.is_empty(), "Empty sample");
        }
        Ok(())
    }
}

impl Project {
    pub fn sources(&self) -> impl Iterator<Item = &Arc<Sample>> {
        self.media
            .iter()
            .map(|m| &m.sample)
            .chain(self.tracks.iter().filter_map(|t| t.patch.sample.as_ref()))
    }

    pub fn require_audio(&self) -> Result<()> {
        if let Some(sample) = self.sources().find(|s| s.missing()) {
            anyhow::bail!(
                "Missing audio: {} · Drop the original audio or collected WAV to relink, then Save As",
                sample.name
            )
        }
        Ok(())
    }
}

pub fn media_header(rate: u32, frames: usize) -> [u8; 44] {
    let mut header = *b"RIFF....WAVEfmt \x10\0\0\0\x03\0\x02\0........\x08\0\x20\0data....";
    let size = (frames * 8) as u32;
    header[4..8].copy_from_slice(&(36 + size).to_le_bytes());
    header[24..28].copy_from_slice(&rate.to_le_bytes());
    header[28..32].copy_from_slice(&(rate * 8).to_le_bytes());
    header[40..44].copy_from_slice(&size.to_le_bytes());
    header
}

pub struct AudioIndex {
    bins: Vec<Bin>,
    peak: Peaks,
    width: usize,
    frames: usize,
    crc: crc32fast::Hasher,
}

impl Default for AudioIndex {
    fn default() -> Self {
        Self {
            bins: Vec::new(),
            peak: Peaks::default(),
            width: 256,
            frames: 0,
            crc: crc32fast::Hasher::new(),
        }
    }
}

impl AudioIndex {
    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn add(&mut self, mut data: &[Frame]) -> Result<()> {
        ensure!(
            data.len() <= WAV_FRAMES - self.frames,
            "Exceeds the stereo floating-point WAV limit (4 GiB)"
        );
        ensure!(
            data.iter().all(|f| f[0].abs() <= 4. && f[1].abs() <= 4.),
            "Invalid sample data"
        );
        #[cfg(target_endian = "little")]
        self.crc.update(bytemuck::cast_slice(data));
        while !data.is_empty() {
            let n = (self.width - self.frames % self.width).min(data.len());
            for &frame in &data[..n] {
                self.peak.add(frame);
                #[cfg(target_endian = "big")]
                for f in frame {
                    self.crc.update(&f.to_le_bytes());
                }
            }
            self.frames += n;
            if self.frames.is_multiple_of(self.width) {
                self.bins
                    .push(Bin::from_peak(std::mem::take(&mut self.peak)));
                if self.bins.len() == MAX_BINS {
                    for i in 0..MAX_BINS / 2 {
                        let mut bin = self.bins[2 * i];
                        bin.merge(self.bins[2 * i + 1]);
                        self.bins[i] = bin;
                    }
                    self.bins.truncate(MAX_BINS / 2);
                    self.width *= 2;
                }
            }
            data = &data[n..];
        }
        Ok(())
    }

    pub fn finish(mut self, id: String, file: File) -> Result<DiskAudio> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if !self.frames.is_multiple_of(self.width) {
            self.bins.push(Bin::from_peak(self.peak));
        }
        let coarse = self
            .bins
            .chunks(64)
            .map(|group| {
                let mut merged = Bin::default();
                for &b in group {
                    merged.merge(b);
                }
                merged
            })
            .collect();
        let stamp = Stamp::read(file.metadata()?)?;
        ensure!(
            stamp.len == 44 + self.frames as u64 * 8,
            "Incomplete media file"
        );
        let disk = DiskAudio {
            id,
            frames: self.frames,
            crc32: self.crc.finalize(),
            source: Some(Arc::new(Source {
                file,
                stamp,
                copies: Mutex::default(),
                token: NEXT.fetch_add(1, Ordering::Relaxed),
                bins: self.bins,
                coarse,
                width: self.width,
            })),
        };
        disk.validate()?;
        Ok(disk)
    }
}

impl DiskAudio {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.id.len() == 32
                && self
                    .id
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
            "Invalid media ID"
        );
        ensure!(
            (1..=WAV_FRAMES).contains(&self.frames),
            "Invalid media length"
        );
        Ok(())
    }

    pub fn filename(&self) -> String {
        format!("{}.wav", self.id)
    }
    pub fn bytes(&self) -> u64 {
        44 + self.frames as u64 * 8
    }
    pub fn token(&self) -> Option<u64> {
        self.source.as_ref().map(|s| s.token)
    }
    pub fn online(&self) -> bool {
        self.source.is_some()
    }

    fn source(&self) -> Result<&Source> {
        self.source.as_deref().context("Audio file is offline")
    }

    pub fn relink(&mut self, other: &Self) -> Result<()> {
        ensure!(
            self.frames == other.frames && self.crc32 == other.crc32 && other.online(),
            "Audio does not match this recording"
        );
        self.source = other.source.clone();
        Ok(())
    }

    pub fn attach(&mut self, mut file: File, rate: u32) -> Result<()> {
        self.validate()?;
        let before = Stamp::read(file.metadata()?)?;
        ensure!(before.len == self.bytes(), "Audio file length changed");
        file.rewind()?;
        let mut header = [0; 44];
        file.read_exact(&mut header)?;
        ensure!(
            header == media_header(rate, self.frames),
            "Invalid media header"
        );
        let mut index = AudioIndex::default();
        let mut buf = vec![[0.; 2]; 16_384];
        while index.frames < self.frames {
            let n = buf.len().min(self.frames - index.frames);
            file.read_exact(bytemuck::cast_slice_mut(&mut buf[..n]))?;
            native(&mut buf[..n]);
            index.add(&buf[..n])?;
        }
        let checked = index.finish(self.id.clone(), file)?;
        ensure!(
            checked.source()?.stamp == before,
            "Media changed while opening"
        );
        self.relink(&checked)
    }

    pub fn verified_copy(&self, file: &File) -> Result<bool> {
        let source = self.source()?;
        let stamp = Stamp::read(file.metadata()?)?;
        Ok(cfg!(unix) && (stamp == source.stamp || source.copies.lock().unwrap().contains(&stamp)))
    }

    pub fn remember_copy(&self, file: &File) -> Result<()> {
        let stamp = Stamp::read(file.metadata()?)?;
        let mut copies = self.source()?.copies.lock().unwrap();
        if copies.len() >= 8 {
            copies.remove(0);
        }
        copies.push(stamp);
        Ok(())
    }

    pub fn copy_to(&self, out: &mut File) -> Result<()> {
        let source = self.source()?;
        source.check()?;
        let mut bytes = vec![0; 256 * 1024];
        let mut offset = 0;
        let mut crc = crc32fast::Hasher::new();
        while offset < self.bytes() {
            let n = (self.bytes() - offset).min(bytes.len() as u64) as usize;
            source.read_at(&mut bytes[..n], offset)?;
            crc.update(&bytes[if offset == 0 { 44 } else { 0 }..n]);
            out.write_all(&bytes[..n])?;
            offset += n as u64;
        }
        ensure!(
            crc.finalize() == self.crc32,
            "Audio changed during collection"
        );
        source.check()
    }

    pub fn read_frames(&self, start: usize, frames: &mut [Frame]) -> Result<()> {
        let source = self.source()?;
        ensure!(
            start <= self.frames && frames.len() <= self.frames - start,
            "Read outside recording"
        );
        source.check()?;
        source.read_at(bytemuck::cast_slice_mut(frames), 44 + start as u64 * 8)?;
        native(frames);
        ensure!(
            frames.iter().all(|f| f[0].abs() <= 4. && f[1].abs() <= 4.),
            "Invalid sample amplitude"
        );
        Ok(())
    }

    fn peaks(&self, range: Range<usize>) -> Peaks {
        let Some(s) = &self.source else {
            return Peaks::default();
        };
        let mut i = range.start / s.width;
        let end = range.end.min(self.frames).div_ceil(s.width);
        let mut result = Bin::default();
        while i < end {
            if i.is_multiple_of(64) && i + 64 <= end {
                result.merge(s.coarse[i / 64]);
                i += 64;
            } else {
                result.merge(s.bins[i]);
                i += 1;
            }
        }
        result.peaks()
    }
}

fn native(_frames: &mut [Frame]) {
    #[cfg(target_endian = "big")]
    for x in _frames.iter_mut().flatten() {
        *x = f32::from_bits(x.to_bits().swap_bytes());
    }
}

impl Source {
    fn check(&self) -> Result<()> {
        let now = Stamp::read(self.file.metadata()?)?;
        ensure!(
            now.len == self.stamp.len && now.modified == self.stamp.modified,
            "Audio changed on disk. Reopen and relink the original audio or collected WAV"
        );
        Ok(())
    }

    #[cfg(unix)]
    fn read_at(&self, data: &mut [u8], offset: u64) -> Result<()> {
        use std::os::unix::fs::FileExt;
        Ok(self.file.read_exact_at(data, offset)?)
    }

    #[cfg(windows)]
    fn read_at(&self, mut data: &mut [u8], mut offset: u64) -> Result<()> {
        use std::os::windows::fs::FileExt;
        while !data.is_empty() {
            let n = self.file.seek_read(data, offset)?;
            ensure!(n > 0, "Incomplete audio");
            data = &mut data[n..];
            offset += n as u64;
        }
        Ok(())
    }
}
