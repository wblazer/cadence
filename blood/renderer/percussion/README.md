# Alloy and Chop

These are opt-in primary instruments. Existing `kit` and `sampler` sounds do not change. See `blood/catalog/production/drums.json` for parameter names, ranges and the six kit patches.

## Alloy

Start with **Redline Club** for a long, centered kick, **Skip Garage** for a higher, shorter backbeat or **Needle Trap** to leave space after the attack for a separate sub. **Tape Break** drives shorter shells; **Backroom Maple** opens up the room and hats; **Felt Porch** softens the beater and shifts the snare toward the wires.

| MIDI | Voice | Balance |
|---|---|---|
| 35, 36 | Softer low kick, main kick | Kick |
| 37, 38, 40 | Cross stick, snare, high snare | Snare / rim |
| 39 | Staggered palm strikes | Clap |
| 41, 43, 45, 47, 48, 50 | Toms from low to high | Toms |
| 42, 44, 46 | Closed, pedal, open hat | Hats |
| 49, 52, 55, 57 | Crash, china, splash, dark crash | Cymbals |
| 51, 53, 59 | Ride, bell, darker ride | Cymbals |
| 54, 69, 70, 82 | Tambourine, cabasa, maracas, egg shaker | Percussion |
| 56, 80, 81 | Cowbell, muted and open triangle | Percussion |
| 60–65, others | Hand drums, tuned blocks | Percussion |

Hats cut each other on one track. A new kick damps the previous kick on the same key; 62 damps 63 and 80 damps 81. The note length does not gate these sounds. Leave both hat articulations on one track if you want a cut. For separate sends, put the other balance groups at −60 dB to silence them on that track.

Pitch sets the main kick and snare body before global Tune. Decay is nominal time to −60 dB; Tails scales it and velocity and Motion vary it. Drop sets the kick's pitch dive. Knock adds midrange attack and harmonics. Snap controls the hit across the kit; Room synthesizes short, diffuse bleed, not a room recording. Tone tilts the spectrum. Resonance and Morph shape the ringing and shell/noise blend. Width scales the stereo image. Motion varies placement within the hit, not the score: velocities and event IDs affect the sound, timing on the timeline stays put. Re-rendering the same events reuses their seeds.

## Chop

Import a WAV as a sampler first, then switch the same track to Chop. Trim the source with `sample_start` and `sample_end` (fractions from 0 to 1). For example, apply this edit to an existing sampler track:

```json
{"op":"patch","track":1,"patch":{"instrument":"chop","params":{"map":1,"root":36,"slices":8,"choke_ms":5}}}
```

Keys plays the whole trim chromatically around Root. Pads divides the trim into equal slices, one per key ascending from Root. Layers uses equal velocity zones, softest first. Variants chooses a slice by event seed. One pad responds only to Root. Fixed plays the whole trim at the same pitch on every key. All use one source. Direction reverses the selected slice, not the pad order.

For uneven samples, set Custom cuts as percentages of the trimmed source. Any cut inside the trim replaces the equal subdivision in Pads, Layers or Variants. For example, `cut_1: 18` and `cut_2: 67.5` make three slices (0–18%, 18–67.5%, 67.5–100%). Cuts play in time order; duplicates and endpoints are ignored. Set them to 0 to return to equal slices.

Choke above zero fades the preceding voices on this track. One shot ignores key release; Gate follows the ordinary ADSR. Fade in/out are independent safety ramps. Start jitter offsets the start into the slice by up to the selected amount, capped at half the slice. Tune changes playback speed. Bend sets the initial pitch offset and Return its decay time. Morph adjusts the initial attack; Tone and Resonance control the low-pass filter, Motion its modulation. Extend the project to accommodate long tails before export.

## Check

After building the native studio or renderer, run `python3 -B blood/renderer/percussion/check.py /absolute/build/directory`. This uses the native renderer in memory; it does not access an audio device. It probes isolated hits, switches hats, checks velocity and pitch, tests an impulse through the sampler, and compares two offline block sizes on the existing Switchyard drum performance.
