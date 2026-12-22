# Play something. Then take it apart.

**Start in your browser.** Open [Cadence by ear](Cadence%20by%20ear.html). Press **Play**, choose **Into seven**, then switch between **A** and **B** without losing your place. Turn on **Swap on loop** to hear the same passage both ways. The three lessons work offline.

Extract the whole folder. **Use Cadence Studio 0.2.0 or newer**, not the first release or an early preview. Save any song you’re working on, then drag a `.cadence` file onto the studio. Press **Space**. Use **Ctrl+Shift+S** to give your own version a new name.

None of the songs needs a plug-in, microphone, controller, extension or agent to play.

## Find the missing beat

Open **Ctrl+O → Kite String** in the studio, drag in [the project](Kite%20String/Kite%20String.cadence), or [listen to the record](Kite%20String/Kite%20String.mp3). The first seven notes jump up and tumble back down. Try counting **two, two, three**.

- **0:25** — The seven starts speeding up. Listen for the two bamboo taps.
- **0:32** — The same hook lands in 4/4. There’s room for one more eighth.
- **1:03** — The mallets play four notes, then six, against a 6/8 sway. [Tacking](Kite%20String/producer/tacking.cadenza), a tool written for this passage, made those runs from plain held chords.
- **1:54** — Back to seven. The answer lands in a different key.

Select **Kite • paper reed → Kite String • call**. In the piano roll, drag the third note, E5, straight down to C♯5, level with the two either side of it. Play it again. The opening loses its high point; the answers stay put. Press **Ctrl+Z**. Open **Ctrl+G** to see how the instrument works. The [listening map](Kite%20String/Kite%20String.md) and [producer's recipe](Kite%20String/Build%20the%20record.md) go deeper.

## Hear one note turn into a whole part

Play the first seven seconds of [Copper Rain A](Copper%20Rain/Copper%20Rain%20A.wav), then [Copper Rain B](Copper%20Rain/Copper%20Rain.wav). Listen to the high bells against the drums as the band speeds up. A keeps ticking at the opening speed. B catches the accents, even when a bar loses an eighth note.

Both harp parts start with one long D. Only the wiring changed.

1. Open [Copper Rain](Copper%20Rain/Copper%20Rain.cadence). Select **Rain Harp**, then **Ctrl+G → Instrument**.
2. Click **04 Pulse**. Reduce **Hits** to 3. The recorded modulation wheel still fills the pattern back in.
3. Click **02 Lane**. Pull the fifth pitch from **+15** to **+12**. Press **Ctrl+Z** to put it back.

Want an agent to wire it up? Open [the fixed-clock session](Copper%20Rain/Copper%20Rain%20A.cadence). Give the agent [Open palm.json](Copper%20Rain/Open%20palm.json) and use the prompt in [Play.md](Copper%20Rain/Play.md). Both songs say *Copper Rain* inside. Verify **Rain Harp • fixed** first. The [reusable sound](Copper%20Rain/Rain%20Harp.cadence-patch) is included too.

## Turn a jam into a song

Watch [Switchyard Live](Switchyard%20Live/switchyard-live.mp4), then drop the [seven-track bank](Switchyard%20Live/Switchyard.cadence) onto Cadence. Check for **120 BPM**; the 168 BPM song in Songbook is a different piece.

Press **Ctrl+P**, type **launcher**, then press Enter. Click **Pressure**. While it plays, tap **Tick** and **Pocket**. On the next bar all three play together. Now click **Pin mix**, try a different scene and bring the trio back. Green is playing; amber is cued. Space finishes the jam at the next bar line.

Choose **Make take B** to compare against the original. **Keep** turns the performance into ordinary clips. You can change a single kick in the first bar without touching the second. Follow the [exact moves](Switchyard%20Live/switchyard-live.md) or open the [finished take](Switchyard%20Live/Switchyard%20Live.cadence).

## Ask an agent for a new control

[Listen to Coin Return](Tool%20workshop/coin-return.mp3). At **0:04** the snare rushes into the backbeat. At **0:08** it tries the same trick but leaves a gap. At **0:12** the taps slow down instead. One little program made all three versions.

Open [Coin Return](Tool%20workshop/Coin%20Return.cadence). Select **Loose change → 01 · Dry** with no individual notes selected. Drop [Ripcord](Tool%20workshop/ripcord.cadenza) onto the app, review the code and choose **Add & reload**. With **Rush** selected, click **Try as B**. Eight notes lead into the loud backbeats. All 43 originals stay put. To try another version, **Discard**, reopen Ripcord and change **Motion**.

Here’s a useful brief for an agent, with [the file](Tool%20workshop/ripcord.cadenza) attached:

> Make a copy of Ripcord with a new ID and name. Give me a knob for how long Trapdoor goes quiet before the snare lands. Leave Rush, Brake and every original note alone. Return the complete .cadenza source and explain what to listen for. Don’t install it or commit a take.

Use **Ctrl+P → Extensions → Add tools** to paste the result. **Ctrl+Enter** checks the source. Check what it can change before adding it. The [workshop guide](Tool%20workshop/workshop.md) covers making a copy, comparing versions and restoring the previous one.

For a smaller first edit, open [Afterglow](Tool%20workshop/afterglow.cadenza) in the workshop. Change `+ .5` to `+ .75` to move the echo from an eighth note to a dotted eighth.

The six built-in tools use the same language. Hear [53 notes before](Tool%20workshop/Bicycle-A.wav) and [150 notes after](Tool%20workshop/Bicycle-B.wav). [Bicycle](Tool%20workshop/Bicycle.cadence) contains the finished version. Look at **Morse** for the extra echo notes and pan movement. [The recipe](Tool%20workshop/recipe.json) lists the settings, not a second program to install.

## Three more things to try

- **Bend the same note two ways.** [Tide Wheel](Tide%20Wheel/Tide%20Wheel.cadence) repeats the same eleven notes at **0:04.8**. Its internal song title is *Untitled*. The second performance adds wheel and pressure gestures. Compare [the recording](Tide%20Wheel/Tide%20Wheel.wav) to [the edit](Tide%20Wheel/Returning%20Tide.wav) from **0:05.43**. In [Returning Tide](Tide%20Wheel/Returning%20Tide.cadence), select **As played · With wheels → Piano roll → Pitch bend** to see the new scoop. The [MIDI file](Tide%20Wheel/Returning%20Tide.mid) carries the performance, not the synth patch.
- **Make room for a kick.** Open [Pocket Weather](Pocket%20Weather/Pocket%20Weather.cadence). In **Mixer**, follow **Bass** to its routing and **Duck from → Kick**. Watch the gain reduction while it plays. Mute **Kick**, then undo: the bass envelope changes too. **Master → Routes** shows how Drums and Bass meet at Pulse.
- **Replace one phrase without a mic.** In [Salt Glass](Salt%20Glass/Salt%20Glass.cadence) select **Glass flute → Takes**. Compare **Lead** with **Comp**. Drag across the Brass lane from bar 3 to bar 4, then move a white seam. Keep the comp, or undo the draft. [The take guide](Salt%20Glass/Take%20guide.md) also explains how to record your own passes.

## Export the middle of a chord

Open [Low Tide](Low%20Tide/Low%20Tide.cadence). Its saved loop begins partway through the music, crosses from 4/4 into 7/8 and ends in 3/4. Leave the transport’s loop button off.

1. Press **Ctrl+E**. Choose **FLAC → Loop → 44.1 kHz → Exact**. Look for **5.684 seconds** or **250,679 frames**. Name your copy and export.
2. Compare it with [this cut](Low%20Tide/Low%20Tide.flac). The previous chord is already ringing when the file starts. Now try **Tails** under a different name and listen past the last beat.
3. Choose **MIDI** for the same range. In [the MIDI cut](Low%20Tide/Low%20Tide.mid) the four held notes restart together at the left edge. Their wheel settings come along; the sound of the room doesn’t.

## Send a song to someone without your plug-ins

Try a print first with an instrument that’s already yours. Open [Signal Box](Signal%20Box/Signal%20Box.cadence). The first two tracks are the same part: **Lines** is the muted instrument and **Lines · Print** is its audio. Turn off Loop to hear [the whole piece](Signal%20Box/signal-box.mp3).

Stop, select **Lines · Print** and choose **Ctrl+P → Return to source**. Confirm the two names and play again. Now you can change the instrument. **Ctrl+Z** goes back to the print if you haven’t made another edit. For a fresh recording of your changes, use **Print track to audio** on the live source. Nothing overwrites your previous print.

[Copper Hour](Printed%20instruments/Copper%20Hour.cadence) uses CLAP. [Winter Arcade](Printed%20instruments/Winter%20Arcade.cadence) uses VST3. Both contain the instrument recordings **and** the original muted parts. Leave the originals muted to play the songs without those plug-ins. No third-party executables are included. Here’s how [Copper Hour](Printed%20instruments/copper-hour.mp3) and [Winter Arcade](Printed%20instruments/winter-arcade.mp3) sound.

New to the controls? The [desk guide](Desk%20guide.md) covers panning, editing, recording, saving, and connecting a trusted agent.
