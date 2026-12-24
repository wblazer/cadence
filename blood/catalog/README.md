# Factory library

Set `CADENCE_CATALOG` to the absolute path of the packaged `assets` directory.
Treat the directory as read-only. Open an editable copy, never save into the
catalog. Verify the installed contents against this source manifest with
`(cd "$CADENCE_CATALOG" && sha256sum -c /path/to/blood/catalog/SHA256SUMS)`.

These are data, not build outputs. The musical sources are the Cadence 0.2.0
factory library at `9d1b870c68be128dc3e0370bca89885b7bb6fcc7` (unchanged from
`ce23c3e` in `crates/core/src/library` and `crates/grid/src/presets*`).
No generator or reference executable is needed to build or run Cadence.

* `songs.json` lists native v1 projects in the original Studio order
  (`crates/studio/src/studio.rs`: `library::songs()` followed by `kite_string()`).
  Apricot Radio is the opening project. The first four projects were serialized
  directly from their reference documents once. Six Forty-Six and Kite String
  are byte-for-byte copies of the embedded native files.
* `presets.json` contains all 64 named patches from `library::presets()`,
  including nested circuits and the original Apricot Vox sample. The same
  vowel is embedded in Apricot Radio: 9,600 stereo frames at 16 kHz,
  decoded `pcm_f32le` SHA-256
  `336ec859570cff558b724a9701ede7c0d5e8d815f791ec0eef17befec9bd8c68`.
  No files in the catalog depend on external media.
* `graphs.json` and `fx_graphs.json` preserve the seven instrument and four
  effect entries from `cadence_grid::presets()` and `effect_presets()`.

All ten files were read back in the offline reference harness. Each document,
patch and circuit passed its original validator and equaled the corresponding
typed reference value, including sample frames and list order.

## Production library

`production.py` runs during `blood/studio/build`. It checks the banks in `production/*.json` and embeds device controls, instrument presets and insert chains into the temporary host build. Editing a JSON bank next to a running studio does not change its devices. Rebuild the matching renderer and studio together. The original `assets/presets.json` remains separate.

`library` lists the original songs first, then starters from `assets/templates.json` with `template:true`, then alternate mixes from `assets/mixes.json` with `mix:true` and the original song name in `origin`. Open any of these with `song` as a detached copy. The build checks each mix against the original clips and clock and rejects external plug-ins or added sample content. Device and preset IDs should not replace legacy names. The `production` command exposes the new banks; `production kind=...` limits results to the named device and associated presets and chains.

## Grid validation

Stage `graph.blood` in the `host` package with `blood/model/json.blood`.
`catalog_graph_check(graph: str, fx: bool) -> str` takes a raw v1 graph,
not a patch. Pass `false` for `graph`, `true` for `fx_graph`. It returns
`""` on success and a human-readable reason otherwise. The function performs
no I/O, mutates no project state and does not consult the factory files.
It checks the wire format and parameter domains, then resolves all cables
(including parked nodes) in dependency order and checks both FX outputs
for an audio path. The audio renderer compiles the circuit separately.

For focused tests add `graph_tests.blood` to the same staging directory
and run `blood test <staged-path>/graph_tests.blood --release --engine native`
from the Blood SDK workspace. Omit the test file from the studio build.
