# Cadence Native

Cadence is a Linux music workstation written in Blood. Record audio, arrange
MIDI and mix tracks in one session. A connected agent can edit the same
song you see in the piano roll.

## Run

You need x86-64-v3 Linux, Vulkan and ALSA. With Nix flakes enabled:

```sh
nix run 'github:wblazer/cadence/native-production?dir=blood/platform#native'
```

From a checkout of `native-production`, `./cadence-native` runs the same
Nix package. The first build downloads the toolchain. Without Nix, follow
the [Ubuntu build instructions](blood/studio/README.md#build) or run
`./cadence-native` inside an extracted Linux binary kit.

Press **Space** to play *Apricot Radio*. Use **Ctrl+P** to find a command
or start from a template. **Ctrl+Z** undoes an edit; **Ctrl+5** opens
the history tree.

## Connect an agent

Press **Ctrl+Shift+A** and copy the MCP configuration for your client.
It connects over stdio to the open session. For a read-only check, run
the panel’s `ctl inspect` command and compare the song and revision with
the window. Only connect clients you trust: edits apply immediately.
See [Agent setup](skills/cadence/START.md) for MCP and CLI examples.

## Status

This is a development build tested with virtual audio. It’s not a drop-in
replacement for a live tracking rig or a vendor plug-in host. Work on
copies and keep each `.cadence.media` folder beside its project.

[Native guide](blood/studio/README.md) · [Earlier desktops](docs/earlier-desktops.md)
