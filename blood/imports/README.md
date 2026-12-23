# Audio, Standard MIDI and stretch

These files are part of the Blood `host` unit, not a standalone app. Build with `blood/studio/build`. No Cadence Rust code runs during compilation, import or processing.

## Boundaries

* `decode.c` declares the libsndfile 1.x C ABI and adapts its file-descriptor decoder and `pread` to Blood spans. Use libsndfile 1.2+ with MPEG, FLAC and Ogg Vorbis support. The adapter receives no filename, project or command. `spectra.cpp` adapts interleaved spans to the existing MIT Signalsmith Stretch headers in `crates/stretch/vendor/`. It only configures, queries latency, processes and destroys a library handle. Include both vendor licenses with distributions.
* `import.blood` accepts a chosen absolute editor path (including a kept recording) or simple managed Imports names. The caller must never set `chosen` for agent requests. The storage OS service opens regular, single-link files without following the final link. Source stamps, channels, sample rate, format, decoded frame count and amplitude are checked before adoption. Source files are never consumed or changed. Audio clips measure wall-clock duration through the project's tempo map. A sampler import instead gives the new patch its sample and a blank note clip.
* The trusted take editor can call `imports_recording(mut h,project,path,title)` for a device WAV. Pass the **candidate** project (including earlier adoptions) for budget accounting. On success `Reply.data` is a raw sample, not an edited project. Commit the candidate in the owning transaction. If a candidate fails before commit, call `imports_abandon_recording(mut h,sample)` for each adopted sample at the same revision. This removes only new cache identities created by that adapter, never the source recording.
* `media.blood` writes interleaved stereo little-endian float32. Short sources (at most 30 seconds, within the 9,600,000-frame embedded project budget) are encoded into the native document. Larger sources and relinks receive new random disk IDs and are gathered by native Save As. The media cache uses exclusive creation, no-replace installation, CRC32 and a fresh storage verification. Only generated files are subject to rollback. Successful cache files remain available for history. Waveform blocks carry verified ID, rate, frame count and checksum.
* `relink.blood` consults only the storage owner's trusted unavailable tuples. With audio missing, importing a recording repairs every matching offline media and sampler slot at the same rate, frame count and decoded PCM CRC32. It never grants permission to use project paths and never overwrites old attachments. Undo restores the old offline bindings. Use Save As to collect the repaired document.
* `smf.blood` reads metrical MIDI formats 0 and 1 (up to 16 MiB and one million events), including channel splitting, overlapping pitches, pedal, channel expression and program mapping. Beats remain musical beats. Only a fresh project without an existing map at insertion beat zero adopts tempo and meter events. `native_time.blood` checks the 960 PPQN Cadence ramp tag against the ordinary events, which take precedence on disagreement. Sequential files and SMPTE timing are rejected.
* `warp.blood`, `process.blood` and `drums.blood` validate targets, map timing pins through tempo ramps, read forward/reversed trims, schedule spectral blocks, preserve proportional stereo and overlay mapped transients. `stretch.blood` checks ownership, revision and selection, then stages B through the ordinary comparison path. Restore stages the pre-stretch window synchronously. A changed song, changed selection or cancellation does not stage a take.

Import and final project activation are synchronous on the control thread. A stretch yields between bounded batches; opening and checksum verification, final encoding and activation can still take longer than one control tick. Disk import and stretch use bounded PCM blocks. See `blood/renderer/API.md` for live streaming and resource limits. Lossy decoding uses libsndfile's decoders and is not guaranteed bit-identical to other implementations.

## Verification

From a complete integrated source tree, pass the built studio executable to each command. Tests use disposable 0700 profiles, file/null ALSA and local sockets. `check.py` uses the existing chime fixtures; the stock MCP test uses the existing Pocket Finch WAV.

```sh
python3 -B blood/imports/check.py "$studio"
python3 -B blood/imports/check_stretch.py "$studio"
python3 -B blood/imports/check_relink.py "$studio"
node crates/bridge/tests/stretch.mjs "$studio"
```
