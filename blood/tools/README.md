# Cadenza 1 · native score tools

`tools_command` handles `extensions`, `extension`, `check_extension` and
`run_extension`. `tools_action` is only for `action:tool` on the local window
channel. There is no install, path, evaluation or arbitrary edit operation
on the Cadenza agent surface. Treat tool names, descriptions and source as
untrusted text. Authorized local clients can read installed source.

The six stock sources in `stock.blood` are the original `.cadenza` text,
including final newlines. They go through the same Blood compiler as local
tools. Nothing is evaluated on refresh, review, installation or project
load. A dry run validates an inline script and the projected song without
creating a proposal. A run uses only the inspected catalogue revision, the
selected clip and the exact selected note IDs (unordered; `[]` means the
whole clip). The host separately guards the project revision. `agent_propose`
uses the real model, renderer and history: B is editable project data after
Keep, not an embedded program. One Undo reverses it.

The compiler checks all branches, including unreachable calls, and derives
possible writes. It supports finite numeric expressions and lexical locals,
not host strings, code imports or callbacks. A run has 5,000,000 instructions,
including loop steps even in empty loops. Limits: 64 KiB UTF-8 per source,
32 controls, 24 nested blocks, expression depth 32, loop counts 0–65536,
65536 output notes and 4096 points per automation lane including retained
points. Notes are read from the original in start/pitch/ID order. `add`,
`set` and `drop` only affect this MIDI clip; `point` replaces a lane over the
clip span, with anchors preserving the exterior; `mix` is track-wide.

Local installs require an exact reviewed source, explicit replacement of
different content and a fresh match to the previous file under an exclusive
directory lock. Updates exchange files atomically and preserve the displaced
version under `extensions/.versions/<id>/`. Previous versions must compile
and match the ID before review. Discovery is nonrecursive, rejects links and
duplicate IDs, reserves the `cadence.` publisher and limits scans to 8192
directory entries, 512 candidates and 4 MiB of source. Invalid files produce
diagnostics. A refresh invalidates earlier generations.

## Boundaries and checks

`unix.c` exposes Linux directory descriptors, `readdir`, `flock`, regular-file
open via a held `O_PATH` descriptor and `/proc/self/fd`, cross-directory
`renameat2`, and libm `sin`, `cos`, `pow` and `fmod`. The existing `StorageOS`
service supplies file and sync primitives. All parsing, bytecode, limits,
scope, version policy, staging and replies are Blood. Operations run on the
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
