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
