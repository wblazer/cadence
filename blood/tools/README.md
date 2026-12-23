# Cadenza 1 · native score tools

The window and authorized MCP clients share `tools_command`. Tool names,
descriptions and source are untrusted text. No command takes a file path,
loads native code, invokes a shell or grants plug-in access. Importing a
local file is a window-only `action:tool` operation via `tools_action`.

The six stock sources in `stock.blood` are the original `.cadenza` text,
including final newlines. They go through the same Blood compiler as local
tools. Nothing is evaluated on refresh, review, installation or project
load. A dry run validates an inline script without changing the song.
Both the window and MCP apply a run immediately as one ordinary undoable
edit using the shared host. A saved song contains the edits, not an
embedded program.

## MCP

Use `cadence_` before each command name. For both writes, pass the current
project `if_revision` alongside the catalogue `generation`:

- `extensions` lists IDs and generation. `refresh:true` rescans the managed
  directory and invalidates older generations.
- `extension` takes `id` and returns source, manifest, possible writes,
  generation and selection. `previous:true` reads the most recent archived
  version of the same local ID. It does not change the installed tool.
- `check_extension` takes `source` and optional numeric `params` and uint32
  `seed`. It validates the projected model and returns a summary with
  `applied:false`. It neither installs nor changes history.
- `install_extension` takes `source` and `generation`. It compiles the
  source and installs it by manifest ID, returning `id`, managed `file`
  name, new `generation`, `changed`, `replaced` and `writes`. For different
  bytes at an existing ID, specify `replace:true`. To roll back, pass the
  previous source and its generation with `replace:true`; the displaced
  source becomes the new previous version. Installing does not require
  a window action or change song history.
- `run_extension` takes `id`, `generation`, selected `clip`, exact selected
  `notes` (unordered IDs; `[]` means the whole clip), and optional `params`
  and `seed`. It returns the shared commit receipt plus `id` and `summary`.
  `undo` and `redo` act on the song, not on installed source.

The compiler checks all branches, including unreachable calls, and derives
possible writes. It supports finite numeric expressions and lexical locals,
not host strings, code imports or callbacks. A run has 5,000,000 instructions,
including loop steps even in empty loops. Limits: 64 KiB UTF-8 per source,
32 controls, 24 nested blocks, expression depth 32, loop counts 0–65536,
65536 output notes and 4096 points per automation lane including retained
points. Notes are read from the original in start/pitch/ID order. `add`,
`set` and `drop` only affect this MIDI clip; `point` replaces a lane over the
clip span, with anchors preserving the exterior; `mix` is track-wide.

The window installs exactly the source it displayed. Both install paths
match the previous filename and bytes under an exclusive directory lock.
Updates exchange files atomically and preserve the displaced
version under `extensions/.versions/<id>/`. Previous versions must compile
and match the ID before use. Discovery is nonrecursive, rejects links and
duplicate IDs, reserves the `cadence.` publisher and limits scans to 8192
directory entries, 512 candidates and 4 MiB of source. Invalid files produce
diagnostics. A refresh invalidates earlier generations.

## Boundaries and checks

`unix.c` exposes Linux directory descriptors, `readdir`, `flock`, regular-file
open via a held `O_PATH` descriptor and `/proc/self/fd`, cross-directory
`renameat2`, and libm `sin`, `cos`, `pow` and `fmod`. The existing `StorageOS`
service supplies file and sync primitives. All parsing, bytecode, limits,
scope, version policy, edit construction and replies are Blood. Operations run on the
serialized control thread, never in a callback. A large scan or expensive
tool can delay other commands. No Rust Cadence code or script runner is used.

Stage `tools` with the other host modules, `ToolsIO` in `HostIO`, and
`tools: ToolsState = ToolsState {}` on the host. Test a built standalone host
and the real Apricot Radio catalogue with:

```sh
python3 blood/tools/check.py /path/to/cadence-studio blood/catalog/assets
```

This is a test client only. It starts the silent host with a private temporary
profile, an editor socketpair and an MCP process. `compiler_tests.blood` adds
Blood test roots for the compiler and score VM.
