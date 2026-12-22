mod library;
pub use library::*;

use anyhow::Result;
use cadence_core::Plugin;

pub const BLOCK: usize = 256;
pub type Frames = [[f32; 2]; BLOCK];
pub const EVENTS: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Note {
    pub time: u16,
    pub pitch: u8,
    pub velocity: f32,
    pub id: i32,
}

#[derive(Clone, Copy)]
pub struct Block {
    pub frames: Frames,
    pub beat: f64,
    pub seconds: f64,
    pub bpm: f64,
    pub playing: bool,
    pub motion: f32,
    pub reset: bool,
    pub count: usize,
    pub notes: [Note; EVENTS],
}

impl Default for Block {
    fn default() -> Self {
        Self {
            frames: [[0.; 2]; BLOCK],
            beat: 0.,
            seconds: 0.,
            bpm: 120.,
            playing: false,
            motion: 0.,
            reset: false,
            count: 0,
            notes: [Note::default(); EVENTS],
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use linux::probe;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use linux::{Worker, worker_main};

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
mod unsupported {
    use super::*;

    pub struct Worker;
    pub fn worker_main() -> Result<()> {
        anyhow::bail!("Hosting native plug-ins requires x86-64 Linux")
    }
    pub fn probe(_: &Candidate) -> Result<Vec<Descriptor>> {
        anyhow::bail!("Hosting native plug-ins requires x86-64 Linux")
    }
    impl Worker {
        pub fn open(_: &[Plugin], _: u32, _: usize) -> Result<Self> {
            anyhow::bail!("Hosting native plug-ins requires x86-64 Linux")
        }
        pub fn update(&mut self, _: &[Plugin]) -> Result<()> {
            worker_main()
        }
        pub fn process(&mut self, _: &Block) -> Result<Frames> {
            anyhow::bail!("Plug-ins unavailable")
        }
    }
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub use unsupported::*;
