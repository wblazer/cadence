# Cadence development archive

Historical test sources and launchers, **not part of the application build**. For daily use, see [main](https://github.com/wblazer/cadence/tree/main) and [Studio Sessions](https://github.com/wblazer/cadence/tree/studio-sessions).

| Folder | Original location and purpose |
| --- | --- |
| `native` | `cadence/target/` — X11 drag-and-drop, damage and stability checks for a disposable test desktop. |
| `seq-proof` | `cadence/target/seq-proof/` — synthetic ALSA sequencer fixture for a test-only copy of the Rust workspace. The launcher now takes `CADENCE_SOURCE` instead of the original absolute checkout path. |
| `audio` | `cadence-audio/` scratch workspace — mix variants, readback and audio diagnostics. PipeWire probes require an isolated sandbox without real devices or user services. |
| `cadence-preview`, `cadence-cadenza` | Sibling preview directories — separate-profile launchers only. Their old binaries and generated runtime environments are intentionally absent. |

These files were written for earlier development snapshots. They are not standalone programs or validated against the current release. Review dependencies and use a disposable environment, not a live studio session.
