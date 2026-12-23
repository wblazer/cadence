# Cadence Studio

A native music workstation for Linux. The piano roll, drummer, modular
instruments, recorder, mixer and agent bridge work on **one live song**.
The musician and a connected agent edit the same notes. In Cadence Native
each completed edit applies immediately. Ctrl+Z undoes it; Ctrl+5 opens
History to name a checkpoint or return to another branch.

## Choose a desktop

**Run `./cadence-native`** for the standalone Blood desktop and engine. Run
it from the source root with Nix flakes enabled or from the extracted
`Cadence-Native/` Linux kit. This development path starts a Blood studio
and audio renderer, not the Rust backend. Use copies of songs and their
`.media` folders. See [standalone setup and limitations](blood/studio/README.md).

### Earlier desktops

The remaining instructions below describe the earlier Rust-backed builds,
not the Native editor or agent protocol. To use the matching hybrid window
and engine from the full Git bundle, run `git worktree add --detach ../Cadence-hybrid 9d1b870c68be`
and start the earlier launcher from `../Cadence-hybrid`.

**Run `./cadence-blood`** to start the hybrid desktop and its Rust engine.
On NixOS, run it from the root of the source archive or Git checkout with
flakes enabled. The first run builds the app. On other Linux systems, run it
inside the extracted `Cadence-Blood/` binary folder and keep that folder
together. Both need x86-64 with AVX2 and Vulkan; the binary download also
needs glibc 2.39 or newer.

Blood runs the native desktop, editors and score notation. In the experimental
download, Blood also processes Grid instruments and effects. The Rust engine
still runs the session, transport, mixer, other instruments, files, plug-ins
and agent connection. Both desktops use the same `.cadence` projects.
Close one before editing the same song in the other.

| Starting from | Blood desktop with the experimental Grid kernel | Original Rust desktop and Grid |
| --- | --- | --- |
| Extracted Linux binary download, inside `Cadence-Blood/` | `./cadence-blood` | `CADENCE_GRID_DSP=rust ./cadence` |
| NixOS, at the extracted source or Git root | `./cadence-blood` | `nix run .` |

To run Nix directly from a Git checkout: `nix run ./blood/platform#blood-sound`.
From an extracted source root without Git use
`nix run "path:$PWD?dir=blood/platform#blood-sound"` instead. The launcher
also handles paths containing spaces.

To keep the Blood window but use the original Grid sound code, set
`CADENCE_GRID_DSP=rust` before the Blood command. The ordinary `./cadence`
source launcher still builds the Rust version. On Ubuntu, see
[build instructions](blood/platform/README.md) for the Blood toolchain.

**New to Blood?** Press **Space** to listen, **Ctrl+P** to find a command,
track or bar, **F1** for gestures. Search for **Sketch a phrase** to try a
new part as take B without preparing a score or changing the original.
See the [Blood desktop guide](blood/README.md).
The shortcuts in the rest of this document describe the Rust desktop.

## Press Space

From the project directory on this PC:

```sh
cd ~/Projects/cadence
./cadence
```

Use **`./cadence`**, not the unrelated KXStudio program named `cadence`.
The launcher reuses the optimized binary. A fresh checkout builds on first
launch; `./cadence --build` explicitly rebuilds it after source changes.
`./cadence --dev` builds and starts a development version.
`./cadence --version` prints this build's version without opening a window.

For live playing, **Ctrl+I → Audio setup → Live → Apply** requests 128
frames instead of 256 on supported mono or stereo devices at 44.1 or 48 kHz.
`CADENCE_LOW_LATENCY=1 ./cadence` still requests Live on Linux. If the mix
breaks up, try Normal or Mix. See [audio setup](docs/audio-setup.md).

**Space** plays or pauses *Apricot Radio*. **Home** goes back to the
beginning. Click a clip to see its notes, drag a velocity stem to change
its feel, or click **M** on a track strip to hear what it contributes by
taking it out. Drag the ruler to loop a passage. The small overview below
the tracks shows where you are in the whole song.

**Middle-drag** anywhere in the arrangement to grab and pan, even over
clips. Wheel down over clips to move later, up to move earlier. Wheel over
track names to scroll through rows. If the whole song fits, the wheel
scrolls hidden tracks instead. Click **Back** or **+** to zoom in and pan.
Two-finger scroll pans both axes. Shift+wheel pans time from either area;
Ctrl+wheel or pinch zooms at the pointer. **[ / ]** page through the song,
**− / +** zoom, and **0** fits the song or restores the previous view.
Moving the view through time turns off playhead follow; click **Follow**
or press **\\** to bring the playhead back. Drag the **Master** slider
to change volume; the stereo **Peak** bars are read-only.

Click the song title or press **Ctrl+O** for Songbook, including **Audio**,
**MIDI**, **Clip launcher**, **Find** and **Help** even in a small tile.
Try *Kite String*, a 36-track song that moves
from 7/8 into 4/4, through 6/8 and back. Press **Space** to play, or use
**Ctrl+P** → `41.1.1` to jump to the 128 BPM return. *Kite String* and
*Six Forty-Six* were both written through the agent bridge. Save your own
edit with **Ctrl+S**; the built-ins are never overwritten.

**Ctrl+P** or the magnifying glass finds commands, tracks, clips and
positions. Type `mixer`, a track name, or a clip name and use Up/Down and
Enter. Use `track 7` for the seventh row or `track #18` and `clip #25`
for IDs shared with an agent. A clip result frames it in the timeline.
Type `31.3.2` to move the playhead to bar 31, pulse 3, subdivision 2.
Or click the position readout in the transport and type a bar. Numbering starts at 1; each
pulse has four subdivisions. Esc closes without choosing.

Select a clip and click **Extensions** in the footer, right-click the clip,
or use **Ctrl+P → Extensions**. Audition a Cadenza script as take B.
**Discard** leaves the original untouched. **Keep** makes one undoable
edit. Drop a `.cadenza` file to review its source, or use **Ctrl+P → Add
a Cadenza tool** to edit a template. **Add & reload** saves a local copy;
it doesn't run the script. See [the author guide](skills/cadence/references/extensions.md)
for script controls, updates and live agent tools.

## Make something from silence

- **Ctrl+N** or `./cadence --blank` opens a four-bar phrase. Hold **A D G**
  together, then **S F H**. The on-screen keys and your computer keyboard
  play the same instrument. **Z / X** shift octaves. **R** loops the phrase
  and records notes; **R** again finishes the take. Turn off **Snap keys**
  in **Ctrl+I** to keep your timing.
- Draw a note with a click, erase with a right-click. Shift-drag a rectangle
  to select, Alt-drag to copy. Use arrows to move notes, Shift+left/right
  to change length and **Q** to quantize. Click a clip first to move or
  resize the clip instead. **Ctrl+L** loops it; **Ctrl+B** splits at the
  playhead. **Ctrl+Z** undoes the whole gesture. **?** opens the shortcuts.
- In the piano roll, middle-drag to pan. Ctrl+wheel over notes zooms time;
  over keys it zooms pitch. **Fit** frames the part and **Back** returns.
  **Guides** can show a reference part or fold the keyboard to a scale.
  Shift-drag across **Vel** to shape a line of attacks. The piano ruler
  shows song bars; snapping stays relative to the start of this clip.
- Add a Kit track. Paint the kick, snare and hats in **Steps**. Those hits
  are ordinary notes: switch to the piano roll for fine timing. Open
  **Chords** with **Ctrl+K**, play a progression and try it as take B.
  **Ideas** also makes editable local variations, without a model or network.
- Click the sound name, then type a name or family. Hold an icon to listen
  without changing your track. If only one sound matches, **Enter** loads
  it. **Grid** filters the list to patches with editable signal routing.
- Try **Sound → Modulation** to make velocity open the filter. **Ctrl+G**
  opens the instrument Grid; **Ctrl+Shift+G** opens the stereo FX Grid.
  [Try Starling](docs/grid-rhythm.md) to turn one held note into a rhythm
  that follows tempo and meter changes. Drag cables, bypass an insert or
  automate a parameter.
  [Audio and routing](crates/audio/README.md) describes the signal path.
- **Sound → Plug-ins** hosts [Linux instruments and effects](docs/plugins.md).
  Drop a trusted `.clap` file or `.vst3` bundle, review it, then insert it
  on the selected track.
- To free up a busy synth or share a song without its plug-ins, select the
  track and find [Print track to audio](docs/print.md) with **Ctrl+P**.
  Edit the recording or choose **Track → Return to source**.
- In **Mixer**, drag a fader or its rail to change volume from the current
  level. Hold **Shift** for fine adjustments or double-click for unity.
  The stereo meters just show levels. Lilac controls follow your automation.
  Click one to edit its curve, or **Clear line** to return to manual control.
- Open a channel’s **Route** button (the connected dots in a short mixer)
  or right-click its name → **Routing**. Choose **+ Group bus**, tick the
  drum parts and **Create bus**. Use **FX** and the fader to mix them
  together. **S** on the bus solos that group.
- For parallel effects, try **+ FX return → Reverb**. Drag the send level
  in dB; click **Post** to send before the fader instead. **+ Send** shares
  that return with another channel. On the bass, choose **Duck from… →
  Kick** and press Space. Watch gain reduction and drag **Depth** to
  decide how far the bass moves out of the way.
  **Routes** on Master opens a searchable overview. Choose a channel,
  then **Links** for its incoming audio and the tracks it ducks.

**Try Key Relay.** From a blank track, click the sound name, type `relay`
and press Enter. Hold **A + G** together. The keys pulse at different
speeds. Move **Motion** and listen to both clocks change. In the browser,
type `grid fx` to find the seven instruments with paired stereo effects.
Try **Brocade** with a long chord, then open its **FX Grid**.

## Turn a loop into a song

To perform rather than plan, use **Ctrl+P → [Clip launcher](docs/launcher.md)**.
Launch pads or whole scenes, pin a mix, then **Finish → Make take B** to turn
your moves into editable clips. **Timeline** gets you back without changing the song.

Open **Form** beside the overview, or press **Ctrl+F**. Try **Reprise** on
*Apricot Radio*: its opening returns just before *Hush*, taking the song
from 56 to 64 bars. Or start blank, use **Ideas → Start** with Pocket and
seed 22, **Keep**, then open Form. The four-bar loop becomes a draft
**Song arc**, from a solo opening to a 28-bar arrangement.

Pick a title and press **Space** to hear the draft from that section.
Drag titles to reorder them. Click a part to drop it just there. **Repeat**
copies a section; **Source** changes which bars it uses. **Ctrl+Z** undoes
a draft change. **Ctrl+Enter** tries the result as B. Both sides share one
playhead; beyond the shorter side you hear its tails, then silence.
**Keep** gives you editable clips and automation, not a flattened render.
One undo brings back the original.

**Try a call and response.** From that same Pocket loop, before accepting a
Form change, choose **Ideas → Next**, Drive, seed 7, then **Keep**. These
eight bars are the source for a new Song arc. Press **End**, then **Space**:
the flute plays the answer alone. Try repeating **Band** and dragging the
repeat after **Lift**. Listen for the difference when the bass comes back.

## Turn a recording into notes

Drop [Pocket Finch.wav](examples/Pocket%20Finch.wav) onto the studio.
Select the waveform, choose **Melody** (**Ctrl+M**), then **Natural → Try
as notes**. Compare the source in **A** with Sugar Reed in **B**. Only the
source clip is muted in B. Check the orange notes by ear. **Keep** makes
the entire change one undo; **Discard** leaves the recording alone.

The example is a synthetic solo phrase. Detection runs locally on a
0.1–30 second clip before track effects. Use one voice, whistle or lead at
a time, not a mixed song. Light snap nudges nearby starts toward sixteenths.
This is a starting point for editing, not a promise of transcription accuracy.

**Ctrl+I → MIDI & Learn** lets you connect a keyboard, pin it to a clip,
learn mixer and sound controls, or send a track to an external instrument.
See [MIDI performance](docs/midi-performance.md) for routing and expression.
**Audio setup** selects a recording input and a mono
channel or stereo pair. **Record audio → Start recording** opens that input
(system default initially). No live mic monitoring; use headphones with Play along.
Stop, listen and choose **Add to song** or **Set aside**. A WAV remains in
**Songbook → Import** either way; an interrupted take can be recovered
there up to its last checkpoint. No agent command can start microphone
capture or connect a hardware MIDI device.

To repair a phrase, select a lead recording and open **Takes** or
**Ctrl+P → Punch & comp takes**. Mark the phrase and choose **+ Clip**
to reuse another recording, or **Punch…** to record one or more passes.
Drag across a take to use it. [Keep the comp](docs/takes.md) as a single
Undo, then **Print** if you need an ordinary clip for Melody, Stretch or
the launcher. The editable stack stays on the same track, muted.

In **Audio**, drag the edges to trim or the dots to fade. Alt-drag slips
inside the source. Click to cue. Reverse and varispeed are nondestructive;
speed changes pitch and duration together. Changing song tempo preserves
recording duration. Splits share the source frames. A sampler track can
also play a recording from keys; right-click a clip → **Use this on keys**.
For independent timing and tuning, select a waveform and open
**Ctrl+P → Stretch & pitch**. [Fit a loop or pin a hit](docs/stretch.md),
then compare with the original before keeping take B.

**Songbook → Song settings → Tempo & meter changes** draws the conductor
map. Choose Tempo or Meter, click the desired beat in the graph or type
`#5` for bar five, then **Insert**. Choose **Ramp** for a gradual change
from the previous BPM. Select a row to move, change or remove it.
See [Musical time](docs/conductor.md) for meter, import and agent examples.

## Bring an agent

Open **Agent** (**Ctrl+Shift+A**) on a selected phrase. **Copy OpenCode**
gives you one line of JSON for `mcp.servers.studio`, with the bundled
skill when present. For clients using `mcpServers`, choose **Copy MCP
config** instead. Both target this window's local socket. Neither writes
settings or starts a client. **Copy task** includes the selected IDs,
musical range and revision. Copying a task does not connect a model.
See [START](skills/cadence/START.md) for client setup and the optional
musician skill. Only connect a trusted client: it can read, play, edit and
save the session. A remote model chosen by the client may receive song
data or rendered audio and may cost money.

With Cadence open, try these in a second terminal in this directory:

```sh
./cadence ctl inspect
./cadence ctl describe
./cadence ctl listen start=0 beats=4
```

On the unmodified *Six Forty-Six*, this example needs Node 20+ but no npm
install, login or model. The first command checks the song; the second
stages an alternate opening without playing, saving or keeping it.

```sh
node crates/bridge/examples/encore.mjs ./cadence
node crates/bridge/examples/encore.mjs ./cadence --stage
```

**Hear** loops the changed bars. **Return** restores your previous position.
Switch A/B as you listen. An agent should inspect, propose one named B at
the observed revision, measure both sides offline, and leave the decision
to you. A stale revision is rejected: re-read, don't blindly retry.
[Bridge examples](crates/bridge/README.md) include a duet for your own
phrase. The [protocol](docs/contract.md) and `./cadence ctl schema` cover
the live controls. `./cadence mcp` is a stdio bridge to an existing studio,
not a second song. `./cadence --serve --silent --blank` runs a separate
headless test session; set distinct `CADENCE_HOME` and `CADENCE_SOCKET`
values for isolation.

## Keep the work

- **Ctrl+S** saves a `.cadence` project. Small songs are self-contained.
  Dropping a project opens a copy. If its filename and song title differ,
  Save suggests the filename and leaves the title intact. It never binds
  Ctrl+S to the dropped path. Use **Ctrl+O → Your songs** for saved files;
  **From the studio** always opens a factory song, even with the same name.
  For longer audio, **keep the song and its matching `.cadence.media`
  folder together**. The folder contains independent stereo WAVs; the
  originals are never moved or edited. Rename both if renaming by hand.
  If audio is missing, drop the original audio or collected WAV, then
  use Save As to collect a fresh copy. [Audio storage](docs/media.md)
  covers recovery, space and portability.
  **Ctrl+Shift+S** saves a copy. **Ctrl+O** reopens it. On Linux, projects,
  imports, exports and patches live under `$XDG_DATA_HOME/cadence-studio`
  (normally `~/.local/share/cadence-studio`), or `CADENCE_HOME` if set.
- Songbook offers recovery after editing pauses. Concurrent editors have
  separate autosave slots. Recovery is not version history: it saves the
  committed song, not a pending B, held notes or an unaccepted recording.
  Name your work. If another window replaced the file, save a new copy.
- **Ctrl+E** exports a 24-bit stereo WAV or FLAC, MIDI notes, or a stems ZIP with
  aligned float32 tracks, separate shared returns, a manifest and a 24-bit
  master reference. Start tracks and returns together at zero; don't mix
  in the reference. Default: whole active side with release tails. For a
  loop file, choose **Loop → Exact**. Use a clip selection to set the time,
  not to solo, or enter start and end as beats or `#bar`. MIDI does not
  carry the audio, instrument graphs or mix. [Export ranges](docs/export.md)
- Drop mono/stereo WAV, FLAC, MP3, AIFF or Ogg Vorbis (8–192 kHz),
  metrical type 0/1 MIDI or `.cadence` files on the window. Use **Ctrl+P**
  → **Browse samples** to audition at a cue point, load a sampler or stack
  stems in one Undo. [Audio and media](docs/media.md) covers formats and
  relinking. MIDI imports notes and performance data into new tracks;
  importing at zero in a blank song also adopts tempo and meter changes.
  Projects support changing meters and 30–300 BPM, up to 4,096 clips and
  65,536 notes. Audio overlap uses [disk buffer demand](docs/media.md#large-sessions),
  not a fixed track or region count. Each source must fit in a
  4 GiB stereo float WAV (over three hours at 48 kHz) and the arrangement.
  JSON and MIDI input files are limited to 160 MiB. Each WAV must fit
  below 4 GiB. [Stems ZIP](docs/export.md#large-stem-transfers) switches
  to ZIP64 as needed; check free space and the estimate before exporting.
- **Large sessions** have no fixed track count. Scroll the mixer or drag its
  lower rail; click the range to return to the selected channel. The master
  stays pinned. Empty dry tracks don't run a signal chain. Dense chords,
  automation and live effects still cost CPU; remove unused effects or
  use the shared Space and Delay sends if the project gets heavy.
  `./cadence ctl tracks offset=0 limit=48` pages through the mix by ID.

## Platform and checks

Linux x86-64, Wayland or X11, a recent Rust toolchain (tested on 1.99),
a C++17 compiler, pkg-config and ALSA development libraries for a source
build. Dependencies include a pinned build of Rune. The checkout launcher
prepares process-local libraries on NixOS. See [Nix packaging](packaging/nix/README.md) and the
[portable Linux builder](packaging/linux/README.md). No desktop install is
required. If opening the default output fails, the footer offers retry;
`./cadence --silent` runs the clock, meters and export without speakers.

The [native rack](docs/plugins.md) supports self-contained Linux CLAP and
VST3 modules, not vendor editors or external plug-in resources. Recording
uses one input device at a time.
Other OS ports would need native packaging, device tests and a secure local
bridge on each platform; Linux is the supported target today.

```sh
source scripts/env.sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked -p cadence
cargo build --locked -p cadence-clap --example calibration
python3 scripts/live-test.py target/debug/cadence
node crates/bridge/tests/studio.mjs target/debug/cadence
node crates/bridge/tests/takes.mjs target/debug/cadence
node crates/bridge/tests/review.mjs target/debug/cadence
```

`scripts/native-test.py` and `scripts/journeys.py` drive private, silent
test windows with Xvfb, xauth, xdotool, xwininfo and ImageMagick. The first
also supports `--wayland` with headless Weston. The recording fixtures are
synthetic; these runs don't certify physical hardware latency or sound.
