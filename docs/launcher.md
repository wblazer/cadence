# Play the clip launcher

Open **Ctrl+P → Clip launcher** or **Songbook → Clip launcher**. The timeline
pauses. Opening the page doesn't play a clip or open an input device. The title
and clock now belong to the jam; **Timeline** returns to the old position, paused.

1. Click a drum pad. The jam begins at beat zero. Add a bass pad; its amber
   clock shows where it will enter. Click a queued pad again to cancel it.
2. The row is a track. One pad plays per track. A green pad shows the current
   cycle. The square beside a track stops it on the grid. Empty pads also stop.
   A grey pad may be muted, soloed out, empty or missing a source.
3. Launch a numbered column to replace the whole lineup, stopping empty rows.
   Clip starts on the timeline make the columns, even off the bar. Stacked
   clips get separate columns. **Pin mix** puts the combination you hear now
   in a new column for this jam. It won't pick up a cue that hasn't fired yet.
4. Change **Loop** to **Once** to throw in a fill. Click a playing pad to
   retrigger it. **Stop all** leaves the clock running, useful for a rest.
   The strip below the pads shows the arrangement taking shape.
5. **Finish** closes the log on the grid. **End now** cuts sooner. Use − and +
   to shorten the end by bars. **Make take B** puts the performance on the
   timeline for comparison. This is a replacement arrangement, not an overdub.
   **Keep** gives you editable notes and regions in one Undo. **Discard** keeps
   the original. Save As a new name to keep both songs on disk.

The launcher logs clip choices from the first launch, not microphone audio,
keypresses or a stereo print. **Timeline** asks before abandoning a jam.
Pinned mixes and uncommitted moves last only until you leave. To change the
pad bank, edit the original clips on the timeline before starting the next jam.

## Play without a mouse

| Keys | Action |
| --- | --- |
| Arrows, Enter | Move the outline, then launch the pad |
| Shift+Enter, 1–9 | Launch the focused column or a numbered scene |
| Alt+Enter | Launch immediately |
| Backspace, Shift+Backspace | Stop this track on the grid or now |
| 0, C | Stop all, cancel pending track changes |
| Q, O, M | Change grid, toggle one-shot, pin the mix |
| Space, Shift+Space | Finish on the grid or immediately |
| Esc | Return to the timeline; Esc again cancels a discard prompt |

Scroll to reach more tracks, Shift+scroll for more scenes. The grid cycles
through **1 bar → 2 bars → Now → ½ pulse → Pulse**. In 7/8 a pulse is an
eighth, not a quarter. New meter events start a bar. Now means the next audio
block. Other grids take effect at the next boundary after the audio thread
receives the gesture. New cues replace only the pending changes on their tracks.

## What is captured

The jam follows the original conductor, automation, sound and mix from beat
zero, ignoring the timeline loop. MIDI repeats in musical beats, including
fractional lengths. Audio repeats in source seconds, preserving rate, reverse,
trim and fades. It does not automatically stretch to a new tempo. One-shots
end at their natural length. A switch releases held notes; drum hits and
effect tails can ring out. A performance is an editable score, not a promise
of identical samples from randomized voices. Fragments shorter than a valid
note, region or source frame at the cut are omitted.

Normal song limits apply to the result. If the loops expand past them, shorten
the end in review. Embedded clips don't need disk reservations. For file-backed
clips, Cadence reserves the rolling and loop reads, including cues and
incoming replacements. A cold scene waits for its opening pages **before**
it is scheduled; existing parts keep playing. Now means the first ready
block, and a grid cue uses the next boundary when ready. Cue early to hit
a particular bar. If the scene needs more disk buffers, can't be read or
is still cold after half a second of output, the whole gesture is declined.
Stop or cancel some file-backed parts and try again. The jam ends at
the song format's maximum beat. A pending A/B, recording or hand edit must
finish before opening the launcher.

## Live bridge

Start with `cadence ctl launcher` or the read-only MCP tool `cadence_launcher`.
It returns the document revision and a separate launcher generation, plus
paginated `pads`, `scene_list` and `track_list`. Clip and track IDs are stable;
scenes are one-based for this jam. Never start playback without permission.

```sh
cadence ctl launcher
cadence ctl launch generation=0 'action={"kind":"open"}' --if-revision 7
cadence ctl launch generation=1 'action={"kind":"fire","clips":[101]}' --if-revision 7
cadence ctl launch generation=2 'action={"kind":"scene","scene":2,"grid":"bar"}' --if-revision 7
cadence ctl launcher
```

Substitute the observed revision, generation and IDs. Each successful action
returns the new generation. Poll the read-only tool for the actual playing
and queued beats after `awaiting_audio` clears. A rise in `declined_moves`
means a batch was declined and none of its changes took effect. Check
`last_decline` for the reason. `audio_cache_bytes` describes the prepared
region page budget, not resident memory; `audio_track_limit` is null.
`fire` accepts one clip ID per
track; `replace:true` stops other tracks. Both `fire` and `scene` accept
`once:true`. Use `grid` to change the default or pass `grid` with a cue.
`stop` and `cancel` take an optional track ID; omit it for all. `snapshot`
pins the mix. After `finish` wait for phase `review` before `take` (optionally
pass a shorter absolute `end` beat). Let the musician decide Keep or Discard.
`restart` erases a finished performance. `back` needs `discard:true` to abandon
a performance. Reinspect on any stale generation or revision; a musician's
hand takes priority. Ordinary play, seek, song edits and recording are locked
while the launcher owns playback. Offline listen still renders the document.

To propose a sequence without touching playback, use a single `launch_take`
edit with absolute run boundaries. See `cadence ctl describe launch_take`.
