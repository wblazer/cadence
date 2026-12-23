# Blood renderer · internal contract 1

One Blood static library, one package and namespace `cadence_sound`. I build and own the renderer and integration. You supply **only** the files under your listed subdirectory in an incremental bundle based on 9d1b870c68be. Test independently via a scratch staging tree: copy your files flat under `blood/sound/` alongside its existing sources, extend the scratch `package.blood` ffi symbols for your own needs (tell me what you added), run `blood/sound/build /absolute/path`. Use private scratch stubs or tests for the other owners' APIs; **do not ship** stubs, duplicate helpers or changes outside your folder. Final `blood/renderer/build` will gather these sources automatically. Prefix helper names, types, services with your domain. Existing `blood/sound` symbols (`Frame`, `Gate`, `Math`, `clean`, `tick`, `noise`, `clamp`, `wrap`, etc.) are in scope; also reserve `sine`, `sat`, `lerp`, `flush`, `square`, `wave`, `saw`, `Part`, `Voice`, `Target` for me.

Your public structs below must be **@repr(C) @derive(Copy)**, with default initializers on all fields, no references/str/bool/Vec, fixed arrays and scalar fields only, valid when zero initialized. Nested structs same. I supply all storage via zeroed slices, generated header and C `calloc` off callback, including scratch. All functions below are Blood source functions, not exports. Use `std.json.DocNode` in preparation only (`root` is whole native document, `node` a native track or graph). I can add your `needs { ... }` at my boundary — tell me service names. Return false on unsupported/invalid prepare input. No `fails`, arena, allocation, C callbacks, or I/O at render time, except libc math. *Every sample loop and DSP function runs in Blood.* I own all transport, time/tempo, events, automation lookup, voices, Kit, and shared ABI. You can contact Captain with adjustments.

## Grid owner · `blood/renderer/grid/*.blood`

Use existing `blood/sound` unmodified, including `Frame`, `tick`. Implement structs `GridProgram`, `GridState` and these functions, passing original non-null graph JSON, kind inferred from `fx`. I allocate programs and states separately for instrument and FX.

```blood
fn grid_compile(mut program: GridProgram, node: std.json.DocNode, sr: f32, fx: bool) -> bool
fn grid_start(mut state: GridState, program: GridProgram, key: f32, velocity: f32, seed: u32)
fn grid_play(mut state: GridState, program: GridProgram, frame: Frame) -> [f32; 2]
```

`grid_start` receives raw MIDI pitch. `grid_play` returns stereo **before** Cadence voice envelope/filter, or before FX wet blend. I pass `frame.step` = **pitch ratio** (not Hz); you multiply by your initialized base step. I pass `song`, `note`, `bar`, controls, performance fields, gate, `input`. You set `key`, `velocity`, `random` and step exactly as Rust. Check Rust FX for seed/pitch/gate etc and tell me what to pass. I provide a `grid_insert` bridge for mixer owner, owning wet blend and reset.

## Mixer owner · `blood/renderer/mixer/*.blood`

Implement `MixState` (single master/global), `MixStrip` (one per project track), `MixEffect` (one per insert, master included). I provide `MixLane` (per track) and `GridInsert` (per track) below. Your mixer owns all regular inserts, routing, delay/reverb, meters, smoothing, master guard. Prepare two passes: sizing in f32 elements, then set up zero-initialized state. `bpm` at prepare is project base bpm. If you need more arrays for routing, tell me.

```blood
fn mix_storage(root: std.json.DocNode, sr: f32) -> u64
fn mix_prepare(root: std.json.DocNode, sr: f32, mut state: MixState, mut strips: [MixStrip], mut effects: [MixEffect], mem_len: u64) -> bool
fn mix_reset(mut state: MixState, mut strips: [MixStrip], mut effects: [MixEffect])
fn mix_frame(mut state: MixState, mut strips: [MixStrip], mut effects: [MixEffect], mut mem: [f32], mut lanes: [MixLane], mut grid: [GridInsert], beat: f64, bpm: f32, control: bool, snap: bool, click: f32, master: f32) -> [f32; 2]
```

`lanes[i]` fields: `input: [f32; 2]` summed voice/region input, `level: [f32; 2]` unsmoothed target **including pan and gain, not mute/solo** (you handle mixer enable/solo/mute), `delay: f32`, `reverb: f32` unsmoothed targets, `meter: [f32; 2]` and `last: [f32; 2]` you write. I supply `fn grid_insert(mut fx: GridInsert, input: [f32; 2], beat: f64, smooth: f32) -> [f32; 2]` (call before rack, pass `mut grid[i]`, no needs except existing `Math`). `control` every 32 rendered frames or loop wrap; `snap` true on initial start & seek, initialize levels. I give exact beat, current bpm, click and master gain. I do final transport declick, master meter, and offline fade.

## Media owner · `blood/renderer/media/*.blood`

Implement `MediaTrack` (per track including sampler), `MediaRegion` (one per clip with audio), `MediaHead` (per sampler voice). I allocate one `[f32]` for all PCM. Focus on real kit native embedded PCM, normal audio regions and sampler first. External access **only** via a separately agreed trusted loader; no arbitrary path opens.

```blood
fn media_storage(root: std.json.DocNode) -> u64
fn media_prepare(root: std.json.DocNode, sr: f32, mut tracks: [MediaTrack], mut regions: [MediaRegion], mut pcm: [f32]) -> bool
fn media_mix(regions: [MediaRegion], pcm: [f32], mut lanes: [MixLane], seconds: f64, half_sample: f64)
fn media_start(mut head: MediaHead, track: MediaTrack, key: i32, elapsed: f64, sr: f32)
fn media_step(mut head: MediaHead, track: MediaTrack, pcm: [f32], pitch: f32) -> [f32; 2]
fn media_done(head: MediaHead) -> bool
```

`media_mix` adds into `lanes[i].input` per sample, exact seconds since beat 0. I provide `fn seconds_at(root: std.json.DocNode, beat: f64) -> f64` during prepare. `media_step` returns stereo raw sampler frame before side width and filters. Let me know if more arrays needed. I own voice note lifecycle.
