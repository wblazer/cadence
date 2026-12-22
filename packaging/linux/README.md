# Cadence · Linux x86-64 release

For the release builder, not for the listener. Build on a clean Ubuntu 24.04
x86-64 host with native Rust/Cargo (tested with 1.99.0, including its
`share/doc/rust/COPYRIGHT-library.html`), Python 3.12 and GNU tools. Use a
generic target: no `RUSTFLAGS`, custom link flags, Nix shell or `target-cpu=native`.
The builder needs network access until the locked dependencies are cached.

```sh
sudo apt-get install build-essential pkg-config libasound2-dev git ca-certificates python3
python3 packaging/linux/package.py . dist --label "$(git rev-parse --short HEAD)"
```

Or pass a **trusted** `cadence-checkpoint.tar.gz` in place of `.` and an
explicit revision as `--label`. A source archive is checked for path traversal
and links, then extracted into a fresh directory; like any Cargo build, this
runs its build scripts. `CARGO_TARGET_DIR` overrides the build cache (use an
absolute path); the default for archive inputs is `$XDG_CACHE_HOME/cadence-linux`
or `~/.cache/cadence-linux`. To repeat without network, set `CARGO_NET_OFFLINE=true`.
Archive and checkout inputs both use `cargo build --locked --release -p cadence`.

The Linux package contains the actual ELF executable at `Cadence/cadence`.
It does not invoke the source launcher, run install hooks or change desktop
settings. A `.desktop` file cannot reliably refer to an arbitrary extraction
path. For an optional menu entry, point a desktop menu editor at the absolute
path to this executable, not the conflicting system `cadence` command.
Use `Cadence.png` for that entry with the ID `dev.cadence.Studio`.
`--icon /path/to/other.png` (or `.svg`) overrides the included artwork for
that entry; it does not modify Rune's window icon. Check any new dependency or asset
notices before distributing. No license is assigned to the application.

## Isolated verification

```sh
sudo apt-get install bubblewrap python3-pil xvfb xdotool x11-utils weston \
  libxkbcommon-x11-0 libwayland-client0 libvulkan1 mesa-vulkan-drivers
python3 packaging/linux/check.py dist/Cadence-*.tar.gz proof
```

Use one archive at a time. Run as a normal user on a host permitting Bubblewrap
user namespaces. The checker verifies the sibling SHA-256 file and mounts only
the extracted release (read-only), test script, proof directory, system tools,
libraries and selected system configuration. The network, displays, runtime
directory, home, `/tmp` and devices are private. It saves `proof/first-run.png`
and `proof/native.log`. Test projects and WAVs are discarded. The studio's
separate bridge regression suite can also target a temporary extraction:

```sh
tmp=$(mktemp -d)
tar -xzf dist/Cadence-*.tar.gz -C "$tmp"
cargo build --locked -p cadence-clap --example calibration
node crates/bridge/tests/studio.mjs "$tmp/Cadence/cadence"
rm -r -- "$tmp"
```

Only that additional test needs Node. No build or test tools ship with the app.
