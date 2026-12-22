# Musical time

## Give the chorus a lift

1. Click the arrow next to **BPM** or type `conductor` in **Ctrl P**. Select the
   opening row, enter `100` BPM and **Apply**. The tempo knob in song
   settings also sets this opening value.
2. Choose **New**. Enter `#5` and `128`, choose **Ramp**, then **Insert**.
   BPM now rises from 100 over the first four bars. **Step** instead
   holds the previous tempo until the change.
3. Choose **Meter**. Type `#5`, select `7/8`, then **Insert**.
   Bar five starts at beat 16. Bar six now begins at 19.5. A change
   partway through a bar ends it early, useful for pickups.
4. Cue a row with its play button. The click marks each denominator
   pulse; the higher click marks the first pulse. The position reads
   bar, pulse and quarter-pulse, all counted from one. Click the position
   to enter a destination such as `6.3.4`.

Click a row or a graph point to select it. Edit the position to move
it; drag horizontally for time or vertically for BPM. **Apply** or Enter
commits one undoable edit; close without applying to abandon the draft.
Use the bin to remove a change, or the undo and redo arrows. At beat
zero there is always an opening BPM; the implicit opening meter is 4/4.
All tempos are quarter notes per minute, 30–300. Meters take numerators
1–255 and power-of-two denominators 1–128.

## Time units and files

All numeric beat positions are quarter notes from zero, regardless of
meter. A linear ramp interpolates BPM in **beats**, not seconds. The
clock integrates reciprocal BPM, so a 60→120 ramp over four beats takes
`4 ln(2)` seconds. Song duration does not include the export tail.

Notes, automation, loops, clip starts and change positions are beat-locked.
PCM plays at its source rate times the region speed, with offsets and
fades in seconds. Moving a recording or editing tempo changes its beat
length, not its pitch or playback duration. Splits preserve source time,
including reverse and partial fades. A song may extend to contain the
result. Form copies the clock with the source sections.

An empty v1 map is omitted from saved files. A later tempo change or
explicit meter adds `conductor` with `tempos` and `meters`. Older builds
without this field cannot open a song that uses it.

Import a metrical type 0/1 MIDI file at zero in a blank song to take its
tempo and meter map. Importing over notes, audio, an existing map, or at
another beat keeps the destination clock. Standard MIDI tempo events
store whole microseconds per quarter; export represents ramps by short
steps on a 960 PPQ grid. Cadence also writes a sequencer-specific copy
of the exact map and reuses it only if the standard event map still
matches. Other sequencers can ignore the additional event. MIDI files
with out-of-range tempo or unsupported meters report an import error
when adopting their clock.

## Agent and terminal

`cadence_conductor` / `./cadence ctl conductor` reports the playhead,
opening BPM, duration, map pages and local measure. Query one of `beat`,
`seconds`, `sample`, or one-based `bar`. `sample_rate` defaults to the
engine rate (48 kHz if not started). The `measure.index` field is zero-based.
Pass `next_offset` back as `offset` for more events. `tempo_changes` and
`meter_changes` in status exclude implicit opening values.

```sh
./cadence ctl conductor bar=5 sample_rate=44100
./cadence ctl conductor seconds=12.5
./cadence ctl conductor sample=96000 sample_rate=48000
```

Use a fresh revision and stage a single proposal. For example, these
are the `edits` for the lift above:

```json
[
  {"op":"tempo","bpm":100},
  {"op":"tempo_point","beat":16,"bpm":128,"ramp":true},
  {"op":"meter","beat":16,"numerator":7,"denominator":8}
]
```

`tempo_point` and `meter` set or replace the value at an exact beat.
Include `from` to move an existing change; a missing source or occupied
destination is an error. `remove_tempo` and `remove_meter` take `beat`.
`time_map` takes `bpm` and `map: {tempos, meters}` to replace everything
in one edit. Arrays must be ordered, unique per lane, and fit the song.
