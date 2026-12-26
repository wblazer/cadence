# Building the Blood desktop

Use the [native studio instructions](../studio/README.md#build) to build the app.
The Blood window (`cadence-window`) starts the Blood host (`cadence-studio`)
as a private child. The UI uses the third-party wgpu-native library.
The Ubuntu SDK downloads the library as a binary. Nix supplies it from nixpkgs.

Blood 0.0.19 is a pre-alpha, so the compiler, standard library, UI source and
native libraries are pinned by URL and SHA-256 in `pins.json`.

## Ubuntu 24.04

```sh
blood/platform/dev setup                                  # about 240 MiB, once
blood/platform/dev build --dev cadence.main -o "$PWD/desk"
```

Nothing is installed: the SDK lives in `~/.cache/cadence-blood`. After setup,
`CADENCE_BLOOD_OFFLINE=1` forbids downloads. `dev` copies `blood/` into a
scratch workspace before each compile and passes other arguments to `blood`.

- `dev test` runs every unit test in the tree. Add `blood test` arguments to
  run only some of the window's.
- `dev xvfb CMD` and `dev sway CMD` run a command on a private display with
  software Vulkan.
- `dev smoke` checks the C boundary and the upstream demo window.
- `dev input` checks mouse buttons, modifiers, scrolling, key releases, cursors
  and drawing limits on real X11 and Sway windows.

## NixOS

Run `nix build` at the source root. For a development shell use `nix develop`.
To iterate on the window without rebuilding the host:

```sh
nix build
nix develop
blood/platform/dev build --dev cadence.main -o "$PWD/desk"
CADENCE_CATALOG="$PWD/result/libexec/catalog" CADENCE_ENGINE="$PWD/result/libexec/cadence-studio" ./desk
```

`blood/platform/flake.nix` forwards to the root flake for existing consumers.
Keep both nixpkgs pins and lock files in sync when updating the SDK.

`dev test` works in the same shell: `nix develop --command blood/platform/dev test`.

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
Nix and the Linux kit therefore check what was linked.
