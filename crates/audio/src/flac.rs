use crate::Bounce;
use anyhow::{Context as _, Result, anyhow, ensure};
use cadence_core::Project;
use flacenc::{
    bitsink::ByteSink,
    component::{BitRepr, Stream},
    config::Encoder,
    encode_fixed_size_frame,
    error::Verify,
    source::{Context, Fill, FrameBuf},
};
use std::io::{Seek, SeekFrom, Write};

pub fn export_flac(project: &Project, file: &mut (impl Write + Seek), rate: u32) -> Result<()> {
    Bounce::song(project, rate)?.flac(file)
}

impl Bounce<'_> {
    pub fn flac(self, file: &mut (impl Write + Seek)) -> Result<()> {
        self.project.validate()?;
        self.project.require_audio()?;
        ensure!(
            self.rate <= 96000,
            "Use 8–96 kHz for FLAC, or WAV for higher sample rates"
        );
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| encode(self, file)))
            .map_err(|_| anyhow!("FLAC encoder stopped · Choose WAV for this mix"))?
    }
}

fn encode(bounce: Bounce<'_>, file: &mut (impl Write + Seek)) -> Result<()> {
    let rate = bounce.rate;
    let mut config = Encoder::default();
    config.block_size = 4096;
    let size = config.block_size;
    let config = config.into_verified().map_err(|(_, e)| anyhow!("{e}"))?;
    let mut header = Stream::new(rate as usize, 2, 24).map_err(|e| anyhow!("{e}"))?;
    file.seek(SeekFrom::Start((header.count_bits() / 8) as u64))?;
    let mut inputs = (
        FrameBuf::with_size(2, size).map_err(|e| anyhow!("{e}"))?,
        Context::new(24, 2),
    );
    let mut bytes = ByteSink::new();
    let mut pcm = Vec::with_capacity(size * 2);
    let mut flush = |pcm: &mut Vec<i32>| -> Result<()> {
        inputs.fill_interleaved(pcm).map_err(|e| anyhow!("{e}"))?;
        let index = inputs
            .1
            .current_frame_number()
            .context("Empty FLAC block")?;
        let frame = encode_fixed_size_frame(&config, &inputs.0, index, header.stream_info())
            .map_err(|e| anyhow!("{e}"))?;
        bytes.clear();
        frame.write(&mut bytes).map_err(|e| anyhow!("{e}"))?;
        file.write_all(bytes.as_slice())?;
        header.stream_info_mut().update_frame_info(&frame);
        pcm.clear();
        Ok(())
    };
    bounce.render_mix(|pair| {
        pcm.extend(pair);
        if pcm.len() == size * 2 {
            flush(&mut pcm)?;
        }
        Ok(())
    })?;
    if !pcm.is_empty() {
        flush(&mut pcm)?;
    }
    let info = header.stream_info_mut();
    info.set_block_sizes(size, size)
        .map_err(|e| anyhow!("{e}"))?;
    info.set_md5_digest(&inputs.1.md5_digest());
    bytes.clear();
    header.write(&mut bytes).map_err(|e| anyhow!("{e}"))?;
    file.rewind()?;
    file.write_all(bytes.as_slice())?;
    file.seek(SeekFrom::End(0))?;
    Ok(())
}
