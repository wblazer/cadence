use super::{Bounce, File, MixGraph, estimate_bytes, zip::OFFSET_LIMIT};
use anyhow::{Result, ensure};
use std::path::Path;

#[cfg(unix)]
use rustix::{fs, process};

#[derive(Clone, Copy, Debug)]
pub struct StemPlan {
    pub outputs: usize,
    pub upper_bytes: u64,
    pub available_bytes: Option<u64>,
    pub file_limit_bytes: Option<u64>,
    pub wave_bytes: u64,
    pub render_seconds: f64,
}

#[cfg(unix)]
fn available(stats: fs::StatVfs) -> u64 {
    if stats.f_flag.contains(fs::StatVfsMountFlags::RDONLY) {
        0
    } else {
        stats.f_bavail.saturating_mul(stats.f_frsize)
    }
}

fn folder_space(_dir: &Path) -> Option<u64> {
    #[cfg(unix)]
    for parent in _dir.ancestors() {
        match fs::statvfs(parent) {
            Ok(stats) => return Some(available(stats)),
            Err(rustix::io::Errno::NOENT) => continue,
            Err(_) => break,
        }
    }
    None
}

#[cfg(unix)]
pub(super) fn file_space(file: &File) -> Result<u64> {
    Ok(available(fs::fstatvfs(file)?))
}

impl Bounce<'_> {
    pub fn stem_plan(self, dir: &Path) -> Result<StemPlan> {
        let graph = self.project.mix_graph()?;
        Ok(StemPlan::new(self, &graph, folder_space(dir)))
    }
}

impl StemPlan {
    fn new(bounce: Bounce<'_>, graph: &MixGraph, available_bytes: Option<u64>) -> Self {
        let (upper_bytes, outputs) = estimate_bytes(bounce.project, graph, bounce.frames());
        #[cfg(unix)]
        let file_limit_bytes = process::getrlimit(process::Resource::Fsize).current;
        #[cfg(not(unix))]
        let file_limit_bytes = None;
        Self {
            outputs,
            upper_bytes,
            available_bytes,
            file_limit_bytes,
            wave_bytes: bounce.frames().saturating_mul(8).saturating_add(68),
            render_seconds: (bounce.start_frame() + bounce.frames()) as f64 / bounce.rate as f64,
        }
    }

    pub(super) fn for_file(bounce: Bounce<'_>, graph: &MixGraph, _file: &File) -> Result<Self> {
        #[cfg(unix)]
        let space = Some(file_space(_file)?);
        #[cfg(not(unix))]
        let space = None;
        Ok(Self::new(bounce, graph, space))
    }

    pub fn fits_wav(self) -> bool {
        self.wave_bytes < OFFSET_LIMIT
    }

    pub fn needs_budget(self) -> bool {
        self.upper_bytes >= OFFSET_LIMIT
    }

    pub fn fits_zip32(self) -> bool {
        !self.needs_budget() && self.outputs + 5 < u16::MAX as usize
    }

    pub fn write_seconds(self) -> u64 {
        self.upper_bytes.div_ceil(100 << 20)
    }

    pub fn size_label(self) -> String {
        if self.upper_bytes < 1 << 30 {
            format!("{} MiB", self.upper_bytes.div_ceil(1 << 20))
        } else {
            let hundredths = (self.upper_bytes as u128 * 100).div_ceil(1 << 30);
            format!("{}.{:02} GiB", hundredths / 100, hundredths % 100)
        }
    }

    pub fn check(self) -> Result<()> {
        ensure!(
            self.fits_wav(),
            "One float WAV would reach 4 GiB. Shorten the range or lower the rate."
        );
        let limit = self
            .file_limit_bytes
            .unwrap_or(u64::MAX)
            .min(i64::MAX as u64);
        ensure!(
            self.upper_bytes <= limit,
            "File size limit {} MiB. Need up to {}. Shorten the range.",
            limit >> 20,
            self.size_label()
        );
        if let Some(space) = self.available_bytes {
            ensure!(
                self.upper_bytes <= space,
                "Only {} MiB free. Need up to {}. Shorten the range.",
                space >> 20,
                self.size_label()
            );
        } else {
            ensure!(
                !self.needs_budget(),
                "Could not check free space for a large stem export."
            );
        }
        Ok(())
    }

    pub fn check_budget(self, max_zip_bytes: Option<u64>) -> Result<()> {
        if let Some(limit) = max_zip_bytes {
            ensure!(
                self.upper_bytes <= limit,
                "Stems need up to {} ({} bytes), above max_zip_bytes={limit}. Preview again.",
                self.size_label(),
                self.upper_bytes
            );
        } else {
            ensure!(
                !self.needs_budget(),
                "Stems may reach 4 GiB: up to {} ({} bytes), {:.0}s at 1× and {}s writing at 100 MiB/s. Preview first, then pass the approved max_zip_bytes.",
                self.size_label(),
                self.upper_bytes,
                self.render_seconds,
                self.write_seconds()
            );
        }
        self.check()
    }
}
