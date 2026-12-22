# Cadence desk guide

**Ctrl+P** finds actions, tracks and clips. Try `tempo`, `punch` or `launcher`. **Space** plays and stops. **Ctrl+Z** undoes a gesture or a kept take. **Esc** backs out of a gesture or dialog. Save your current song before opening another one.

In a narrow tile, click the **song title**. Songbook puts **Audio**, **MIDI**, **Find**, **Help** and **Clip launcher** in one place. To learn how to move in your current view, press **Ctrl+P**, type `pan` and open **Pan, scroll & zoom**.

## Move around

| Where | What to do |
|---|---|
| On the arrangement, even over a clip | Hold the middle button and drag to pan in both directions. Scroll to move through time. |
| Over track names | Scroll to move through tracks. Shift+scroll moves through time. |
| Over the passage you want | Ctrl+scroll to zoom around the pointer. Press **0** to fit the song and again to go back. Use **Follow** to return to the moving playhead. |
| In the piano roll | Middle-drag to move, Ctrl+scroll to zoom in time. Over the keys, scroll to change pitch range and Ctrl+scroll to zoom pitch. The roll has its own Fit and Follow. |
| At the top right | Drag **Master** to change level. **Peak** shows the signal; it isn’t another control. The Mixer has a master fader too. |

When the whole song fits, the wheel can scroll hidden tracks instead. Zoom into a phrase or press **Back** to pan through time again. Panning turns Follow off. You can also drag the overview below the clips, drag its edges to zoom, or Shift+click there to seek.

## Make changes by hand

- **Arrangement:** Ctrl+drag a box to select clips on several tracks. Move the group, or Alt+drag to copy. Try **N** to toggle snap.
- **Notes:** Click to add, drag to set length, right-click to erase. Shift+drag a selection box. Move one of the selected notes to move the group. Hold Ctrl when starting a drag to bypass snap. **Guides** can show another overlapping part behind the notes.
- **Dynamics:** In the velocity lane, Shift+drag a line across notes for a crescendo or fade. Select the notes first to leave other attacks alone.
- **Controllers:** In the piano roll, choose pitch bend, modulation, expression, brightness or pressure. If the tabs aren’t visible, click **MIDI** under the piano keys. **Draw** paints; **Line** ramps; **Point** adjusts one change. Ctrl+drag a point vertically to fine-tune without moving it in time. **Erase** resets that control, not the rest of the performance. These changes apply to the clip, not just one key.
- **Automation:** This panel changes the track in song time. It shares the arrangement’s view. Use the same tools for a filter sweep or pan. One Undo removes a whole stroke.
- **Time:** Click the arrow beside **BPM**. Set a point at a beat or type `#3` for bar three. A ramp leads *into* its destination. Notes follow the beat; a recording starts on the beat but plays in seconds.
- **Audio:** **Tape fit** changes duration and pitch together. **Stretch & pitch** separates them. Pin the attack you need on the grid, then hear B. The result is rendered audio. A later tempo change won’t stretch it again. For a stack of takes, print the comp first.

## Design a sound you can play

On a blank instrument track, press **Ctrl+G**. In **Starting points** on the right, choose **Starling → Try as take B**. In a narrow window choose **Sounds → Starling → Try B**. Press **Keep**. Hold a chord or click **C4** for a short audition. Select the numbered buttons below the wiring to jump to a module.

**Phase** is the clock. **Song** follows the transport, **Bar** stretches a cycle to the current measure, and **Note** restarts for each key. **Lane** turns those cycles into pitches or accents. **Pulse** spreads hits across steps. A **Control** can route a wheel, pressure, brightness, expression or bend into the circuit. Try **Undertow** to hear triplets restart as you play different keys.

## Connect and record

Press **Ctrl+I**. **Audio setup** chooses output, rate, buffer and recording channels. Start with the normal buffer. Try Live to reduce latency; if you hear gaps, try Mix. Compare the actual block size with the request. The displayed duration is one block, not a measurement of round-trip latency.

**MIDI & Learn** selects a keyboard or controller. Pin the track or clip if you want to keep playing it while working elsewhere. **R** records notes. Use Learn to bind a control. A mapped knob may have to pass through the current setting before it moves the sound. Reconnect hardware deliberately after changing songs.

**Record audio** starts a new performance. To repair an existing part, select a lead audio clip and open **Takes**. Mark the repair and choose **Punch** for a single pass or a loop. Listen on headphones. The level check is temporary and doesn’t feed the mic to the speakers. **Set aside** retains the captured WAV in Imports.

## Work with an agent

Open **Ctrl+Shift+A**. Copy the connection from the specific studio window you want to control. Use a trusted MCP client: it can edit your song and transport. No model account is bundled. An agent connected to the wrong window can still appear online. In OpenCode, ask it to call `studio_cadence_inspect {}` and check the song and selection before editing.

An example task:

> Inspect the live song. Tell me which phrase I have selected and where the gaps are in the next two bars. Propose a B with a quiet answering part in the rests. Preserve my notes and the tempo map. Leave playback, Keep and saving to me.

**Hear** compares the two versions. **Keep** commits B even if you’re listening to A. **Discard** leaves A. A hand edit or recording can lock out remote changes; don’t have the agent force a retry with a stale revision.

Musical tools (`.cadenza`) and native plug-ins are different. A Cadenza tool makes reviewable score changes; the kept music travels without it. A `.clap` or `.vst3` device is executable code. Use **Sound → Plug-ins**, check its source and only approve trusted builds. The Linux host uses Cadence’s controls, not vendor windows. It supports self-contained mono/stereo devices on source tracks, not every plug-in or preset. Print important parts before sharing.

## Keep the song portable

Use **Ctrl+Shift+S** to save a new copy. If a `.media` folder appears beside the `.cadence` file, move or zip **both together**. Keep recordings until you’ve reopened the copy. A missing-file warning means you should relink the matching source before relying on a bounce.

**Print** gives you an editable recording inside the song. There are two versions:

- **Takes → Print** makes a plain audio clip from your comp, before track processing. The editable stack stays muted.
- **Ctrl+P → Print track to audio** records the whole source track, including its synth and native plug-ins. The FX Grid, built-in inserts, mixer, sends and sidechains stay live. Use **Return to source** to switch back. Each track keeps its own edits. Reprint after changing notes, sound or timing. To capture a whole bus instead, use a stems export.

Printing can save CPU, but it preserves the plug-in timing your mix needs. It isn’t a way to reduce the recording delay.

## Export a passage or a mix

Press **Ctrl+E**. Check the active side and solos at the top. WAV and FLAC carry the mix. MIDI carries notes, controller data and the musical clock, not the sounds.

- **Whole song** includes tails by default. **Loop** prints the marked section once, even if looping is off. **Clip** or **N clips** sets the time span; the rest of the band still plays. Solo a track to isolate it.
- **Custom** takes quarter-note beats starting at zero, or bar numbers starting at one. From `#2` to `#3` exports bar two only.
- **Exact** cuts on the boundary without padding or fades. It includes music and effects already ringing at the start. Listen across the join before using the result as a seamless loop. **Tails** stops new notes at the end but gives the sound time to decay. A late excerpt can take a while: Cadence plays through the earlier material to get the right sound.
- **Stems ZIP** delivers aligned audio. Line up the final output strips and shared returns together at unity. Keep `Reference.wav` muted unless you’re checking the finished master separately. Don’t add a bus’s members again on top of that bus.
- **Large sessions:** Check the disk estimate. Archives can use ZIP64; each individual WAV must still fit below 4 GiB. If needed, print shorter ranges. Ask an agent to preview the size before writing and wait for your approval of the byte budget.
