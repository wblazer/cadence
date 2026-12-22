#![forbid(unsafe_code)]

mod bounce;
mod capture;
mod comp;
pub mod devices;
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

pub use bounce::Bounce;
pub use capture::{Recorder, RecordingStatus};
pub use comp::print_comp;
pub use flac::export_flac;
pub use listen::{Listen, listen};
pub use media::MediaWriter;
pub use output::{Engine, OutputInfo, PreparedOutput, Status};
pub use render::launcher::{LaunchControl, LaunchMove, LaunchReceipt};
pub use render::plugins::{Health as PluginHealth, print_plugins};
pub use render::print::{PrintSpan, PrintedTrack, print_track};
pub use stems::{StemPlan, export_stems, stem_bytes_upper_bound};
pub use stretch::Stretch;
pub use wav::{export_wav, frames as export_frames};
