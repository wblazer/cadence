# Tune a take

Use one isolated voice or single-note instrument at its original speed. Start chromatic if you don't know the key. To center a take without flattening the performance, try **75% Amount, 55 ms Retune, 80% Keep vibrato**. For a stepped effect try **100%, 0 ms, 0%**. Set the correct key before using major or natural minor; passing tones outside it can move. If the detector follows sounds outside the intended register, narrow the range.

```sh
cadence-native ctl inspect
cadence-native ctl stretch clip="$clip" mode=tune amount=0.75 retune_ms=55 vibrato=0.8 root=0 scale=chromatic voice_range=wide --if-revision "$revision"
cadence-native ctl inspect
```

The selected clip is used if `clip` is omitted. The same fields apply to `cadence_stretch`. Only `mode=tune` is required besides the revision guard for agents. `amount` 0.01–1 adjusts the pitch correction, not a wet/dry mix. `retune_ms` 0–250 controls how quickly the correction settles. `vibrato` 0–1 retains movement around a local pitch center. `root` is 0 (C) through 11 (B); `scale` is `chromatic`, `major` or `minor`. `voice_range` is `wide` (65–1000 Hz), `low` (65–350) or `high` (140–1000).

Follow the returned job ID in `inspect.stretch`. `ready` means it is already applied as a single named Undo; `voiced_seconds` estimates the confident regions, not how far they moved. `cancel_stretch` takes the job ID while running. Use Undo or `stretch clip="$clip" restore=true` with the current revision to hear the original again. Keep linked `.media` alongside the project. Tune refuses to stack on another render. Stretching **after** Tune uses the corrected audio; Restore then returns to before both. Print a comp first. Whole-track prints with a release aren't eligible.

## Processing and verification

Blood measures normalized periodicity on overlapping, decimated windows from the stronger stereo channel, refines lag peaks across cycles and checks local agreement. It rejects out-of-range or low-confidence pitch and very short runs. A weighted center, target hysteresis and smoothing control a single stereo Signalsmith instance with formant compensation. Both analysis and synthesis delay are removed. Dry audio is crossfaded at voiced boundaries; silence, unvoiced spans and attacks are protected by confidence and gap guards. The recording and clip length are retained; there is no MIDI generation or live input path.

Pitch estimation is fallible, especially on fast slides, consonants over a sustained tone, octave-ambiguous harmonics, heavy effects and overlapping voices. Very short notes may be left dry. This isn't a stem separator or chord tuner. Compare against the original before keeping the edit.

Run `python3 -B blood/imports/check_tune.py "$studio" --agent` with the integrated studio. Omit `--agent` for a host-only join. Add `--sessions "$archive"` for the local Studio Sessions Doppler check. Tests use the existing Apricot Radio sampler vowel, not a human recording.
