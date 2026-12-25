# Offline exports

`exports_run` receives the current audible `Host`, request JSON, normalized format,
absolute destination and overwrite permission. The caller gates revision, missing
media, plug-in trust and access to the destination. Never pass agent-provided
paths. Preview uses `target=""`, does not open a renderer or touch the filesystem,
and uses the same pure `device_plan` timing calculation as the WAV path.
The RIFF size guard applies to WAV only (`device_bounce` for Exact and Release,
`exports_run` for Natural). Stem preview reports its own float WAV member limit.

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

For a listening copy choose `format:"mp3"` and `sample_rate:44100` or `48000`
(default). Both preview and receipt include `bounce.bitrate_kbps:320`. This
is MPEG-1 Layer III stereo, constant bit rate, using the same aligned PCM24
input as FLAC, with no normalization, dither or other gain change. Leave
headroom: lossy encoding can raise playback peaks. Keep a lossless master.

The libsndfile MPEG writer must support CBR and compression level zero (the
highest rate). The size bound allows for 1,152 samples per packet, frame
padding, encoder delay and an extra Info frame. Blood checks the first
MPEG header, Info marker and declared byte count before reopening the private
file and verifying that it decodes at the requested rate, channel count, CBR
mode and planned frame count. Failure aborts publication; no fallback encoder.
`bounce.frames` excludes codec delay and padding. A player ignoring gapless
metadata may play extra samples; packet duration is not the decoded duration.

For a finished stereo delivery choose `tail:"natural"` on WAV, FLAC or MP3.
The entire requested range is kept, including authored silence. The normal
Release render runs once, including its final fade. Only post-end audio is
buffered (at most 14 seconds plus rounding, about 20.5 MiB at 192 kHz).
Keep through the last stereo frame at or above −96 dBFS on either side
(133 signed PCM24 counts) plus 200 ms, capped at the normal release limit.
If nothing qualifies, keep no extra frames. This removes only a suffix;
quiet gaps before a later return are preserved. WAV and FLAC retain the
Release PCM prefix, MP3 uses that same input duration. No additional fade.

Natural preview returns `pending_tail:true`, `min_frames`, `max_frames`,
`max_tail_frames`, `min_duration_seconds` and `max_duration_seconds` instead
of final counts. Disk, RIFF and file-size checks use the upper bound. The
completed `bounce` has `pending_tail:false`, `frames`, `duration_seconds`,
`tail_frames`, `trimmed_frames` versus Release and `tail_limit_reached` if
the threshold was still reached in the last 200 ms. Other tails are unchanged:
use `exact` to cut at the range boundary or `release` to keep the full window.

MIDI is a type-1 SMF at 960 ticks per quarter. The conductor track includes
standard tempo and time-signature messages plus the native CadenceTime map.
Cuts carry held notes and expression into tick zero, preserve the next bar
boundary after a pickup and release held controls at the cut. Only audible
score tracks contribute; sidechain-only detector signals are not score parts.
The exporter uses the host's `MidiExpression` data type, never its MIDI ports.

Stem archives collect the mixer's final outputs (not their bus members), wet
Delay and Reverb returns, and a separately mastered reference in one offline
pass. `tracks` (IDs) prints only those channels' post-fader taps instead,
including routed members before their bus (`feeds` in the manifest) and
buses; `stem_encoding:"pcm24"`, `reference:false` and `returns:false` shrink
the archive. The defaults and their bytes are unchanged. Stems keep the
Release or Exact window; with Release the manifest reports `natural_frames`,
computed from the master exactly as a Natural print, so trimming to it
matches the Natural WAV. Preview ignores `overwrite`. Requires `cadence_renderer_last`, `cadence_renderer_returns` and
`cadence_renderer_failed`. The returned FX samples already include the mixer's
send-return gain; the offline release fade is applied to stems in Blood and
to the reference by the renderer. No second master or synthetic substitute.

Blood writes WAVE_FORMAT_EXTENSIBLE (float32 stems, PCM24 reference) and the
stored ZIP/ZIP64 directory, CRCs, measurements, routing manifest and import
notes. It reserves archive offsets only for non-silent stems, backfills leading
zeros at first signal, and bounds interleaved block storage to 16 MiB of audio.
Every WAV must fit below 4 GiB. At an estimated archive size of 4 GiB or more
the caller must pass an approved `max_zip_bytes`. Preview does not have a
filesystem location: `disk_available_bytes` is null. After opening the private
file the actual destination filesystem's free space is checked before render
and every 64 MiB of payload for large transfers.

With the integrated host and the existing Studio Sessions, run:

```
python3 blood/exports/check.py /path/to/cadence-studio "/path/to/Low Tide.cadence"
python3 blood/exports/check_mp3.py /path/to/cadence-studio
python3 blood/exports/check_natural.py /path/to/cadence-studio
python3 blood/exports/check_stems.py /path/to/cadence-studio
```

This exercises the real editor protocol, isolated virtual ALSA, a temporary
library and a project copy. The MP3 check uses factory Switchyard and its
Downshift mix, checks every packet and compares a gapless decode to the same
WAV bounce. Python, FFprobe and FFmpeg are test tools, not runtime dependencies.
