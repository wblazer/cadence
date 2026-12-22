# Arrange a phrase across tracks

The shared selection has one editor anchor (`selection.clip`) and a list of
highlighted timeline items (`selection.clips`, anchor first). An empty list
means no timeline selection, even when the editor shows a clip. Check both the
list and the revision before acting. Changing the selection does not change
the revision. Don't take over the musician's selection without permission.

## By hand

* Ctrl-click toggles clips, Shift-click reaches from the anchor to a clip in
  another lane. Ctrl-drag a box anywhere, even over existing clips. Hold Shift
  too to add a box. Hold near an edge to scroll; Esc cancels a drag.
* Drag a selected clip to move the phrase, Alt-drag to copy it. The earliest
  onset and outer tracks limit the whole group, so nothing gets left behind.
  Shift at the start uses the finer grid. Hold Ctrl **after** grabbing to
  temporarily release snap, or press N with clip focus to toggle free timing.
* Ctrl+A selects all clips with timeline focus; in the piano roll it selects
  notes. Arrow keys nudge the group by grid step or track, Alt+Left/Right
  moves by an eighth of a grid step, Shift+Left/Right changes lengths.
  M mutes the selection (again to unmute), Delete removes it.
* Ctrl+D repeats the whole span, Ctrl+B splits every crossing clip at the
  playhead, Ctrl+L loops the selection. Ctrl+C/X copies or cuts to the
  studio's internal clipboard. Ctrl+V puts the first onset at the playhead.
  Select another track header to use that lane for the top row.
* Drag the ruler to mark a loop. Right-click a gap or open the clip count
  menu. **Select touching** includes whole clips. **Isolate loop** first
  cuts at both boundaries across all tracks, then selects only the inside.
  Track automation remains where it was. On a constant clock **Repeat time**
  and **Remove time** ripple the entire score including automation in take B.
  Compare before keeping it; these actions reset the loop to the whole song.
* Drag a track header up or down to reorder the whole strip. Its clips,
  automation, instruments and effects stay attached.

## From a client

Inspect first. Replace these IDs with current ones. `cadence_select_clips`
accepts `{"clips":[42,81],"anchor":81}`; `{"clips":[]}` clears timeline
focus. Read `cadence_describe` with `operation:"arrange"` for the full edit
schema. Use a single `arrange` op for the whole group in `cadence_propose`,
not a sequence of separate commands. For example:

```json
{
  "if_revision": 123,
  "label": "Double the answer on the two lanes below",
  "edits": [
    {"op":"arrange","clips":[81,42],"action":{"kind":"duplicate","beats":8,"rows":2}}
  ]
}
```

`move` accepts signed `beats` and `rows` (positive means later and down).
`paste` copies from live IDs to absolute `beat` and top `track` ID; it never
reads the system clipboard. `resize` uses a signed `beats` delta. `mute` takes
`muted:true` or `false`. `delete` removes the clips. `split` takes a `beat`
and ignores clips that don't cross it. `isolate` takes `start` and `end` and
cuts the listed clips at those boundaries. For `duplicate` and `paste`,
`created.clips` follows the input order. Timing is in quarter-note beats.
Moving audio keeps source seconds, playback rate, direction and fade shape;
the new length in beats may change with tempo. Moving clips never moves a
track automation lane. To repeat or remove time including automation, use
`cadence_form` with ordered source blocks, just like the native range menu.

Invalid IDs, impossible moves and unavailable source material reject the
entire operation. A pending take must be resolved before more group edits.
Leave the choice of Keep or Discard with the musician.
