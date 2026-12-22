use anyhow::{Context, Result, ensure};
use cadence_core::{AudioIndex, MAX_SAMPLE_FRAMES, Sample, media_header};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::Path,
    sync::Arc,
};

pub struct MediaWriter {
    file: File,
    rate: u32,
    id: String,
    index: AudioIndex,
    checkpoint: Option<usize>,
    failed: bool,
}

impl MediaWriter {
    pub fn new(dir: &Path, sample_rate: u32) -> Result<Self> {
        let file = tempfile::tempfile_in(dir).context("Cannot create audio workspace")?;
        Self::start(file, sample_rate, None)
    }

    pub fn recording(imports: &Path, sample_rate: u32, name: &str) -> Result<Self> {
        cadence_core::check_name(name)?;
        ensure!(
            !name.contains(['/', '\\', ':']),
            "Use a take name, not a path"
        );
        let file = tempfile::Builder::new()
            .prefix(&format!("{name} - "))
            .suffix(".wav")
            .rand_bytes(12)
            .tempfile_in(imports)?
            .keep()?
            .0;
        let writer = Self::start(file, sample_rate, Some(0))?;
        #[cfg(unix)]
        File::open(imports)?.sync_all()?;
        Ok(writer)
    }

    fn start(mut file: File, rate: u32, checkpoint: Option<usize>) -> Result<Self> {
        ensure!(
            (8000..=192000).contains(&rate),
            "Unsupported audio sample rate"
        );
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes)
            .map_err(|e| anyhow::anyhow!("Could not assign media ID: {e}"))?;
        let id = format!("{:032x}", u128::from_le_bytes(bytes));
        file.write_all(&media_header(rate, 0))?;
        Ok(Self {
            file,
            rate,
            id,
            index: AudioIndex::default(),
            checkpoint,
            failed: false,
        })
    }

    pub fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        ensure!(!self.failed, "Cannot append to a failed recording");
        self.failed = true;
        self.index.add(frames)?;
        #[cfg(target_endian = "little")]
        self.file.write_all(bytemuck::cast_slice(frames))?;
        #[cfg(target_endian = "big")]
        for x in frames.iter().flatten() {
            self.file.write_all(&x.to_le_bytes())?;
        }
        if let Some(last) = self.checkpoint
            && self.index.frames() > 0
            && (last == 0 || self.index.frames() - last >= self.rate as usize)
        {
            self.sync()?;
            self.checkpoint = Some(self.index.frames());
        }
        self.failed = false;
        Ok(())
    }

    fn sync(&mut self) -> Result<()> {
        if self.checkpoint.is_some() {
            self.file.sync_data()?;
        }
        self.file.rewind()?;
        self.file
            .write_all(&media_header(self.rate, self.index.frames()))?;
        self.file.seek(SeekFrom::End(0))?;
        self.file.sync_all()?;
        Ok(())
    }

    pub fn finish(mut self, name: String, embed_budget: usize) -> Result<Arc<Sample>> {
        ensure!(!self.failed, "Cannot publish an incomplete recording");
        let count = self.index.frames();
        ensure!(count > 0, "No audio captured");
        self.sync()?;
        let disk = self.index.finish(self.id, self.file)?;
        let mut sample = Sample {
            name,
            sample_rate: self.rate,
            frames: vec![],
            disk: None,
        };
        if count
            <= embed_budget
                .min(MAX_SAMPLE_FRAMES)
                .min(self.rate as usize * 30)
        {
            sample.frames.resize(count, [0.; 2]);
            disk.read_frames(0, &mut sample.frames)?;
        } else {
            sample.disk = Some(disk);
        }
        Ok(Arc::new(sample))
    }
}
