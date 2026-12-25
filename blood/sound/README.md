# Grid in Blood

The [renderer](../renderer/API.md) compiles this kernel into `cadence_sound`
for Grid instruments and track effects. To check its standalone ABI:

```sh
out="$PWD/target/grid"
blood/sound/build "$out"
cc -O2 -I "$out" blood/sound/abi_test.c "$out/libcadence_sound.a" -lm -lpthread -o "$out/abi_test"
"$out/abi_test"
```

## ABI

| Symbol | Use |
| --- | --- |
| `cadence_grid_check_v1` | Once per program, off the audio thread. Rejects unknown modules, forward cables and bad lengths. |
| `cadence_grid_tick_v1` | One frame. The renderer calls it per voice and sample. No trap boundary or arena. |
| `cadence_grid_run_v1` | Up to 4,096 frames, with Blood's trap boundary. Tests only: the renderer is sample-based. |

The host owns all memory.

## Limits

- Linux x86-64. The archive targets x86-64-v3 (AVX2).
- A trap inside `cadence_grid_tick_v1` ends the process. The check and the fixed buffer sizes are
  there to make one unreachable; that is tested, not proven.
- `cadence_grid_tick_v1` is a `signal_safe` `@c_fn`, because an ordinary Blood 0.0.19 export adds
  a `setjmp` and thread-local bookkeeping to every call. Such symbols are hidden and absent from
  the generated header, so this works from the static archive, not a shared library.
