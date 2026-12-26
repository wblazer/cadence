# Cadence Native

`./cadence-native` runs the Blood editor, studio and renderer.
Do not edit the same song in two desktops at once.

## Run on Linux

Use an x86-64-v3 machine with Vulkan and ALSA. Start in a fresh folder
containing one downloaded archive. Choose one of these paths.

**NixOS / Nix with flakes:** use the source archive. The launcher runs
the pinned native flake; allow time and network access for the first build.
No system Blood compiler is required.

```sh
tar -xzf Cadence-Native-*-source.tar.gz
cd Cadence
./cadence-native
```

**Linux binary kit:** use a system with libsndfile 1.2+ with MP3 support,
OpenSSL 3 (`libcrypto.so.3`), Fontconfig, X11 and Wayland client libraries.
`Start Here.txt` lists required glibc and libstdc++ symbol versions.
Keep the entire extracted folder together.

```sh
tar -xzf Cadence-Native-*-linux-x86_64.tar.gz
cd Cadence-Native
./cadence-native
```

**Full history:** use the self-contained bundle with Git and Nix:

```sh
git clone Cadence-Native-*-full.bundle Cadence
cd Cadence
./cadence-native
```

From any of these directories:

```sh
./cadence-native
./cadence-native --silent "/path/to/Song.cadence"
./cadence-native "/path/to/Score.score"
```

The first command opens Apricot Radio. Space plays and pauses; Ctrl+P
finds commands and F1 shows gestures. Work on copies while evaluating the
build. Keep `.cadence.media` beside the corresponding `.cadence` file.
Keep a score's companion `.score.cadence` and its media with the `.score`.
Do not replace an existing project to test file compatibility.

Press **Ctrl+O** and choose **Studio songs** (**Songs** in a narrow window).
On a fresh library this list opens first. Type `Downshift` and press Enter
to open the **Mix** edition of Switchyard. Space starts playback. These
editions keep the performances and open without a save path. Ctrl+S saves
your own copy. **Ctrl+P → Start from a template** opens a prepared mixer
without any performances.

- Choose a voice in **Sound**. When **Volume** is automated, the **Mixer**
  fader adjusts **Trim** without moving any points. Use **Route** to check
  **Trim** after clearing the Volume lane.
- **Chains → My chains** stores stock inserts, settings, wet levels and
  bypass switches, not the instrument, automation, routing or media.
- **Ctrl+P → Analyze mix** measures the master. Check the active strip
  separately for gain reduction. A loud strip can still feed a quiet master.
- To hear a change at matched loudness, stop at the start of a passage.
  Choose **Analyze → Compare → Pin A**. Once A is ready, close the panel,
  make the edit and return to **Compare → Prepare B**. Both sides use the
  same five seconds even if you moved the playhead. Choose **Play A** or
  **Play B**, then switch sides. Only the louder side is turned down.
  Playback needs an idle 48 kHz output. **Stop** or close the panel to end
  playback. **Clear** drops the pair.
- **Mixer → Monitor** changes live output only. Try **Mono** for the sum,
  **Sides** for the difference or **Small** for band-limited mono. Return
  to **Stereo** for the full mix. These checks don't affect exports,
  analysis, recording or the saved song.
- For pitch correction, select one isolated, unprocessed recording at
  normal speed and open **Tune**. Undo the edit or restore the original
  before another pass.
- Select an original, forward 1× audio clip and choose **Slice to Chop**
  (**Chop** in a narrow window). This finds up to eight pads from C4 on a
  new track. Its clip is empty; the original still plays. Move the cuts in
  **Sound**. One Undo removes the new track.

Slice reads dry audio, not a comp, processed print, fades or effects.
Choose 120 ms–120 s, at most 12 million frames, from a source of at most
24 million frames. Linked media is shared. With embedded audio, the patch
copies the entire source. Both copies and other embedded audio must fit
within 9.6 million frames per song. Import a shorter file if needed.

Compare renders from the start of the song and holds one pair in memory.
Choose five seconds of measurable audio within the song’s first ten
minutes. Edits and Undo keep A but require a new B. Repin after changing
the tempo map. Switching songs clears the pair. Comparing does not alter
the transport, history, master or export.

For local MP4, MOV and M4A audio, the binary kit uses FFmpeg 6+ at
`/usr/bin/ffmpeg` and `/usr/bin/ffprobe`. Nix supplies them. Import the
first mono or stereo AAC, ALAC or PCM stream as a clip or sampler sound.
Other audio formats do not need FFmpeg. Once saved, the song uses its own
audio, not the original movie.

The default library lives under `$XDG_DATA_HOME/cadence-studio` or
`~/.local/share/cadence-studio`. To test separately, create a private
directory (`umask 077`), set `CADENCE_HOME` to its absolute path and set
`CADENCE_SOCKET` to a new socket path inside it. Use the same environment
for the client and server. A second terminal can run:

```sh
./cadence-native ctl inspect
./cadence-native ctl describe
./cadence-native mcp
```

`mcp` is a stdio bridge; the studio owns the document and local socket.
For setup see [skills/cadence/START.md](../../skills/cadence/START.md).
The [production reference](../../skills/cadence/references/production.md)
describes instruments, effects and working with the live mixer. The same
files ship in the binary kit under `skills/cadence` and in the Nix package
under `share/cadence/skills/cadence`.
For a private session without a window use `./cadence-native --serve
--silent --blank`. `--silent` releases audio devices. It does not prevent
an explicit offline export. Check `ctl describe` for supported commands.
Read the current revision with `ctl inspect` before changing the project.
Edits take effect immediately. Give a batch one label; Ctrl+Z undoes the
batch. In History, name a checkpoint, return to an older version or choose
which branch to redo. Editing after Undo preserves the other branch.

```sh
./cadence-native ctl versions
./cadence-native ctl checkpoint name="First mix" --if-revision REVISION
./cadence-native ctl restore version=VERSION --if-revision REVISION
```

Replace `REVISION` with the latest response revision and `VERSION` with a
version ID from the list. After a restore, `return_version` points back to
where you were. `undo` moves to the parent. `redo` follows the last visited
child; `redo version=VERSION` picks a different child. The same commands
are available as `cadence_*` tools over MCP.

Linked repeats apply note changes to related passages while preserving
local variations. Versions keep selection and repeat links with the music.

Use Ideas → Arrange to rearrange sections. For a sung or played line,
select a recording of up to 30 seconds and use Ideas → Create → Transcribe
melody. This mutes the original clip and adds MIDI on a new track.
Check the resulting notes by ear. This analyzes a single line,
not a whole band. You can keep working while analysis runs. Changing
the song before it finishes cancels the result.

## Build

On Ubuntu 24.04 install the toolchain and libraries below. The pinned Linux
SDK is cached under `~/.cache/cadence-blood`; it does not install a system
compiler. From the repository root:

```sh
sudo apt-get install build-essential binutils curl python3 rsync unzip \
  libasound2-dev libssl-dev libedit2 libfontconfig1 libfreetype6 \
  libharfbuzz0b libsndfile1 libwayland-client0 libxcb-randr0 libxkbcommon0
blood/platform/dev setup
export BLOOD_JOBS=3
out="$PWD/target/native"
blood/studio/build "$out"
blood/platform/dev build --release cadence.main -o "$out/cadence-window"
CADENCE_ENGINE="$out/cadence-studio" CADENCE_CATALOG="$PWD/blood/catalog/assets" \
  blood/platform/dev exec "$out/cadence-window"
```

`blood/studio/kit "$PWD/dist" --label local` builds the Linux tarball,
checks ELF dependencies and includes the catalog, fonts, notices and the
Blood notation helper. After SDK setup use `CADENCE_BLOOD_OFFLINE=1` to
forbid SDK downloads. On Nix, run `nix build` from the repository root
or the root of the unpacked source.
From a Git branch, `blood/studio/release /absolute/new-folder` packages the
committed HEAD only: Linux kit, native source, full Git history, and a
three-file checksum manifest. The bundle includes earlier editions in Git history.

## Check

Run every unit test (the window, notation, and the studio with its model,
view, catalog and tools) with one command, from a fresh clone:

```sh
blood/platform/dev test
```

On Nix, prefix it with `nix develop --command`. It first runs
`blood/design_lint.py`, which stops on colours, text sizes or radii outside
the shared tokens, and `blood/check.py --lint`, which stops on a check script
that nothing runs. To test part of the window, name the files:
`blood/platform/dev test --release blood/roll_tests.blood`.

The other checks drive a build. They use private temporary libraries and
socket pairs or Unix sockets. Tests that exercise playback and recording use
virtual ALSA devices, not speakers or a microphone. With `$out` built as above,
and a kit from `blood/studio/kit` extracted for the check that needs its window:

```sh
python3 -B blood/check.py "$out" --kit /path/to/Cadence-Native \
  --sessions /path/to/Cadence-0.2.0-Studio-Sessions.zip
```

`blood/check.py` holds the list; add new checks there. It runs them one at a
time and names any it skips because an option is missing. Give check names to
run only those, or `--list` to see each command. `--mcp-sdk` takes a Node
prefix with `@modelcontextprotocol/sdk`. The checks also use `ffmpeg`,
`xvfb` and `python3-pil`. The `midi` check needs a machine
without sound devices. `plugins` checks only the refusal on kernels older than
Landlock ABI 3.

The FLAC comparison uses FFmpeg only as an independent test decoder.
The `bounces` check compares complete editor WAV exports to an independent
manifest passed as `--reference`. Supply one line
per Studio Session and factory song: `PASS STEM-RATE stereo_frames COUNT
pcm24_sha256 HASH`. The hash covers the stereo 24-bit PCM payload, not
the RIFF header.

## Runtime boundaries

- The existing Blood window starts `cadence-studio --blood` as a private
  child. `io.c` supplies Linux descriptors, polling and process lifetime.
  The Blood loop serializes the window and agent commands against the same
  generation, selection and history. Monitoring a gesture does not rewrite
  the project. Each finished edit goes straight into history.
- `build` composes a control-thread package and in-process notation
  dependency. The device and renderer are separate compiled Blood archives.
  C bridges connect ALSA, file descriptors, native library APIs and thread
  lifetime. A C++ adapter exposes the vendored Signalsmith Stretch library;
  Blood controls the transform and commit. The editor uses
  third-party wgpu-native (Rust-based), font and windowing libraries.
- Approving a CLAP or VST3 build requires the editor, the isolated
  `cadence-plugin-worker`, OpenSSL 3 and Linux Landlock ABI 3 or newer.
  The agent cannot approve plug-ins. Unavailable racks retain their
  settings: live playback leaves effects dry and instruments silent;
  offline audio rendering rejects incomplete mixes.
- Jam monitors an editable launch arrangement. Enqueuing or extending a
  performance can restart voices or effect tails. Finish commits one edit.
- Ordinary and punch recordings checkpoint a WAV under Imports. After
  an interruption, import the partial recording into a copy of your song.
  Audio since the last checkpoint may be lost; there is no power-loss
  guarantee. MIDI timing follows the control loop, not a hardware clock.
- MIDI export writes the audible score at 960 ticks per quarter, including
  tempo, meter and performance messages. It does not contain audio, effects
  or instrument sounds. Use WAV or FLAC for the master. Export a smaller
  listening copy with `format=mp3`: stereo, constant 320 kbps, 44.1 or
  48 kHz, using the MPEG encoder in libsndfile. MP3 is lossy and its
  decoded peaks can exceed those of the original master.
- Exact exports stop at the chosen end. Release exports allow at least
  14 seconds for an active Atrium or Relay on any strip or the master.
  A final, fully wet master Peak Limit without wet automation enables
  compensated lookahead; an immediately preceding fully wet Soft Clip
  without wet automation joins that stage. Bypass, blend or automation
  changes this behavior. Check the printed peak, not just the ceiling.
- **Natural** on stereo WAV, FLAC or MP3 retains the full range, including
  written silence. It checks the entire Release tail, keeps through the
  last frame at or above −96 dBFS on either channel plus up to 200 ms,
  and drops the tail if no frame qualifies. The preview shows an upper
  bound. If the export reports that the tail reached the limit, check
  the ending. No extra fade or normalization is applied.
- A stems ZIP contains the non-silent final mixer outputs, wet returns and
  a mastered reference. Bus members are not separate stems. Preview the
  size first. Each WAV must fit below 4 GiB.
- The model and storage modules validate native projects and media.
  Undoing Open, New or Recover restores the prior music as a detached
  document. Use Save As to choose a fresh destination. That history step
  does not reconnect a previous score or grant permission to overwrite it.
  Agent imports use simple managed names, not arbitrary filesystem paths.
  Native version trees live in the private library's `versions/` folder,
  not the project. They are tied to the saved path, file identity and content.
  Save As writes the current tree for the new path. A filesystem copy,
  outside replacement or different profile starts separate history.
  Once a song has a saved path, the studio writes history on Save, naming
  a checkpoint, switching songs and normal close. Naming a checkpoint
  does not save the song. Reopening loads the saved music; use History
  (Ctrl+5) to return to another version. There is no per-edit crash guarantee.
  History keeps at most 256 versions and targets 128 MiB of previous state;
  the private archive must fit in 160 MiB. At most 253 checkpoints fit,
  fewer for large projects. The current song, its parent and the saved
  version take priority. If a larger edit displaces a checkpoint, History
  and `ctl versions` show the last one removed. Old branches may need audio from the private
  media cache or the song's `.media` folder. To keep or move a milestone,
  restore it, Save As a separate project and keep its media with it.
  Large documents may show
  only part of the note data in the window. File operations, exports and
  Cadenza runs can occupy the control loop. No physical driver, latency or hardware
  compatibility guarantee is implied by the virtual-device checks.
