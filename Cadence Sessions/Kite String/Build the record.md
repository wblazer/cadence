# Replaying the session

`Kite String.cadence` is the whole instrument-and-notes project. Open it directly for normal use. No external patches or source material are needed. `Kite String.md` is the listening map. `tacking.cadenza` is optional; `producer/` is a separate, reproducible session for someone who wants to see how it was made.

## From silence

Use Node 24 and an absolute path to the Cadence Studio executable, **not** a same-named system command. I used an optimized build of `e54549c40c3977c128956587b36989d820a77373`. A newer integrated launcher can be substituted once built. In an environment where that build runs:

```bash
cd producer
node replay.mjs /absolute/path/to/cadence
```

The client creates a mode-0700 temporary home, prints its path, starts one headless `--serve --blank --silent` instance, then uses the same executable’s `mcp` stdio interface. It never joins an existing socket. It reads the inspected selection and revision, issues one atomic score edit, selects the cedar part, checks the local tool before copying **only into this temporary profile**, verifies its source, runs it as B and compares the sides. It performs the mix and pickup edits as named takes, exports, closes, then opens a second clean profile and compares the complete WAV files byte for byte. It leaves the two temporary directories for inspection and does not write into a musician’s library. Each new run starts fresh. The optional tool must sit beside `tack.mjs` in this producer folder.

## Recheck just the portable file

```bash
node replay.mjs /absolute/path/to/cadence '/full/path/Kite String.cadence' '/full/path/Kite String.wav'
```

This invokes only the fresh-profile half of the recipe. It copies the song into the empty `projects` directory unchanged, live-opens, renders, checks, auditions the last four tracks muted against A, then discards B. If a later build deliberately changes its DSP or export format, rendering parity is a diagnostic, not a reason to overwrite the original.

To rebuild only the editable document and compare its bytes, use `node replay.mjs /absolute/path/to/cadence --check-score '/full/path/Kite String.cadence'`. This stricter check can differ on newer builds with additional serialized settings even if the audio is identical.

## Read the score and print a listening copy

`kite.mjs` contains the voicings, note charts, grooves, expression and automation; `voices.mjs` has the Grid circuits. The mallet study is ordinary Cadenza text. `mix.mjs`, `phrase.mjs` and `master.mjs` are the mix passes. All song mutations go through Cadence, never a project-file patch.

`studio/exports/Kite String.wav` in the first temporary home is the unmodified native 48 kHz stereo print. `node publish.mjs /absolute/path/to/ffmpeg /path/to/first-home 'Kite String'` encodes that WAV and a frame-selected passage using libmp3lame at 320 kbps without effects, normalization or resampling. It needs an empty output location for both MP3s. `node smf-check.mjs '/full/path/Kite String.mid' /path/to/first-home/cues.json` inspects note events, gestures, meter and ordinary SMF tempo steps independently. The SMF is a note/control interchange sketch, not the sound of the record.
