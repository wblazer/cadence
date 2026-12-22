#![forbid(unsafe_code)]

mod capture;
mod dsp;
mod flac;
mod fx;
mod kit;
mod listen;
mod media;
pub mod melody;
mod output;
mod render;
mod stems;
mod stream;
mod stretch;
mod voice;
mod wav;

#[cfg(test)]
mod tests;

pub use capture::{Recorder, RecordingStatus};
pub use flac::export_flac;
pub use listen::{Listen, listen};
pub use media::MediaWriter;
pub use output::{Engine, Status};
pub use render::plugins::{Health as PluginHealth, print_plugins};
pub use render::print::{PrintSpan, PrintedTrack, print_track};
pub use stems::{export_stems, stem_bytes_upper_bound};
pub use stretch::Stretch;
pub use wav::{export_wav, frames as export_frames};
