# Grid in Blood

`cadence_sound` is the audio kernel of Cadence's Grid, ported from `VoiceState::run` in
`crates/grid/src/dsp.rs`: all 22 modules, for Grid instruments and Grid track effects. It is off
by default. Rust still owns graph validation and scheduling, coefficients, the output stage,
voices, the mixer, plug-ins and devices, and every built-in instrument that isn't a Grid patch.

## Build and check

```sh
blood/platform/dev setup                        # once, pinned compiler
blood/sound/build /absolute/dir                 # libcadence_sound.a and cadence_sound.h
export CADENCE_BLOOD_SOUND=/absolute/dir
cargo test --locked --release -p cadence-grid --features blood-sound
cargo build --locked --release -p cadence --features cadence-grid/blood-sound
```

Without the feature nothing here is compiled or linked, and Blood isn't needed.

## Choose at launch

A build that includes the kernel uses it. To play Grid through Rust without changing the binary or
the song, start it with `CADENCE_GRID_DSP=rust ./cadence`. An unknown value also means Rust.

The variable is read once per process, when the first Grid program is compiled off the audio
thread. One stderr line then confirms the choice: `Cadence Grid DSP: Blood` or
`Cadence Grid DSP: Rust (reason)`. Rust callers can read `cadence_grid::dsp_engine()`, which is
always `"rust"` in a build without the feature. Leave the variable unset for the parity tests.

## Tests

- `CADENCE_PARITY_ROUNDS=20000` widens the random-graph test (default 400). Every cable value and
  all module state must equal Rust's, bit for bit.
- `blood/sound/compare RUST_CADENCE BLOOD_CADENCE SESSION.cadence...` exports sessions through two
  builds and compares the files.
- `blood/sound/abi_test.c` calls the C ABI from foreign threads and counts heap calls.
- `cargo test --release -p cadence-grid --features blood-sound --lib -- --ignored --nocapture kernel_cost`
  prints nanoseconds per frame.

## ABI

| Symbol | Use |
| --- | --- |
| `cadence_grid_check_v1` | Once per program, off the audio thread. Rejects unknown modules, forward cables and bad lengths. |
| `cadence_grid_tick_v1` | One frame. The renderer calls it per voice and sample. No trap boundary or arena. |
| `cadence_grid_run_v1` | Up to 4,096 frames, with Blood's trap boundary. Tests only: the renderer is sample-based. |

The host owns all memory. `crates/grid/blood-abi` is the only unsafe Rust; Grid itself keeps
`forbid(unsafe_code)`.

## Limits

- Linux x86-64. The archive targets x86-64-v3 (AVX2). On an older CPU, or if the check refuses a
  program, that program plays through Rust.
- A trap inside `cadence_grid_tick_v1` ends the process. The check and the fixed buffer sizes are
  there to make one unreachable; that is tested, not proven.
- `cadence_grid_tick_v1` is a `signal_safe` `@c_fn`, because an ordinary Blood 0.0.19 export adds
  a `setjmp` and thread-local bookkeeping to every call. Such symbols are hidden and absent from
  the generated header, so this works from the static archive, not a shared library.
