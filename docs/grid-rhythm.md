# Play the clock

On a blank track press **Ctrl+G**. Choose **Starling** under **Starting points** on the right. If the list is hidden, click **Sounds** or the sound name to open it. Choose **Try as take B** (**Try B** in a narrow window) to compare with the original, then **Keep** to edit. If the track already has a Grid instrument, click its name to pick a replacement. That change takes one Undo.

**Play C4** (**C4** in a narrow window) plays a 2½-second note on a rhythmic Grid. For a longer pattern, hold a key. A short or silent sustain on the surrounding patch will still fade it out.

- **Starling** plays two slightly different bell strings. The mod wheel fills gaps in a five-hit rhythm. Select **04 Pulse** below the wiring and click a cell to move the first hit. In **02 Lane**, drag a pitch up an octave. **07 Lane** sets five accent levels across the current *measure*. Hold samples one at each strike, so the brightness and volume move together. Change the meter while a note sounds.
- **Undertow** runs six steps in two quarter notes from each key press. Play two notes a little apart. Channel pressure adds hits and brightens the reed; the wheel shifts the row one place. To align the two hands instead, change **Phase** from **Note** to **Song**.

## Make your own

1. In an installed Grid choose **Add → Phase** (wide: **Module**). Select it on the board. Its default two-beat ramp plays eight sixteenths with a full Lane. **Cycles** over **Beats** is a ratio: 3 over 2 gives three cycles in two quarters. In **Bar** mode, set 1 over 1 to fit one cycle to *each actual bar*, including pickups and changing meters.
2. With Phase selected, **Add → Lane**. The new module reads the selected output without breaking its other connections. Drag or tap the Lane output jack and an oscillator's **pitch** jack. Select the Lane to draw semitone offsets. **Length** plays the first 1–8 slots without deleting the others. **Slide** glides to the next value, including across the end. Try another Lane in 0–1 mode to open a filter.
3. Select the same Phase, then **Add → Pulse**. Patch its output into an **Envelope**'s **gate**. Multiply that envelope by the sound. **Steps** divides each cycle; **Hits** distributes strikes evenly, **Rotate** delays the first, **Width** controls time high. Connect **Control → Wheel** to **fill**. The base pattern is shown before Fill. Drag counts across their strip, or use − / +.
4. Move both rows together by changing the Phase ratio. Or run unequal lengths against one another. Cable a **Scale** with negative gain between Phase and Lane for reverse reading. For a new melody from an old **Steps** bank choose **Follow song · 16ths**: one Undo restores the original Hz rate. This changes just that bank, not any separate LFO or other row.

## Public control

`cadence_describe` with `operation:"graph"` returns `rhythm_example`, a complete seven-node patch edit. Inspect `graph.phase`, `graph.lane`, `graph.pulse` and `graph.control` separately for defaults and ranges. `cadence_library` → `graphs` contains both complete instruments above. Inspect the destination and use one revision-guarded `cadence_propose` with `edits:[…]`; substitute the real track ID. Compare with `cadence_listen` on A and B. These are ordinary instrument graphs, not FX, scripts or generated MIDI events. All normal cable, cycle, 32-node, save, named patch and Undo rules apply.

| Signal | Units |
| --- | --- |
| `phase` | 0 up to but excluding 1. `sync` is `song`, `bar` or `note`. `cycles` and `span` 1–32; `offset` 0–1 in cycles. |
| `lane` | Reads any wrapped phase signal. Eight values −48…48; `length` 1–8; `mode` `hold` or `slide`. Optional `shift` adds rounded step indices before lookup. |
| `pulse` | Reads any wrapped phase signal. `steps` 1–32, `hits` 0…steps, `rotate` 0…steps−1, `width` 0.05…0.95. `fill` at each cell entry blends the hit count toward all (+1) or none (−1), rounded to a whole hit. Output 0/1; closes on key release. |
| `control` | `wheel` (CC1), `pressure`, `brightness` (CC74), `expression` (CC11) divided by 127, neutral 0, 0, 64/127 and 1. `bend` is signed MIDI bend divided by 8192. These are additional cables, not replacements for normal pitch, vibrato, tone or volume response. Add Slew for smooth modulation. |

## Timing details

Song uses quarter notes from zero. Bar uses the measure index plus its current fraction. Both follow the conductor at the audio sample, not the UI. Note counts quarters since the played attack, including swing. A seek into a sustained note chases the correct clock position. On loop wrap, the score chases the loop start, Song and Bar wrap, and a live key's Note clock keeps its age. A launched clip reads performance from its local cycle while Song and Bar follow the launch performance, not the clip's original location. Each fired note gets its own Note origin.

Pause or seek clears voices. New keys while paused use the existing effects audition beat at the cursor tempo; the ruler stays put. When Play starts, Song and Bar rejoin the transport; held Note clocks continue. A tempo edit retimes future pulses without restarting the clock. Replacing a circuit rebuilds DSP but keeps the note origin and held expression. Like other instruments, oscillators, filter history, held samples and ADSR transients are not reconstructed from before a seek or rebuild. Entering a high pulse can strike immediately. The board shows reference shapes and a neutral C4 probe, not a meter.

Very fast ratios and narrow gates can leave fewer than one sample per pulse. Choose musical divisions appropriate to the sample rate. The original **Steps** and **LFO** remain in Hz; the old rate buttons set a fixed value once. **Beat** remains the stereo FX clock.
