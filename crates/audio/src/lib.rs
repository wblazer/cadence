#![forbid(unsafe_code)]

mod capture;
pub mod devices;
mod dsp;
mod fx;
mod kit;
mod listen;
mod media;
pub mod melody;
mod output;
mod render;
mod stems;
mod stream;
mod voice;
mod wav;

#[cfg(test)]
mod tests;

pub use capture::{Recorder, RecordingStatus};
pub use listen::{Listen, listen};
pub use media::MediaWriter;
pub use output::{Engine, OutputInfo, PreparedOutput, Status};
pub use stems::{export_stems, stem_bytes_upper_bound};
pub use wav::{export_wav, frames as export_frames};
