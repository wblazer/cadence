# Cadence Audio

The callback, silent clock, `listen` and WAV export all use the same renderer. A project edit prepares sorted events, an ID index, graph programs and effect storage **outside** the callback. A triple buffer publishes the newest plan; matching tracks and FX keep running state. Retired plans return to the writer, not the audio allocator. Keyboard input uses a bounded SPSC queue. Stop, seek and panic invalidate old key events even if the queue fills.

## Playing and designing sounds

- Time is in quarter notes. Swing shifts off-sixteenths up to 0.15 beat. Loops are half-open; lead-in plays once. Release and FX tails cross loop boundaries. A seek chases held notes and sample position, not past drum hits. The metronome is monitor-only.
- Each track has a stable ID, a dense plan-local bus and one stereo peak cell. Dry tracks wake on input and retire after their meters decay; automation, inserts, Grid effects, receivers and duckers keep running. The active list follows signal flow (arrangement order without routing). The UI reads peaks from the current plan, not the previous ordering.
- Voice storage starts at 96 slots and scales with overlapping notes up to a 2 MiB pool. Audition and release tails share it; quieter voices can be stolen under pressure. Over-budget chords warn in the studio, and offline rendering asks for fewer simultaneous parts. A voice can combine two sound sources. `layer_semitones` transposes the layer; `layer_mix` crossfades it with the primary. A patch graph replaces the primary source, not its outer envelope, modulation, filter, mixer, inserts or sends.
- `Synth` has two independently chosen waveforms. `interval` (semitones) and `detune` (cents) move B relative to A. `morph` crossfades them and `fm` makes B phase-modulate A. Try a sine pair at +12 semitones, `morph` 0.08, `fm` 0.56, with envelope → tone and random → pan.
- Keys use a velocity-sensitive reed and tine; Bell uses noninteger partial ratios; Pluck combines struck string modes and a pick transient. Bass combines a driven foundation with a moving edge; Sub is harmonically sparse. Lead mixes pulse-width motion with a detuned saw. Pad spreads a drifting oscillator stack in stereo.
- A modulation amount of 1 routes the source's full scale to one octave of tune or one unit of the normalized destination. Envelope and velocity are unipolar; LFO and per-note random are bipolar; key is centered at MIDI 60. Amplitude modulates around unity. Width 0 is mono and 1 preserves stereo.
- Kit is a one-shot synthesizer, not a sample pack. 35/36 kick, 37 rim, 38/40 snare, 39 clap, 41/43/45/47/48/50 tom, 42/44 closed and 46 open hats (mutual choke), 49/52/55/57 crash, 51/53/59 ride, 54/69/70/82 shaker, 56 cowbell. Other pitches play tuned wood. Velocity, tone and morph affect membrane, transient and noise balance or decay.
- For Sampler, MIDI 60 plays the trimmed source at its original rate. `sample_start` and `sample_end` are normalized. Use `width: 1`, `motion: 0`, `tone: 1`, `sustain: 1` and a short attack for stereo clips. Frequency conversion is independent of the device rate.
- WAV imports and accepted recordings are independent timeline regions, not long MIDI notes. The renderer mixes them into their track before stereo Grid FX, inserts, automation, gain, pan and sends. Source offset and fades are in seconds. Varispeed changes duration and pitch together; tempo changes leave the physical duration alone. Splits and copies reference the same source frames.

## Routing

Every channel can receive other channels. **Output** moves the whole signal to one destination instead of feeding Master directly. **Send** copies it at a level in dB. **Duck from** uses the source only as a detector. All three participate in the feedback check; there is no block of extra latency for a nested bus.

1. Local audio and incoming signals sum before the FX Grid and the ordered insert chain.
2. The sidechain compressor uses the louder absolute sample of its stereo key. Over threshold, the ratio sets reduction, capped by Depth. Attack and release smooth the linked stereo gain; no lookahead. The key is pre-fader by default. Unlike Pump, this follows real sound, not the clock.
3. **Pre** sends tap after effects and ducking, before volume and pan. **Post** sends, channel meters and Output follow volume and pan, including automation. Mute cuts both taps and the key. A member’s independent send bypasses its parent’s fader and mute.
4. Solo includes the selected bus’s inputs, then follows its output and sends. Soloing a parallel return alone does not also play the dry sources. Soloing a source keeps the downstream path without mixing in unrelated parts. Detector-only sources can still trigger ducking but are not heard or metered. Effects already ringing can decay across a live edit.
5. The original Space and Delay controls remain post-fader sends to shared returns. These meet the direct channels at the master inserts, master gain, DC blocker and stereo-linked safety stage.

| Insert | Amount | Tone | Time |
| --- | --- | --- | --- |
| Drive | saturation | output low-pass | symmetry, centered at 0.5 |
| Filter | resonance | cutoff | low-pass → band-pass → high-pass |
| Chorus | depth | delay center | rate |
| Delay | feedback | damping cutoff | rhythmic division |
| Reverb | diffusion and wet level | damping cutoff | decay |
| Compressor | compression and makeup | attack | release |
| Bell EQ | gain −15 to +15 dB | center 30 Hz to 15.36 kHz | Q 0.25 to 8 |
| Low Cut | Q 0.5 to 2 | cutoff 20 Hz to 2.56 kHz | 12 → 24 dB/oct blend |
| Tape | drive 0 to 18 dB | roll-off 4 to 16 kHz | wow excursion 0 to 3 ms |
| Pump | duck 0 to 24 dB | gradual → fast recovery | ¼, ½, 1, 2 or 4 beats |
| Auto Pan | depth 0 to 100% | sine → rounded square | ¼, ½, 1, 2, 4, 8 or 16 beats |
| Phaser | feedback 0 to 80% | center 100 Hz to 3.2 kHz | rate 0.05 to 3.2 Hz |

`mix` interpolates dry to wet. The delay time knob selects the nearest of nine evenly spaced positions: 1/8, 1/6, 1/4, 1/3, 1/2, 3/4, 1, 1½ or 2 **beats**, limited to 2 seconds. Turning a bypassed delay back on after the bypass fade does not replay old repeats.

The six mixing devices use linear dB, percentage and millisecond controls; frequencies, Q and rates use logarithmic interpolation. For a frequency between `min` and `max` the normalized value is `log2(hz / min) / log2(max / min)`. The beat selectors round to the nearest evenly spaced knob position. Pump and Auto Pan follow the arrangement beat, including tempo changes, loops and seeks. Pump needs no sidechain. Use partial wet mix on the six-stage Phaser to get cancellation notches; Tape at 100% wet avoids parallel combing.

Factory starting points from `Effect::new(kind)`, also used when JSON contains just the device kind:

| Kind | Mix | Starting sound |
| --- | ---: | --- |
| `bell_eq` | 100% | +2 dB at 1,920 Hz, Q 1 |
| `low_cut` | 100% | 80 Hz, Q 0.707, 24 dB/oct |
| `tape` | 100% | 5.76 dB drive, 10.27 kHz roll-off, 0.36 ms wow |
| `pump` | 100% | 13.2 dB duck every beat, 50% curve |
| `auto_pan` | 100% | 58% depth, 15% shape, 2 beats |
| `phaser` | 50% | 36% feedback, 673 Hz, 0.325 Hz sweep |

For example, clear the sub range of a pad, cut 3 dB of low-mid buildup at 240 Hz, then duck it by 6 dB on each beat:

```json
[
  {"kind":"low_cut"},
  {"kind":"bell_eq","amount":0.4,"tone":0.3333333,"time":0.4},
  {"kind":"pump","amount":0.25,"time":0.5}
]
```

## Hearing without a device

`listen(project, start, beats, audio)` returns stereo 48 kHz analysis for up to 12 seconds (6 with audio), bounded by the song end. It renders up to 12 seconds of pre-roll to include releases, filter history, reverb and delay. Very long tails or free-running modulators originating before that window can differ from continuous playback. It never opens a stream or creates files.

Levels are in dBFS, floored at −120. Track peaks/RMS are post-fader, **before** shared returns. `overload_frames` and `pre_limiter_peak_dbfs` expose overload before protection; `clipped_samples` counts full-scale output samples. `stereo` reports left/right RMS, correlation and side energy. `balance` estimates energy percentages below 180 Hz, from 180 Hz to 2.5 kHz and above. With audio requested, `wav` contains a separate low-pass-filtered mono 24 kHz PCM16 preview with brief edge fades. Analysis uses the original stereo, not the preview.

`export_wav` streams one pass of the whole arrangement plus a release tail as signed stereo PCM24. It ignores loop and click, and rejects files beyond the RIFF size limit. A failed output falls back to a silent clock. Studio prepares a muted `PreparedOutput` off the UI thread. Only a responding stream gets a renderer via `Engine::switch_output`. `Engine::reconnect()` remains available for an explicit default-device retry. `Engine::new(project, true)` never asks for hardware and refuses a reconnect.

`Recorder::prepare_input` is called only on the musician's explicit Start; the capture thread drains a three-second input ring into checkpointed WAVs. `Recorder::meter` runs an explicit eight-second level check without queueing PCM. `Recorder::from_fixture` reads only the supplied sample. See [audio setup](../../docs/audio-setup.md) and [media storage and streaming](../../docs/media.md).

`export_stems` prints only final channels feeding Master, including group buses and parallel returns, plus nonzero shared delay and reverb. Sum every float32 WAV in `Stems/` once at unity for the pre-master mix. Routed children and sidechain processing are already in the prints. Do **not** add `Reference.wav`: that separate PCM24 file includes mastering. The manifest lists omissions and output IDs.

For [large transfers](../../docs/export.md#large-stem-transfers), inspect `Bounce::stem_plan` on the destination directory and pass the approved byte ceiling to `Bounce::stems_with_budget`. This returns the manifest and whether ZIP64 was necessary. The convenience calls without a budget continue to refuse an estimate reaching 4 GiB. The archive uses one seekable file, interleaved blocks and a streamed directory; it never stages a file per output. Each individual WAV is still standard RIFF.

## Reproduce from the workspace root

```sh
source scripts/env.sh
cargo test -j2 -p cadence-audio
cargo test -j2 -p cadence-audio --release --lib callback_timing -- --ignored --nocapture
cargo run -j2 -p cadence-audio --release --example lanterns -- /tmp/lanterns.wav /tmp/lanterns.cadence
```

Those commands use no audio hardware. The example writes an original nine-track song with a graph instrument, drum synthesis, automation, layered voices and FX.
