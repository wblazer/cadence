# Offline exports

`exports_run` receives the current audible `Host`, request JSON, normalized format,
absolute destination and overwrite permission. The caller gates revision, missing
media, plug-in trust and access to the destination. Never pass agent-provided
paths. Preview uses `target=""`, does not open a renderer or touch the filesystem,
and uses the same selection and frame plan as the WAV path.

Stage these files alongside `device`, `model` and `studio`, add `ExportsIO` to
`HostIO` and allow `cadence_exports_*`. `exports.c` only bridges Linux file
descriptors, the shared renderer ABI and libsndfile (same dependencies as
imports). Only physical directories and regular-file replacements are allowed.
The output is private until fsync, close and same-directory atomic rename.

Blood owns plan and format validation, offline render lifetime, release and
pre-roll, quantization and codec orchestration. FLAC is stereo PCM24, 8–96 kHz.
After encoding, the temporary file is decoded to check the sample count and
rolling PCM checksum before publication. Media or renderer failures abort the
transaction, including failures while rendering the discarded lead-in.

MIDI is a type-1 SMF at 960 ticks per quarter. The conductor track includes
standard tempo and time-signature messages plus the native CadenceTime map.
Cuts carry held notes and expression into tick zero, preserve the next bar
boundary after a pickup and release held controls at the cut. Only audible
score tracks contribute; sidechain-only detector signals are not score parts.
The exporter uses the host's `MidiExpression` data type, never its MIDI ports.
