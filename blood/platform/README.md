# Building the Blood desktop

For the standalone Blood engine and `./cadence-native`, use the
[native studio instructions](../studio/README.md). The commands below
build the earlier hybrid desktop.

Cadence's Blood window (`cadence-blood`) starts the Rust engine (`cadence`)
as a private child. The score helper (`cadence-notation`) sits beside it.
Blood 0.0.19 is a pre-alpha, so the compiler, standard library, UI source and
native libraries are pinned by URL and SHA-256 in `pins.json`.

## Ubuntu 24.04

```sh
blood/platform/dev setup                                  # about 240 MiB, once
blood/platform/dev build --dev cadence.main -o "$PWD/desk"
blood/platform/dev cargo build --release -p cadence
CADENCE_BLOOD_ONLY=score blood/platform/dev build --release notation.main -o "$PWD/target/release/cadence-notation"
CADENCE_ENGINE="$PWD/target/release/cadence" blood/platform/dev exec ./desk
```

Nothing is installed: the SDK lives in `~/.cache/cadence-blood`. After setup,
`CADENCE_BLOOD_OFFLINE=1` forbids downloads. `dev` copies `blood/` into a
scratch workspace before each compile and passes other arguments to `blood`.

- `dev xvfb CMD` and `dev sway CMD` run a command on a private display with
  software Vulkan.
- `dev smoke` checks the C boundary and the upstream demo window.
- `dev input` checks mouse buttons, modifiers, scrolling, key releases, cursors
  and drawing limits on real X11 and Sway windows.

## NixOS

From the root of the extracted source or Git checkout, with flakes enabled:

```sh
./cadence-blood
```

This launches the Blood desktop with Blood Grid. Use `CADENCE_GRID_DSP=rust`
to select Rust Grid. To run Nix directly, use `nix run ./blood/platform#blood-sound`
in Git or `nix run "path:$PWD?dir=blood/platform#blood-sound"` at an extracted
source root. The flake needs the entire source tree. If the path contains
spaces, use the launcher or `nix run 'path:.?dir=blood/platform#blood-sound'`
from the extracted source root.

The flake builds the window, engine and helper from this checkout using
nixpkgs libraries, and adds a desktop entry when installed. To iterate on the
window without rebuilding the engine:

```sh
nix build ./blood/platform#engine -o engine
nix develop ./blood/platform
blood/platform/dev build --dev cadence.main -o "$PWD/desk"
CADENCE_BLOOD_ONLY=score blood/platform/dev build --release notation.main -o "$PWD/cadence-notation"
CADENCE_NOTATION="$PWD/cadence-notation" CADENCE_ENGINE="$PWD/engine/bin/cadence-studio" ./desk
```

The engine's Rust tests run in the root flake's `cadence-studio` check, not here.

## Try an editable score

Cadence writes back to the linked file. Work on a copy in a **new** directory;
if the directory exists, pick another name. From an extracted Linux package:

```sh
mkdir "$HOME/Cadence sketch" &&
  install -m 600 examples/Example.score "$HOME/Cadence sketch/Song.score" &&
  CADENCE_BLOOD_PROJECT="$HOME/Cadence sketch/Song.score" ./cadence-blood
```

On NixOS, start at the source root (Git checkout or unpacked source):

```sh
mkdir "$HOME/Cadence sketch" &&
  install -m 600 blood/score/Example.score "$HOME/Cadence sketch/Song.score" &&
  CADENCE_BLOOD_PROJECT="$HOME/Cadence sketch/Song.score" ./cadence-blood
```

Change `E5` to `C5` on the `change 21` line and save. Only bar 6 changes.
Reload external edits in the text editor. Keep any `.score.cadence` companion
with its score. To check a copy, run `./cadence score check "$HOME/Cadence sketch/Song.score"`,
or on NixOS, build the app with
`app=$(nix build --no-link --print-out-paths 'path:.?dir=blood/platform#blood-sound')`
and run `"$app/bin/cadence" score check "$HOME/Cadence sketch/Song.score"`.

## Release archive

On Ubuntu 24.04:

```sh
blood/platform/release.py dist --label "$(git rev-parse --short HEAD)"
blood/platform/check/release.py dist/Cadence-Blood-*.tar.gz proof --song "Some song.cadence"
```

By default Grid audio stays in Rust. `--blood-sound` compiles `blood/sound` and
links it into the engine, so Grid instruments and effects run in Blood unless
Cadence starts with `CADENCE_GRID_DSP=rust`. Run `CADENCE_GRID_DSP=rust ./cadence`
in the package for the Rust desktop and Rust Grid. The experimental build uses
`target/blood-release` unless you set `CARGO_TARGET_DIR`, leaving the ordinary
`target/release/cadence` alone. No compiler or SDK ships. The Nix equivalent is
`nix run ./blood/platform#blood-sound`.

The window, `cadence-notation` and the Blood Grid kernel need a CPU with AVX2,
because Blood 0.0.19 always targets x86-64-v3.

The archive runs from any folder. The check needs Docker and opens the
packaged app, offline, on clean Ubuntu 24.04, Debian 13 and Fedora 43 images.

## The host patch

`linux-host.patch` changes Blood's Linux window code only, never its compiler:

- right and middle buttons, modifiers and horizontal scrolling;
- key releases, including those lost when the window loses focus;
- mouse cursors;
- larger per-frame drawing limits;
- fonts bundled with the app, in `fonts/` or `$BLOOD_UI_FONTS`. Characters missing
  from Inter come from DejaVu Sans; others, such as Chinese or emoji, show as boxes;
- the program name as the Wayland app ID.

When updating Blood, rebase the patch and run `dev input`. Blood compiles a
stub, without failing, for any native library whose headers it cannot find.
Both packages therefore check what was linked.
