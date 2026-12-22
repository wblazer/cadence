# Cadence Studio on NixOS

For x86_64 Linux with Nix flakes enabled. The checkout launcher `./cadence`
still works separately. From a clean source archive or a Git checkout with
all the source, assets and Nix files tracked:

```sh
nix build --max-jobs 1 --cores 2
./result/bin/cadence-studio
```

Or `nix run .` to launch without a result link. Add `-- --silent` to
`nix run .` for a session without an audio device. The first build fetches
locked dependencies, compiles Rust and runs the workspace tests. Subsequent
launches via the built executable need neither the checkout nor a compiler.
Use the full path to `result/bin/cadence-studio` from another directory.
Don't copy the executable out of the Nix store on its own.

Use **`cadence-studio`** in place of `cadence` or `./cadence` in help
examples. Bare `cadence` can launch KXStudio. With the studio open,
run `./result/bin/cadence-studio ctl status`
or choose **Agent → Copy MCP config** for a trusted client. The copied
`libexec` path is intentional. Keep the build link or a profile reference
while using it, and copy the config again after an upgrade.
**Agent → Copy OpenCode** also points to the bundled skill next to that
executable. See `./result/libexec/skills/cadence/START.md` for setup.

For declarative use, add `cadence.packages.x86_64-linux.default` to your
package list, where `cadence` is this flake input. The package includes the
**Cadence Studio** desktop entry and icons (`dev.cadence.Studio`).
Building or running alone does not install a menu entry, edit profiles,
change audio routing or configure your window manager.

Nix reads Git-tracked files only in a Git checkout. For an extracted
non-Git source, keep private files and build outputs outside the directory:
Nix can copy the whole flake to its store before applying the build filter.
The package pins nixpkgs via `flake.lock` and uses `Cargo.lock` plus the
Rune source hash in `nix/package.nix`. Update the hash when changing Rune.
