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
record clip, pedal channels, activity and saved setup. `clip` includes the
whole performance; compact clip inspection pages it with the note offset
and limit, returning `performance_total` and `performance_next_offset`.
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
