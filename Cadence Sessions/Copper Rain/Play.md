# Copper Rain

Six bars for a rain harp, bass, strings, pocket kit and bamboo flute. All the sound is inside Cadence.

Unzip first. Open **Copper Rain.cadence** by dropping it onto Cadence. Press Space from the start. Select **Rain Harp** and press **Ctrl+G**.

That first high D is one held note, nearly fifteen beats long. The song accelerates from 96 to 148 BPM. Bars 3 and 4 switch to 7/8 before the answer returns to 4/4. The wheel adds strikes; pressure hardens the pick. Listen for the fill at the end of bar 4.

## Play it

- Click **04 Pulse** in the strip below the board. Click a gold or dark cell to place the first strike. Reduce **Hits** to 3: the recorded wheel still brings the pattern back to full density.
- Click **02 Lane**. Drag the fifth pitch from +15 down to +12. Press Ctrl+Z to restore it.
- Click **06 Bar**. The other Lane now follows that clock for its accents. Switch Bar to Note to restart the accent cycle with each played note, counted in quarters.
- Stop, then click **Play C4** (or **C4**) to audition 2½ seconds. Try holding a chord. With a connected keyboard, move the mod wheel and add channel pressure. No hardware is required to hear the recorded performance.

## Hear what changed

**Copper Rain A.cadence** uses the same notes, tempo map, gestures and mix with the lead manually clocked in Hz at the opening tempo. The bells keep ticking at that speed when the band accelerates. In **Copper Rain.cadence** pitch and gates run on song quarters, accents stretch to each bar, and the wheel controls the hit count. Both sessions are committed and editable.

To compare in a single session, open A. Give **Open palm.json** to your Cadence agent and ask: “Verify the Copper Rain song, the Rain Harp • fixed graph on track 1 and no pending take. Propose the attached change at the inspected revision. Leave B pending.” The JSON is the arguments for `cadence_propose`, without the live `if_revision`. Compare, then **Keep** for the moving clock or **Discard** to stay fixed. Keep commits B even if A is playing.

**Rain Harp.cadence-patch** is the reusable named sound. Alternatively, save the selected track's sound from the moving version inside Cadence.
