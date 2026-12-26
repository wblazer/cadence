# Cadence Native

Cadence is a Linux music workstation written in Blood. Record audio, arrange
MIDI and mix tracks in one session. A connected agent can edit the same
song you see in the piano roll.

## Run

You need x86-64-v3 Linux, Vulkan and ALSA. With Nix flakes enabled:

```sh
nix run github:wblazer/cadence
```

From a checkout, `nix build` builds Cadence Native and `./cadence-native`
runs it. The first build downloads the toolchain. Without Nix, follow
the [Ubuntu build instructions](blood/studio/README.md#build) or run
`./cadence-native` inside an extracted Linux binary kit.

Press **Space** to play *Apricot Radio*. Use **Ctrl+P** to find a command
or start from a template. **Ctrl+Z** undoes an edit; **Ctrl+5** opens
the history tree.

## NixOS

Add `inputs.cadence.url = "github:wblazer/cadence";` to your flake. Pass
`inputs` to your configuration and include
`inputs.cadence.packages.x86_64-linux.default` in `environment.systemPackages`.
The installed command is `cadence-native`. The `native` package alias and
the `?dir=blood/platform#native` entry point select the same build.

## Connect an agent

Open the song menu and choose **Agent connection…** (or find it with
**Ctrl+P**), then copy the MCP configuration for your client.
It connects over stdio to the open session. For a read-only check, run
the panel’s `ctl inspect` command and compare the song and revision with
the window. Only connect clients you trust: edits apply immediately.
See [Agent setup](skills/cadence/START.md) for MCP and CLI examples.

## Status

This is a development build tested with virtual audio. It’s not a drop-in
replacement for a live tracking rig or a vendor plug-in host. Work on
copies and keep each `.cadence.media` folder beside its project.

[Editing guide](blood/README.md) · [Build and test](blood/studio/README.md)

The earlier [Rust desktop](https://github.com/wblazer/cadence/tree/rust-legacy)
and [Blood desktop with Rust host](https://github.com/wblazer/cadence/tree/blood-studio)
are preserved on separate branches.
