# Play a MIDI instrument

1. Select a MIDI clip, then open **Ctrl+I → MIDI & Learn → Input**.
   Click **Find inputs**, then your keyboard. Play a note. The strip shows
   the last channel, note and velocity. Scanning alone does not connect.
2. Leave **Omni** on, or choose one performance channel (1–16). Press
   **Pin here** to keep playing and recording that track and clip while you
   inspect the rest of your arrangement. **Follow** returns to selection.
   Pinning a track without a MIDI clip is fine for monitoring; choose a
   clip there to record. A clip moved to another track loses its pin.
3. **R** starts a looping note take; **R** again commits it as one undo.
   **Ctrl+I → Snap keys** controls note timing. Sustain extends notes to
   pedal-up. Moving the pitch wheel (±2 semitones), modulation wheel (CC1
   vibrato), expression (CC11 level), brightness (CC74) or channel pressure
   (tone) records a new clip-wide expression pass, replacing the previous
   one. If you don't touch those controls, the previous pass is kept.
   **Clear expression** leaves the notes alone. MIDI file import and export
   carry these gestures; sustain is printed into note lengths.

## Shape one phrase without a controller

In the **Piano roll**, use **MIDI** under **Vel**. A part with performance
data already shows the lane tabs; a colored dot means that control moves.
The chosen lane stays open across parts and A/B. Click **Velocity** to return.
On a drum part, switch **Steps** to **Piano roll** first. Choose:

| Clip lane | What you hear on the built-in voice | Rest |
| --- | --- | --- |
| Velocity | Attack of each note | Per note |
| Pitch bend | Down or up two semitones; the center line is in tune | 0 |
| Mod · CC1 | Vibrato | 0 |
| Expression · CC11 | Level | 127 |
| Brightness · CC74 | Darker or brighter tone | 64 |
| Pressure | Channel pressure opens the tone | 0 |

Try a scoop: choose **Pitch bend**, then Shift-drag from −1 st just at the
attack to 0 a little later. Play the phrase. **Ctrl+Z** removes the entire
gesture, **Ctrl+Shift+Z** brings it back. Each controller affects the entire
clip, even with a note selection. To shape the whole track instead, use
**Automation**. That panel keeps its own parameter (Volume, Pan, Tone, etc.)
and shares the arrangement's zoom, pan and Follow. It does not write MIDI.

- **Draw** over a passage in either direction. Backtrack to repaint a section
  without lifting. **Line** or **Shift-drag** draws a straight ramp. Both
  replace only the swept span. A click paints one grid cell, or a small dab
  when free. With **Erase**, drag to restore the controller default or track
  knob value in just that span. Right-drag also erases. The bin clears just
  the chosen lane, not notes or the other controllers.
- **Point** adds or moves an event. Right-click an event to remove it.
  MIDI holds to the next change of **that control**, or the end of the part.
  Other controller events do not interrupt that hold. Track automation
  connects points linearly and holds at both ends. To keep the surroundings
  fixed, use Draw or Line instead of moving a point.
- Hover to read the stored value, local quarter beat and song position.
  While drawing the readout follows the pen. **Ctrl-drag** an event up/down
  to fine-tune without moving it in time: one raw pitch unit per pixel,
  one CC step per three pixels. **Escape** cancels a drag.
- **Free** or the fraction switches snapping; right-click it for grid size.
  The pencil starts free, other tools start snapped. **Alt** at press
  temporarily bypasses the grid. Scroll or middle-drag to pan, Ctrl-wheel
  or pinch to zoom at the pointer. In the roll, **Fit** frames the part.
- **Vel** still expands velocity. Drag a stem, Ctrl for finer movement,
  Alt to level a group. Shift-drag draws across the selected attacks or,
  without a selection, across all attacks crossed.

## Teach a fader

Select a track. In **MIDI Learn**, click a control, then move a hardware knob
or fader. The first movement assigns it without changing your sound. Move
through the current value to pick it up. The mapping follows that track by
ID, not the current selection. One sweep is one undo. Existing automation,
a pending comparison, hand edits and recording take priority. Learned CCs
are independent of the performance channel and override their usual gesture.

**Manual CC** works without gear. Set channel and controller, then click the
target. CC64 (sustain) and channel-mode messages are reserved. Reassigning a
source or target replaces its previous mapping. **Forget** removes a mapping.
These edits are undoable and saved with this song only.

## Drive an external instrument

Select the track to send, then choose **Output**, a destination channel,
**Find outputs** and a port. This starts sending that track's playback;
the internal sound still plays. Use a dedicated channel. **Live thru** adds
live keys on that track; avoid hardware loops. The connection follows the
track through selection changes. Disconnect before changing track or channel.
**Panic** releases held keys and sends pedal up, all notes off and all sound
off on the connected channel. If a cable goes away, use the instrument's own
panic if necessary, reconnect it, refresh, then choose the port again.

Connections are never saved or reopened automatically. Switching songs closes
both ports. Silent mode keeps hardware disabled. One input and one output
are supported, with one sounding live key per track/pitch. Expression is a
single lane per clip and output is one MIDI channel; avoid overlapping
incompatible gestures. There is no MPE, relative encoder mode, program change,
external transport sync, MIDI clock or SysEx transmission to gear.

## Live API

Read `transport.midi` in status or inspect: connection state, monitor track,
record clip, pedal channels, activity and saved setup. `view.roll.controller`
is the open controller, or null for velocity. `clip` without a page includes
the whole performance. For dense parts use `inspect {clip,offset,limit}` or
pass `offset` or `limit` to `clip` (48 by default, 1–256). Paging happens
before IPC. Notes and performance use the same zero-based offset, but
`next_offset` can be null while `performance_next_offset` still has more.
Use `performance_total` when present. An offset is an **array index**, not a
beat. Pin the clip ID and `if_revision` through all reads and writes. Recheck
the selection and A/B side; either can change without a new revision. Finish
the comparison before another hand gesture or `performance_range` write:
both are blocked on A as well as B. Reread the page after Keep or Discard.
Use ordinary revision-guarded edits or a proposal:

```json
[
  {"op":"midi_route","channel":3,"track":1,"clip":2},
  {"op":"midi_learn","channel":1,"cc":22,"track":1,"param":"tone"},
  {"op":"performance","clip":2,"points":[
    {"beat":0,"state":{"bend":4096,"expression":100}},
    {"beat":1,"state":{}}
  ]}
]
```

The routing edit replaces the route: omit channel for Omni, omit track and
clip to follow selection. Omit both track and param from a learning edit
to forget its channel/CC. Expression points are strictly ordered, clip-relative
quarter beats. Each is a full snapshot, not a delta: defaults are bend 0
(range −8192…8191), modulation 0, expression 127, brightness 64 and pressure 0
(7-bit). Empty points clear the performance. These operations never open a
port. Playback, previews and live notes can reach already connected gear;
ask the musician before acting.

For one field use **`performance_range`**, not a full `performance` edit
made from a single page. This is also the operation behind hand drawing:

```json
{"op":"performance_range","clip":2,"controller":"bend","start":1,"end":2,
 "points":[{"beat":1,"value":-4096},{"beat":1.5,"value":-2048}]}
```

This holds −1 semitone, then −½, returning to the original bend at beat 2.
The half-open interval `[start,end)` and **all** points are relative to the
start of the clip, not the page or song. First point at `start`, then strictly
increasing before `end`; empty points restore this controller's default just
in that interval. Use `bend` (4096 units per semitone), `modulation`,
`expression`, `brightness` or `pressure` with integer values in the ranges
above. Cadence merges the changes with the other fields at each instant.
MIDI is stepped; the pencil and line produce intermediate steps. Export
rounds times to the 960-tick grid. `automate` is different: replace an entire
track parameter curve in project beats; its values interpolate linearly.
