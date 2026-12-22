# Stretch & pitch

Select a recording in **Audio** and choose **Stretch & pitch**. On a small tile it's
**Stretch**, also available in the clip's **…** menu.

- **As is** keeps the exact timing. Enter semitones (including decimals, e.g.
  `-2.13`), step by one, or add an octave. `0` keeps the key.
- **Bars** ends on the specified barline counting forward from the clip start.
  A pickup counts as the first partial bar. **Beats** takes a length in quarters.
  Both fit a steady source to the current tempo map, including ramps. **Seconds**
  makes a uniform change instead.
- In Bars or Beats, drag a hit on the upper waveform to a position on the lower
  beat grid. Drag the foot of the pin to adjust it. Hold Shift to bypass snap,
  double-click to remove one, or use Clear. The pin readout is seconds from the
  start of the audible trim → quarter beats from that same start.
- Try **Music** for chords, vocals and melodic instruments. **Drums** uses
  shorter windows and blends the original, pitch-adjusted attacks into the
  stretched sound. Listen for softer attacks, doubled hits, shifts in vowel
  color and grain in sustained notes, especially at extreme settings. This is
  not a formant-preserving vocal tuner. Modest changes sound best.
- **Hear B** renders locally and loops the edit. Escape during rendering cancels.
  Compare **A** and **B**, then **Keep** (one undo) or **Discard**. The track's
  effects, region gain, fades and varispeed stay editable. Fades are shortened
  only if the clip becomes shorter than the fade. Direction is baked into B.

The result is ordinary audio, **not** a live warp track. If you later change
tempo, it keeps its seconds. Uncut, uniform re-edits can render from the original
instead of accumulating artifacts. After timing pins, tempo warps or trimming,
further edits process the current sound. **Original** auditions the entire
first pre-stretch window as B, at the current start, including its original
direction, speed, gain and fades. This can overlap neighboring clips after a
split. Keep only if that's what you want. Saving the song retains the source.

For the old coupled tape effect, use **Speed** or **Tape fit**: faster is also
higher. Stretch's pitch is relative to what you hear now, including that speed.
Pitch range is ±24 semitones. Duration is ¼–4×, including local segments between
pins and tempo changes. Keep the result inside the project's length and WAV
source limits. Invalid requests leave the current song alone.

## Live clients

`cadence_stretch` takes a fresh `if_revision`. Use `cadence_inspect` to find
the selection, then set `clip` explicitly or omit it for the selected audio.
One of `bars`, `beats`, `seconds` is optional; omit all three for pitch only.
`mode` is `music` by default. CLI examples, with `$REV` from the latest inspect:

```sh
./cadence ctl stretch bars=2 semitones=3 --if-revision "$REV"
./cadence ctl stretch '{"beats":8,"mode":"drums","anchors":[{"seconds":1.365,"beat":2}]}' --if-revision "$REV"
./cadence ctl stretch semitones=-0.18 --if-revision "$REV"
./cadence ctl stretch restore=true --if-revision "$REV"
```

Run one, not all. An accepted render returns `job`, not a completed take.
Read `status` or `inspect` and match `stretch.job`: `rendering` reports
`percent`; `ready` means a new pending B with a **new revision**. A restore
doesn't require DSP and can be ready immediately. `cancel_stretch job=…`
with the current revision cancels your pending render. A changed selection,
intervening edit, recording or manual gesture can cancel it too. On `failed`,
`cancelled`, stale revision or missing job, inspect afresh rather than retrying.
Agent renders never start playback or steal selection. Use `listen side=a` and
`listen side=b`, and leave Keep/Discard to the musician unless authorized.

Run `node crates/bridge/tests/stretch.mjs target/debug/cadence` for an isolated
silent MCP + CLI trip through proposals, export and reopen.
