# Play, shape and print CLAP devices

On x86-64 Linux, select a track and open **Sound → Plug-ins**. Start with
a Linux `.clap` file from a developer you trust. This is a native program,
not a Cadence musical extension or preset.

1. Drop the file on the studio. Alternatively, put it in the `plugins`
   folder of your Cadence data directory and choose **Find .clap files**.
   The folder path appears above the list. Choose **Installed** to list
   files in `~/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap` and the
   Linux Nix profile and system `lib/clap` folders. This only reads names
   in the top level of each folder. It never runs a plug-in automatically.
2. Check the full path and SHA-256 before **Trust & probe**. Trust applies
   on this machine to that build of the file, including the compatible
   devices it exports. This allows their use by songs and connected agents.
   Approved devices return on the shelf after restart. Use **…** beside
   a shelf entry to review or remove trust for its file.
3. Click **Insert**. An instrument replaces the built-in voice; it receives
   the piano roll, typing keyboard and played MIDI notes. Audio regions are
   mixed alongside it. Effects process that signal in order, before the FX
   Grid, internal inserts, fader and sends. Click **Add plug-in** to add
   another effect, use arrows to move it, or the dot to bypass a device.
   Choosing a built-in source, Grid instrument or preset bypasses the
   external instrument without removing it or its effects.
   A channel receiving an output or send can use internal effects, but
   cannot hold an external rack, even bypassed. Put external devices on
   its source tracks. A detector key alone does not count as an audio feed.
4. Drag a control, **Shift**-drag for fine adjustment or double-click for
   its initial value. A drag is one Undo. **Mix** blends dry and processed
   audio on effects and sets output level on instruments. The branching
   button maps an automatable control to **Motion**. Set the left value
   for Motion 0 and right for Motion 1, then draw **Automation → Motion**.
   Several controls can move together, including in opposite directions.
5. **Save sound** remembers the rack, or save the complete project. For a
   portable copy click **Print audio**. Cadence renders the song span through
   the rack onto a new audio track with the internal effects, routing and
   mix controls still editable. It mutes the source but keeps its notes,
   devices and settings. This is one undo. Save the resulting project. If
   you run out of embedded sample space, export aligned stems instead;
   stems include mix processing and tail time beyond the song end.
   If the source was a sidechain key, its listeners follow the printed
   track instead of the muted original. Undo restores those links too.

### Opening elsewhere or recovering

Only the approved identity, name, bypass, mix and explicit parameter values
and mappings travel in songs and patches. No executable, path, permission,
opaque plug-in state or proprietary preset data travels. A replacement file
must be approved again. A different build gets a different identity: insert
it deliberately; it cannot stand in for the old one. Dropping and approving
the **same** file at a different path reconnects old racks.

If an unmuted rack is missing, invalid or stops responding, other tracks
keep playing. That rack falls back to its dry input (no substitute synth
for a missing instrument). The original settings stay in the project.
Bypass or remove the unavailable device, restore the exact build or use a
printed track with the source muted. Listen, print and audio export report
unavailable active devices rather than silently baking a different sound.

### Shared controls

`cadence_plugins {}` lists approved devices, identity, kind, sample rate,
live track health and aligned frames. Pass `id` for `slot`, device latency
in frames, parameter IDs, native ranges and stepping;
both queries page with `offset` and `limit`. `cadence_track` returns the
current `plugins` array. Preserve unrelated devices when replacing it.
For example, after inspecting the track and finding an approved effect:

```js
const { data, revision } = await call("track", { track: 1 });
const { data: { slot, params } } = await call("plugins", { id: effectId });
const p = params.find(p => p.automatable && !p.stepped);
if (p) slot.params = [{ id: p.id, value: p.default, motion: p.max }];
await call("propose", {
  if_revision: revision, label: "Try the external effect",
  edits: [{ op: "plugin_rack", track: 1, plugins: [...(data.plugins ?? []), slot] }]
});
```

Compare takes with `cadence_listen`. Use `cadence_print_plugins` with
`track` and a fresh `if_revision` to print a committed track with the
musician's permission. Neither MCP nor a project can browse, trust, load
by path or change the approved shelf.

### Compatibility and boundaries

- CLAP 1.x native Linux single-file binaries, one mono or stereo main
  output, zero or one mono/stereo input, 32-bit float. Instruments need
  CLAP notes or MIDI 1 on the first input port.
  Cadence uses its own parameter editor. There is no vendor window,
  hardware authorization, external sample browser, multibus/sidechain,
  returned MIDI, dynamic port changes, opaque state load, VST or LV2.
- An isolated worker runs each active track rack. Each rack takes up to
  64 devices and 128 held notes. Up to 64 workers can run at once across
  playback, probing and offline jobs. If all are busy, print or bypass a
  rack first. With any rack active,
  the audio path uses aligned delay across tracks and click: three
  256-frame blocks (16 ms at 48 kHz) plus the longest reported rack delay
  rounded up to a block, plus the output device buffer. The editor shows
  the aligned time before the output buffer. For playing live, bypass
  high-latency effects or print them. Cadence also aligns each effect's
  dry blend to its wet output. Only fixed latency is supported: up to a
  second per rack and 64 MiB of additional compensation per mix. Cadence
  probes at 48 kHz and checks nonzero latency at 44.1 kHz to identify
  rate scaling. If activation reports an unexpected value or a device
  requests a live restart, the rack goes offline rather than sliding out
  of sync.
  Late blocks use dry input, never wait on the worker. The editor and
  `cadence_plugins` show missed blocks. Notes carry frame offsets;
  parameter/macro changes and tempo use block boundaries. Offline render
  uses the same worker DSP with pre-roll to remove the pipeline delay.
- `approved-clap.json` in the Cadence data directory is local policy:
  protect that directory and don't accept an approval file from a project
  or another person. A worker hashes the selected file into a sealed
  in-memory image, checks the approved SHA-256, then restricts access before
  loading code. Each descriptor probes separately. The worker has no
  desktop or device connection, inherits no environment, and uses Linux
  Landlock (ABI 3 or newer) and a seccomp syscall allowlist. It has only
  limited library reads and cannot start processes, create network sockets
  or write files. Systems lacking these controls fail closed.
- A device that needs its own threads, arbitrary dependencies, adjacent
  resources or license files may not work. Isolation reduces crash and
  access risk; it isn't a security guarantee. Code can consume CPU, read
  its track's audio and notes and produce loud output. Only approve known
  builds. Worker startup has a six-second deadline; individual audio
  exchanges time out after 750 ms off the audio thread. Stop other running
  studio instances when changing trust.
