# Cadence Native

Start with the [launcher for your system](studio/README.md#run-on-linux).
You need a Vulkan driver and a recent x86-64 CPU with AVX2. Keep the
downloaded folder together. The window starts `cadence-studio` as its own child.
It does not need a browser, a server you start yourself or an agent.

## Find your way

Press **Space** to play or pause. **Home** rewinds. **Ctrl+P** finds a
command, a track name or a position: try `3.2` for the second beat of bar 3.
Click a track to focus it. **Ctrl+1–5** opens the clip editor, mixer, sound,
automation or history. **Tab** and **Shift+Tab** move focus between controls.
**Enter** activates the focused button. Space stays on playback, except when
typing in a text field. **Esc** closes a popover
or leaves keyboard focus. Drag the horizontal
divider to give one side more space.

**Help → Status hints** turns the hover descriptions at the bottom of the
window on or off without changing tooltips. Hints start on. Cadence remembers
your choice in `preferences.json` in your [profile](studio/README.md#run-on-linux)
(`$CADENCE_HOME`), not in the song.

Scroll over clips to move in time or over names to move through tracks.
**Middle-drag** pans both ways. **Ctrl+scroll** zooms at the pointer;
**Ctrl+Shift+scroll** changes track height. Select a clip and press **Z**
to zoom to it. With the arrangement focused, **0** fits the whole song or
returns to your previous view. In the piano roll or Grid it fits that editor.

## Track controls

The dials beside the piano roll control the **track**, not just the selected
clip. For example, turn **Reverb** there or in **Mixer** to send more of the
track to the reverb. To change it over time, draw on the **Reverb** lane in
**Automation**. A lane replaces the fixed setting until you clear it.

The nine lanes are **Volume**, **Pan**, **Tone**, **Resonance**, **Morph**,
**Motion**, **Width**, **Reverb** and **Delay**. In Mixer, the horizontal
slider under each track name is **Pan**: `L` means left, `R` means right.
When **Volume** is automated, the fader adjusts **Trim** instead. This raises
or lowers the whole track without moving any points.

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
- **I** opens Ideas. **J** opens [Jam](#jam). **Ctrl+G** opens the Grid
  instrument. Search for `Track effects` to find the effects chain.
- Select an audio clip and press **Ctrl+Shift+T** for Takes. Drag the ruler
  to mark a passage. **P** sets up a punch; check the input before starting.
  **Space** stops recording. Click a lane to hear it, drag across it to use
  part of that take, then **Ctrl+Enter** to keep the comp as one edit.

## Ideas

Press **I** or click **Ideas**. These are built-in musical rules, not a
request to an agent. **Play** starts from the edit. **Undo** removes it
in one step. Close the card to edit the notes or choose a different clip.

- **Create** starts a loop in an empty song. Select a MIDI clip for a
  reply on a new track, or audio to transcribe a melody. To continue a
  song, drag the ruler to mark the source range. The variation uses
  audible MIDI parts, up to 32 beats, in the next free space.
- **Chords** fits a progression to a clip or the loop range. Pick a slot,
  then a chord to hear it and fill the slot. Add it on a new track.
- **Edit clip** opens settings for a built-in edit or a custom Cadenza
  script. Review its target before applying.
- **Arrange** moves, repeats or removes sections. Play buttons start from
  the original song. Only **Apply order to song** changes the arrangement.

## Jam

Press **J** in the arrangement or click **Jam** (in the piano roll, J plays
a note). Click a pad to play one clip or a bar name to play a column
(a scene). Click again to stop. The square marks a playing pad; a clock
marks a cue. The position beside **Jam** shows when the next cue lands.
Click a queued pad or scene to cancel it, or Shift-click to play now.

**Space** stops or resumes the jam. **Back to song** or **Esc** leaves
without changing the song, at the position where you left it.

- **Arrows** move between pads. **Enter** toggles the pad, **Shift+Enter**
  the scene. **1–9** toggle scenes. Add **Alt** for immediate changes.
- **Q** cycles launch timing. **O** toggles one-shot playback.
  **P** pins the playing pads as a temporary scene.
- **Delete** or **Backspace** stops a track, **0** silences all tracks on
  the grid. Add **Shift** to silence them now.
- **Write jam…** pauses for review. **Replace arrangement** makes a new
  History version with just the performance, as editable clips. The keyboard
  equivalent is **Ctrl+Shift+J** to review, then **Ctrl+Shift+J** to confirm.
  **Back to full song** returns to the version before Jam. The jam remains
  in History. Save separate copies to keep both outside this profile.

## Try a phrase without a file

Press **I → Type a phrase**, or **Ctrl+P** and search `Sketch`. Type or paste
one line of [score cells](score/README.md#writing-one). Try this:

```text
E4:1/2 G4:1/2 D5 B4 G4
```

Start on the bar containing the playhead or step to another with **− / +**.
Choose **2×** and press **Enter**. That’s ten notes in eight beats on a **new**
Linen Tines track, even if a clip was selected. If any tracks are soloed,
the new one joins them. Press **Space** to listen. Draw or move the notes
in the piano roll, or undo and reopen Sketch to revise your line.

One line, up to 120 bytes and 64 beats including repeats. The whole phrase
must fit inside the song. Use `.` for a rest and `E3+B3:2!0.65` for a quiet
two-beat chord. Repeats become ordinary notes, not linked patterns. You
don’t need to open a score.

## Play a MIDI keyboard

**Ctrl+I** opens **MIDI & Learn**. You can also right-click Record or
open Sound and MIDI. Scroll inside the card in a small tile. **Panic**
stays at the top on all three tabs. **Esc** closes the card, cancels
listening for a new assignment.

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
encoders, clock or SysEx. See [MIDI performance](midi/README.md) for details.

## Try an edit across repeats

In a clip with a recurring phrase, click **Repeats** in the piano roll
tools, next to Edit. Choose the length of the first phrase, then **Link repeats**. Change
one note. Select that repeat and the change you want to carry, then click
**Apply to others**. Check the exceptions:
a note that would collide or overwrite a local change can stay as it was.
Nothing propagates automatically. Links stay in your private history;
edits save as ordinary notes. If the strip does not fit, widen the window
and drag the divider up.

## Keep control

Agent and hand edits share **History** (**Ctrl+5**). Select a version to
restore it, then click **Return** to go back. Editing after Undo makes a
new branch without discarding the old one. Name a checkpoint to find it
again. For a permanent copy, restore that version and use **Save As**.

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

For building and testing, see [Cadence Native](studio/README.md).

## Editor layout

Use `controls.blood` for faces, sizing and interaction colors. Dimensions
are logical pixels. Use 24 for compact strips, 28 for dense controls, 32
for the transport and regular controls, and 36 for dialog actions. For
fixed slots, `control_box` centers the largest fitting face and leaves
the full hit area intact. The smallest slots shrink with their host row.
The top bar keeps a 32 px baseline. As it narrows, whole groups leave in the
order set by `top_plan` and never return at a smaller width. The status
strip uses 24 px controls.

Space within groups by 4, pad by 8, use 12 for gutters and 16 between
groups. Radii are 4 for compact controls, 6 for regular controls and 8 for
cards. Control type runs from 11.5 for captions through 12 and 12.5 for
labels, 14 for titles and 16 for readouts. Musical scales and diagrams
use their own geometry.

Use a solid face for a primary action, a bordered button for a secondary
action and a ghost for a toolbar action, with or without an icon. A ghost
never gains a border on hover. Use `segment_track` followed by contiguous
`segment_cell` calls in visual order for one-of-many choices. Selection
owns the shared edges. Keyboard focus is separate from selection.
