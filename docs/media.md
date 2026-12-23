# Long audio and takes

## Record and edit

**Ctrl+I → Record audio → Start recording** opens the input for a take.
**[Audio setup](audio-setup.md) → Check level** opens it for metering only.
Neither monitors the microphone. Choose headphones for Play along.
Space stops; listen to the take, then choose **Add to song** or **Set aside**.
Either way the recording remains in **Songbook → Import**. No agent command
starts the microphone; `record` is for notes only.

Each take is written to a new stereo float32 WAV in `imports/`, about 22 MiB
per minute at 48 kHz. The trailing audio is flushed and the WAV header updated
roughly once a second. If the session is interrupted, look for the take in
Import. The last unsynced audio may not be present. A ring overrun stops the
take at the first gap rather than joining disconnected sections. Keep free
space for a take and the song and recovery copies. The 4 GiB RIFF limit
applies per converted stereo source (about 186 minutes at 48 kHz); the song
timeline can end earlier.

## Browse without changing your song

Use **Ctrl+P → Browse samples** or click the song title → **Import**.
**Choose files…** opens the system picker
(the desktop portal on Linux). Select any number of local files, or drop
them into Import. No library setup, folder scans or copies into `imports/`.
**Chosen** remembers those paths only for this session. **Clear list** forgets
them without touching any file, clip or Undo. If the picker is unavailable,
use drop or the **Imports** tab. That tab includes takes set aside in Cadence;
click the folder path to copy it, or **Refresh** after adding files there.
**In song** reuses the complete, untrimmed recordings already in the document.

Search by name or extension. Select a row or use ↑/↓ to prepare the sound;
selection alone never starts playback. Click or drag across the waveform to
cue a passage. **Listen** temporarily uses the output for the source alone.
The song pauses and its playhead stays put. **Pause**, choose another sound
or close Import to return to the song. The preview position does not trim
the file. Use **New track** at the playhead, **On track** to keep the
selected track's patch and clips, or **Sampler** to start a new instrument
with a blank note clip (play C4 at original pitch). For a set of stems,
use **Stack N tracks** in Chosen: all matching files line up at the same
playhead in one Undo. Clear the search first to stack the entire list.
Single-file drop on the arrangement still places audio immediately.
MIDI imports create editable note tracks.

Audio inputs are mono or stereo, 8–192 kHz: WAV (PCM or float), native FLAC,
MP3, AIFF (PCM), and Ogg Vorbis. For a surround or multichannel recording,
export stereo or separate mono stems first; Cadence doesn't silently discard
channels. AAC/M4A, Opus and chained Ogg are not supported. MP3 without an
encoder delay/padding tag has no reliable gapless boundaries. Use lossless
sources for sample-accurate loops.

Trim, slip, fade, split, reverse, duplicate or
play the source on keys without rewriting it. Undo keeps references, not
copies of the recording. The overview shows a compact stereo peak summary;
small, highly zoomed selections of a long take may show the same peak in
adjacent pixels. Actual playback and trimming are not quantized to these bins.

## Save, move, share

- A new source up to 30 seconds is embedded if it fits the old 9.6 million
  frame budget. Existing embedded songs stay embedded. Larger sources
  stream from disk. To transfer a song called `North`, move **both**
  `North.cadence` and the adjacent `North.cadence.media/`. If renaming,
  rename the pair. Drop the song file to open it elsewhere.
- **Save As** to a **new name** collects the currently referenced WAVs
  beside the new file, independent of the original import or take. A
  saved sampler sound uses the same rule with `.cadence-patch.media/`.
  Audio is collected before the JSON is replaced. Recovery has its own
  media folder. A broken collect leaves the previous document in place.
- **Share a fresh Save As, not the recording archive.** Old media folders
  can retain earlier takes even after removing clips or replacing a song.
  Cadence does not automatically delete recordings, prior sidecars or
  originals. To reclaim space, close the session, back up the complete
  song and verify the new copy before manually retiring earlier folders.
- A missing, damaged or mismatched source is marked offline. Other tracks
  can still play. Save and audio export require every source. Open
  **Import** to see expected WAV names. Drop the matching original audio or
  the collected WAV, or choose it from Imports; reconnecting matching
  clips is one undoable action. Repeat for each missing source and Save As.
  Alternatively restore the matching folder and reopen. Never edit the
  collected WAVs in place.

## Agent and implementation notes

The `import` command accepts only managed names from `files.imports`.
Chosen paths are private to the local picker and never sent to clients.
Pass `if_revision` from status with each request. `beat` is an absolute
quarter-note position (defaults to 0). For example:

```json
{"op":"import","name":"Chimes.aiff","beat":8,"sampler":true}
{"op":"import","name":"Drums.flac","beat":4,"alongside":["Keys.wav","Voice.flac"]}
```

Omit `sampler` and `alongside` for a normal editable clip; optional `track`
targets an existing track. `alongside` is an all-or-nothing aligned stack,
including the first name, subject to the normal per-request edit budget.
Never place material from another person's files without permission.

WAV still uses Hound. The other inputs use unmodified
[Symphonia 0.6.1](https://crates.io/crates/symphonia/0.6.1) (MPL-2.0).
The lockfile identifies the exact Symphonia packages and checksums. Get
their sources via `https://crates.io/api/v1/crates/NAME/VERSION/download`.
The studio decodes packets on the file worker into the same bounded media
writer as recording. It neither launches an external converter nor installs
system codecs.

**Export → FLAC** or `export` with `format=flac` uses unmodified
[flacenc 0.5.1](https://crates.io/crates/flacenc/0.5.1) (Apache-2.0).
It compresses the same stereo 24-bit master as WAV, including the effects
tail, in 4,096-frame blocks. Choose 44.1, 48 or 96 kHz in the studio.
The API supports FLAC at 8–96 kHz; choose WAV above that.

`status` reports `missing_media` when needed and transport counters
`media_late_frames` and `media_read_errors`. A take in progress or in
review reports `transport.audio_take.interrupted` and `dropped_frames`.
Inspect a clip's `media` or
the project's `media[].sample` for frame count, sample rate, seconds and
optional `disk.{file,bytes,online}`. For an offline song, use `files`,
then `import` with a matching WAV name and current revision. Verify
`missing_media` has cleared before saving to a fresh name. `save` and
`save_patch` return both `path` and `media_folder` (null if embedded).
No serialized media path is interpreted; a validated 128-bit lowercase
hexadecimal ID selects a sibling WAV. The reader verifies header, length,
sample rate, finite amplitude and CRC32 of decoded stereo float PCM.
CRC32 detects damage, not malicious tampering. Symlinks and, on Unix,
hard-linked media are rejected. JSON alone does not grant access to the
recording archive or any original import.

## Large sessions

Use **Browse samples → Stack** for aligned stems in one Undo, **Ctrl+P**
and `track 128` to find a distant channel, and **Clip launcher** to perform
them together. No fixed number of audio parts has to fit. The 4,096-clip
song limit still applies, including repetitions when keeping a launch take.
For managed imports, `alongside` accepts up to 1,023 additional files per
request. Monitor `media_late_frames` and `media_read_errors` in transport
status. If they rise or you hear interruptions, check the source drive,
try a larger output block in Audio setup and print a submix. Mute the
original **clips** to stop their reads; mixer mute alone keeps processing
available for routing and live changes.

Embedded PCM needs no streaming pages. For files, each renderer plans
up to 128 MiB of region page data, with separate space for sampler keys.
The estimate reserves room for the current, next and retiring pages of
each read head, including upcoming starts, and the first two pages of
loop entries. It shares identical timeline reads, charges no more pages
than a file contains, and can shorten lookahead from 64 to 8 ms before
refusing the edit. Playback speed, resampling, routing, inserts, CPU and
storage throughput still affect how much can play in real time. An offline
mix isn't constrained by the audio device deadline.

The live renderer exchanges owned 8,192-frame pages with 24 guard frames
per side over bounded queues. The disk worker fills buffers as needed;
they can be reused across edits until the renderer closes. Cold seeks
prime for up to half a second before advancing, including the loop entry
when the loop is about to end. Edits and loop wraps during playback only
wait for pages that are due now, not for pages still being read ahead. A
late page renders silence for that source, or pauses the song at a wrap or
edit so its parts stay together. Both count as late frames. The callback
never plays stale audio or blocks. Offline rendering uses the
same interpolation and synchronous page fills on the file worker; a read
error fails export. `Sample::frame_count()` and `Sample::peaks(range)` are
resident metadata. Use `Sample::read_frames(start, dst)` and
`cadence_audio::MediaWriter` **off** the audio callback for processors.

Run `cargo test -p cadence-audio -p cadence` for regression coverage.
The larger, deliberately opt-in checks are
`cargo test -p cadence-audio long_capture_and_simultaneous_streams -- --ignored --nocapture`
and
`cargo test -p cadence wav_over_160_mib -- --ignored --nocapture`.
To measure audio overlap in memory and at hundreds of different offsets
on a temporary reel, run `cargo test --release -p cadence-audio audio_concurrency_study -- --ignored --nocapture`.
Run them separately with at least 400 MiB of disposable temporary space.
With the same tools as `scripts/journeys.py`, run `python3 scripts/long-media.py`
to exercise import, seek, movement and relink in a private silent Xvfb session.
Add `--take` to exercise the recording controls with a 34-second synthetic
fixture, including a byte comparison of the archived and collected WAVs.
