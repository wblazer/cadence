# Cadence Native

`./cadence-native` runs the Blood editor, studio and renderer. It is a
separate development build, not an engine switch inside `./cadence-blood`.
The previous hybrid launcher and the original `./cadence` remain available
in the full Git checkout, not in the separate Native source archive.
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
For a private session without a window use `./cadence-native --serve
--silent --blank`. `--silent` releases audio devices. It does not prevent
an explicit offline export. Check `ctl describe` for supported commands.
Read the current revision with `ctl inspect` before changing the project.
Use a proposal to try a change, then compare A (your song) to B (the
proposal). Keep B creates one undo step. Discard leaves the music alone;
trying the same idea again may assign different IDs to the same notes.

Linked repeats apply note changes to related passages while preserving
local variations. The music is saved, but links last only for this session.
Review installed Cadenza tools in the window. An agent can inspect or
check source and propose a run, not install a tool.

Use Ideas → Form to rearrange sections as B. For a sung or played line,
select a recording of up to 30 seconds and use Ideas → Write → Find the
melody. Check the resulting notes by ear. This analyzes a single line,
not a whole band. Analysis runs on the control thread, so the window
and agent may briefly wait for it to finish.

## Build

On Ubuntu 24.04 install a C/C++17 toolchain, Bash, Python 3, rsync,
binutils and ALSA and OpenSSL development files. The pinned Linux SDK is cached under
`~/.cache/cadence-blood`; it does not install a system compiler. From the
repository root:

```sh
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
forbid SDK downloads. On Nix, build `./blood/platform#native` from a Git
checkout or `"path:$PWD?dir=blood/platform#native"` from unpacked source.
Neither path builds a Cadence Rust crate or needs Cargo or rustc.

## Check

The controller tests use the complete host package. Only use `--host-only`
to reuse unchanged device and renderer archives and the isolated plug-in worker in the same output folder.
The other checks use private temporary libraries and socket pairs or Unix
sockets. Tests that exercise playback and recording use virtual ALSA
devices, not speakers or a microphone.

```sh
export CADENCE_CATALOG="$PWD/blood/catalog/assets"
exe="$out/cadence-studio"
blood/studio/build --host-only --test "$out"
python3 -B blood/agent/check.py "$exe"
python3 -B blood/imports/check.py "$exe"
python3 -B blood/imports/check_stretch.py "$exe"
python3 -B blood/imports/check_relink.py "$exe"
python3 -B blood/storage/check/linked.py "$exe"
sessions="/path/to/Cadence Sessions"
python3 -B blood/studio/check/control.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/model/check/editor.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/studio/check/sessions.py "$exe" "$sessions"
python3 -B blood/studio/check/documents.py "$exe" "$sessions"
python3 -B blood/studio/check/missing.py "$exe" "$sessions"
python3 -B blood/studio/check/racks.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/studio/check/lossless.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/studio/check/score_mix.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/studio/check/scale.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/takes/check/stack.py "$exe" "$sessions/Salt Glass/Salt Glass.cadence"
python3 -B blood/takes/check/punch.py "$exe" "$sessions/Salt Glass/Salt Glass.cadence"
python3 -B blood/takes/check/recovery.py "$exe" "$sessions/Salt Glass/Salt Glass.cadence"
python3 -B blood/takes/check/jam.py "$exe" "$sessions/Low Tide/Low Tide.cadence" "$sessions/Switchyard Live/Switchyard.cadence"
python3 -B blood/exports/check.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/phrases/check.py "$exe" "$sessions/Low Tide/Low Tide.cadence"
python3 -B blood/phrases/sessions.py "$exe" "$sessions"
python3 -B blood/tools/check.py "$exe" "$CADENCE_CATALOG"
python3 -B blood/ideas/check.py "$exe" "$sessions"
```

The FLAC comparison uses FFmpeg only as an independent test decoder.
`blood/studio/check/bounces.py EXE SESSIONS CATALOG REFERENCE` compares
complete editor WAV exports to an independent manifest. Supply one line
per Studio Session and factory song: `PASS STEM-RATE stereo_frames COUNT
pcm24_sha256 HASH`. The hash covers the stereo 24-bit PCM payload, not
the RIFF header.

## Runtime boundaries

- The existing Blood window starts `cadence-studio --blood` as a private
  child. `io.c` supplies Linux descriptors, polling and process lifetime.
  The Blood loop serializes the window and agent commands against the same
  generation, selection, history and comparison sides. Monitoring a preview
  does not rewrite the project. Keep commits B as one undo step.
- `build` composes a control-thread package and in-process notation
  dependency. The device and renderer are separate compiled Blood archives.
  C bridges connect ALSA, file descriptors, native library APIs and thread
  lifetime. A C++ adapter exposes the vendored Signalsmith Stretch library;
  Blood controls the transform and proposal. The editor uses
  third-party wgpu-native (Rust-based), font and windowing libraries.
- Approving a CLAP or VST3 build requires the editor, the isolated
  `cadence-plugin-worker`, OpenSSL 3 and Linux Landlock ABI 3 or newer.
  The agent cannot approve plug-ins. Unavailable racks retain their
  settings: live playback leaves effects dry and instruments silent;
  offline audio rendering rejects incomplete mixes.
- Jam monitors an editable launch arrangement. Enqueuing or extending a
  performance can restart voices or effect tails. Finish and audition
  the result as take B before keeping it.
- Ordinary and punch recordings checkpoint a WAV under Imports. After
  an interruption, import the partial recording into a copy of your song.
  Audio since the last checkpoint may be lost; there is no power-loss
  guarantee. MIDI timing follows the control loop, not a hardware clock.
- MIDI export writes the audible score at 960 ticks per quarter, including
  tempo, meter and performance messages. It does not contain audio, effects
  or instrument sounds. Use WAV or FLAC for the mix.
- A stems ZIP contains the non-silent final mixer outputs, wet returns and
  a mastered reference. Bus members are not separate stems. Preview the
  size first. Each WAV must fit below 4 GiB.
- The model and storage modules validate native projects and media.
  Undoing Open, New or Recover restores the prior music as a detached
  document. Use Save As to choose a fresh destination. That history step
  does not reconnect a previous score or grant permission to overwrite it.
  Agent imports use simple managed names, not arbitrary filesystem paths.
  History is bounded by memory and step count; large documents may show
  only part of the note data in the window. File operations, exports and
  Cadenza runs can occupy the control loop. No physical driver, latency or hardware
  compatibility guarantee is implied by the virtual-device checks.
