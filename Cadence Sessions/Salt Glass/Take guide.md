# Punch and comp audio

Select a **lead audio clip** in the arrangement. Its track stays in charge of automation, effects and routing. Open **Takes** in the audio toolbar, **… → Punch & comp takes**, or **Ctrl P → Punch**. Merely opening this window, previewing audio, importing, loading a song and agent commands never open a microphone.

## Try it without recording

1. Import the lead and the other performances as audio clips. For the included *Salt Glass* session, select **Glass flute**; Brass and Ice keys are already in the stack.
2. Drag the **Mark** ruler across the chorus, or click a bar. **Loop** uses the intersection with your song loop, **All** marks the whole lead. Snap follows the piano-roll grid. Hold Shift for free timing. **Zoom** fills the panel with the marked section.
3. **+ Clip** adds an existing performance. Match its first sample to the punch-in point or use its position **As arranged**. **Mute source** silences the whole donor clip to avoid doubling; turn it off to leave the original playing. Its region gain, direction, fades and speed come with it, not the source track's processing. Other overlapping clips keep playing.
4. Click the left-side play buttons to hear the lead, any pass or the current **Comp**. Playback loops the mark. Switch lanes while playing to compare in place. **Mix** toggles track solo; **Context** adds a beat on both sides. Space starts the comp or stops playback.
5. Drag along a take to paint a phrase. Drag along **Lead** to restore that part. **Use range** paints the selected take across the mark, restricted to available material. Slide a white seam on **Comp** to move the cut. The fade controls set a smooth, complementary crossfade across the stack. Nudge a selected take in ±1 or ±10 ms steps if it was early or late.
6. Ctrl Z or the undo arrow backs up a draft edit. **Keep comp** commits the whole draft, including source mutes, in one song Undo. **Bank takes** saves the passes without painting any phrases and leaves the lead playing. Save normally. Reopen **Takes** to change the selection again.

For a regular audio clip (for example before Melody extraction or independent stretching), reopen a kept comp and choose **Print**. With no phrases painted, this prints the lead. The dry bounce includes region gain and fades, not track processing. It lands on the same channel and the editable stack is muted underneath. Use the overlapping-clips picker under **…** to reach that stack again, or Undo the print. Sampler keys continue to play their assigned **source**, not a flattened arrangement.

## Record against the song

Use headphones. Choose an unmuted lead, mark the repair and select **Punch…**. For a first performance on a new track, use **Play & record → Record audio** as usual, then select the resulting clip.

- **Punch once** stops automatically after the out point. **Loop passes** repeats the backing and keeps the input continuous; Space or **Stop** finishes. The lead drops out in the marked area, not the other parts.
- **Count 1 bar** plays a click for one local measure at the punch-in tempo before the song runs. **Pre-roll + click** plays from the preceding bar, with the lead audible up to the mark and a click throughout; at the first bar it counts instead. **No lead-in** plays immediately. **Click** can keep time during the passes. None of these temporary settings changes the saved loop or metronome.
- Only **Start recording** opens input. No software monitoring. The display shows countdown, pass progress, stereo levels and elapsed time. **Set aside** stops and closes input. The archive is one WAV under Imports, including lead-in and partial material. Each pass in the stack references its own window, not a copy of the entire file.
- Paint the best phrases or keep the stack to decide later. Add another set of passes before committing if needed; starting a new batch preserves previous selections but collecting it resets the draft undo arrow. Failed input or a dropped block ends capture rather than joining separated fragments; review the contiguous prefix. A tail under 40 ms stays only in the archive. If writing fails, check Imports for the last complete checkpoint. Abrupt termination may lose the most recent uncheckpointed audio.

The punch range must span at least 100 ms. Capture uses the same PCM/WAV, memory and media rules as [ordinary recording](../Desk%20guide.md#connect-and-record). Keep the adjacent media folder with a saved song. Launch alignment uses driver-reported capture and playback timestamps at the first blocks; reported latency, device clock drift, dropout or plug-in delay can still require nudging. No device calibration is implied.

## Source and seam behavior

The conductor converts the marked beats to seconds; positions in the saved stack are anchored to the lead's **source seconds**, not a copy of the original BPM. Trim, slip, speed, direction, moving, splitting, duplicating, clipboard copy and Form cuts retain the non-destructive stack. New tempo maps move the starting beats without time-stretching recorded PCM. Edits cannot silently replace a stacked lead with unrelated media. Nested stacks aren't takes: print before stacking another comp.

An outer crossfade lives **inside** the chosen phrase, so the original stays untouched outside. Between adjacent takes, the transition uses both takes' available handles and fits short phrases automatically. Where there is no usable overlap, a short dip through zero avoids a hard splice. A positive nudge moves the source later while keeping phrase boundaries fixed, clipping them to the remaining source; an edit that would erase a selection is refused.

## Agents

Inspect status and clip IDs. Use `cadence_takes` / `ctl takes clip=42` with the observed revision. Lane 0 means the original; lanes 1…N are in append order. `visible` is an absolute project-beat interval or null when hidden by trim. Page both arrays via `offset` and `limit` (1–256; default 48); stop at `next_offset: null`. The raw stack in `clip` uses source seconds, **not** the beats accepted by edits. A musician's in-progress draft is locked; status reports the editor and the revisioned project remains unchanged.

Use **propose**, not direct edit. Replace example IDs and revision:

```json
{
  "if_revision": 123,
  "command": {
    "op": "propose",
    "label": "Try the second ending",
    "edits": [
      {"op":"comp","clip":42,"action":{"kind":"add","take":77,"at":8,"mute":true}},
      {"op":"comp","clip":42,"action":{"kind":"pick","lane":1,"start":9,"end":11}},
      {"op":"comp","clip":42,"action":{"kind":"blend","ms":12}}
    ]
  }
}
```

Omit `at` for timeline alignment. `mute` defaults to false. Pick lane 0 to undo part of an earlier choice. `{"kind":"nudge","lane":1,"ms":-5}` moves a pass earlier. Use `listen` on sides A and B without changing the musician's playback, then follow the normal compare / keep / discard flow. No proposal operation opens input or initiates recording.
