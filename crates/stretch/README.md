# Offline stereo stretch kernel

This private crate keeps the C++ boundary out of the audio engine. It builds
from source, offline, with the system C++ compiler and Cargo's locked `cc`.
No dynamic SDK, native CPU flags, device access or network step. On Ubuntu
use `build-essential`; the Nix build uses the standard C++ toolchain.

Vendored, byte-for-byte from upstream, including both MIT notices:

- [Signalsmith Stretch 1.4.0](https://github.com/Signalsmith-Audio/signalsmith-stretch/tree/a670068d9aeb64913331d5cc29337b19a457a7df):
  root `signalsmith-stretch.h` and `LICENSE.txt` in `vendor/`.
- [Signalsmith Linear 0.6.4](https://github.com/Signalsmith-Audio/linear/tree/de55e6a50ffcf6f8f43f649692d94691c7025151):
  root `stft.h`, `fft.h` and `LICENSE.txt` in `vendor/signalsmith-linear/`.
  This is the dependency pinned by Stretch's CMakeLists. We use the portable
  built-in FFT, not any of the optional platform backends.

The shim takes borrowed interleaved stereo blocks, never keeps their addresses,
and never calls back into Rust. Its only owned object lives from successful
construction to Drop. Exceptions are caught on the C++ side. Input, output,
pitch and rate are checked before crossing the boundary. One mutable processor
is held per render and destroyed on that worker even after cancellation.
