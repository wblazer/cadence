# Cadence in Blood

Start with the [launcher for your system](../README.md#choose-a-desktop).
You need a Vulkan driver and a recent x86-64 CPU with AVX2. Keep the
downloaded folder together. The window starts `cadence` as its own child.
It does not need a browser, a server you start yourself or an agent.

## Find your way

Press **Space** to play or pause. **Home** rewinds. **Ctrl+P** finds a
command, a track name or a position: try `3.2` for the second beat of bar 3.
Click a track to focus it. **Ctrl+1–5** opens the clip editor, mixer, sound,
automation or history. **Tab** cycles through them. Drag the horizontal
divider to give one side more space.

Scroll over clips to move in time or over names to move through tracks.
**Middle-drag** pans both ways. **Ctrl+scroll** zooms at the pointer;
**Ctrl+Shift+scroll** changes track height. Select a clip and press **Z**
to zoom to it. With the arrangement focused, **0** fits the whole song or
returns to your previous view. In the piano roll or Grid it fits that editor.

## Make a change

- Double-click an empty lane to make a clip. Draw notes in the piano roll.
  On a kit, paint steps. Drag velocity stems for accents. **Ctrl+Z** undoes
  an edit; **Ctrl+Shift+Z** brings it back.
- **K** opens the typing keyboard. Try **A D G** as a chord. **Z/X** change
  octave while it is open, **Shift** plays harder, **Esc** puts it away.
  Press **R** to record and again to stop. Right-click Record for the
  microphone or sound and MIDI devices.
- Drag the top of the ruler to set a loop. Right-click it to select touching
  clips, split at the edges or try repeating or removing that passage.
  **Ctrl+X** dims the selected clips; **Ctrl+V** moves them to the playhead
  on the focused track. **Esc** cancels the cut without losing anything.
- **I** opens Ideas. Try chords, reorder sections in Form, or look through
  Cadenza tools. **J** opens the clip launcher. **Ctrl+G** opens the Grid
  instrument. Search for `Track effects` to find the effects chain.
- Select an audio clip and press **Ctrl+Shift+T** for Takes. Drag the ruler
  to mark a passage. **P** sets up a punch; check the input before starting.
  **Space** stops recording. Click a lane to hear it, drag across it to use
  part of that take, then **Ctrl+Enter** to keep the comp as one edit.

## Try a phrase without a file

Press **I → Sketch a phrase**, or **Ctrl+P** and search `Sketch`. Type or paste
one line of [score cells](score/README.md#writing-one). Try this:

```text
E4:1/2 G4:1/2 D5 B4 G4
```

Start on the bar containing the playhead or step to another with **− / +**.
Choose **2×** and press **Enter**. That’s ten notes in eight beats on a **new**
Linen Tines track, even if a clip was selected. If any tracks are soloed,
the new one joins them. The studio cues the start but doesn’t start playback.
Press **Space**, switch **A / B**, and check **Changes**. Keep B to draw or
move the notes, or discard and reopen Sketch to revise your line.

One line, up to 120 bytes and 64 beats including repeats. The whole phrase
must fit inside the song. Use `.` for a rest and `E3+B3:2!0.65` for a quiet
two-beat chord. Repeats become ordinary notes, not linked patterns. You
need the matching `cadence-notation` helper beside the engine, not an open
score. If a score is linked, only a kept sketch goes into it.

## Play a MIDI keyboard

**Ctrl+I** opens **MIDI & Learn**. You can also right-click Record or
open Sound and MIDI. Scroll inside the card in a small tile. **Panic**
stays at the top on all three tabs. **Esc** closes the card, cancels
listening for a new assignment and releases the agent edit lock.

- **Input:** click **Find inputs**, then **Connect** on your keyboard.
  Leave **Omni** on or choose a performance channel. Mint keys are down;
  lilac keys are sustained. **Follow** plays the selection. **Pin track**
  keeps monitoring that track; select one of its MIDI clips to record.
  **Pin clip** fixes both destinations so you can select another track.
  Check the **Take** name, then press **R** to start and again to finish.
  **Ctrl+Z** undoes the take. Moving the wheels, expression, brightness or
  pressure during a take replaces that clip’s expression pass.
- **Learn:** select the track to control. Click a target and move an
  absolute knob or fader. Click the target again to cancel. The first
  message assigns without changing the sound; move through the displayed
  pickup value to take over. One sweep is one undo. **Manual CC** works
  without hardware: choose a channel and CC, then click the target.
  In silent mode the manual controls appear automatically. Assignments
  ignore the performance filter. Reusing a CC or target replaces its old
  assignment. **Forget** and **Ctrl+Z** remove and restore a mapping.
- **Output:** select the track to send, choose a dedicated channel, then
  **Find outputs** and click a port to start sending. Internal audio still
  plays. **Live thru** adds live keys on that track; avoid feedback.
  Disconnect before switching tracks or channels. Panic on the external
  instrument itself if its cable comes loose.

The song saves pins, filtering and mappings, never permission to connect.
Changing songs drops both ports. Silent mode keeps hardware off. One input,
one output track/channel, one expression pass per clip; no MPE, relative
encoders, clock or SysEx. See [MIDI performance](../docs/midi-performance.md)
for controller details and API examples.

## Try an edit across repeats

In a clip with a recurring phrase, click **Repeats** beside the piano roll
tabs. Choose the length of the first phrase, then **Link repeats**. Change
one note. Select that repeat and the change you want to carry, then click
**Try in others**. Compare B with your original. Check the exceptions:
a note that would collide or overwrite a local change can stay as it was.
Nothing propagates automatically. Links last only for this session; kept
edits save as ordinary notes. If the strip does not fit, widen the window
and drag the divider up.

## Keep control

When an idea or agent edit is offered as B, switch between A and B to hear
it against your song. **Changes** opens the comparison. Its loop previews
a passage, not necessarily everything that changed. **Keep B** accepts it
as one undoable change. Discarding a proposal is permanent.

**Ctrl+S** saves a native project. **Ctrl+E** exports. The song menu also
opens projects, imports audio and MIDI, and connects an agent. A live
[score file](score/README.md) is an optional experiment, not a requirement
for editing or MCP. Try it on a copy. Keep the `.score` and its
`.score.cadence` companion together; save the native project separately.

## Drop files from your desktop

Drag a local file onto the window on Wayland or X11. Drop a `.cadence`
or `.score` to open it with the usual save prompt, or a `.cadenza` to
read the tool before deciding whether to add it. Dropping never runs a tool.
Drop one WAV, FLAC, MP3, Ogg, AIFF or MIDI file to import at the playhead.
Drop several together, or drop into Import, to choose one from **Dropped
files** and set its start position. To reconnect missing audio, drop one
matching recording at a time.

Use a file manager that offers local file URIs (`text/uri-list`), not
a browser link, folder or text selection. Drop songs, scores and tools one
at a time. Lists are limited to 128 files and 64 KiB; for other sources
or larger selections use Open or Import.

For building and testing, see [Blood on Linux](platform/README.md).
