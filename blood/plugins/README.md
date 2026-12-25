# Isolated native racks

`blood/plugins/build OUT` builds `cadence-plugin-worker` with the pinned Blood SDK, the shared `blood/model/json.blood`, a C++17 compiler, OpenSSL 3 and the existing `vendor/vst3/` ABI bridge. Ship it beside `cadence-studio`. No Cargo or Rust compiler is used for the application.

The worker is a Blood program. It stages the reviewed images, verifies digests, decides the policy, enumerates devices, checks descriptors, probes processing and latency, builds the chain, maps parameters, delays dry signals, blends stereo audio and rejects unsafe output. `worker/abi.c` handles native function tables, extensions, callbacks and event/parameter structs. `worker/sandbox.c` implements the Linux OS restrictions and packet I/O. `image.c` binds regular-file, sealed-memfd and EVP SHA-256 operations. `render/ipc.c` binds local sequenced-packet sockets, child lifecycle and bounded waits. Only the worker links the plug-in ABIs. No in-process, network, or unsandboxed fallback.

The worker runs with no environment, working directory `/`, a socket on stdin, null stdout/stderr, no inherited descriptors, no new privileges, parent-death kill, no dumps and resource limits. It verifies a sealed copy of each distinct image before loading any. Landlock ABI ≥3 restricts CLAP to system runtime reads and sealed images. Any VST3 module removes directory access for the whole rack. A seccomp allowlist excludes process creation, opening sockets, writable file opens, and additional metadata queries in VST3 mode. Isolation reduces risk; approve only known builds. As in the original, untrusted code can consume CPU and has access to its track’s audio and notes.

## Control and rendering

`shelf.blood` owns top-level discovery, canonical bundle selection, explicit review and trust, persistent `approved-clap.json` validation, atomic storage and removal. Probes get at most six seconds each, within a shared twenty-second worker budget. It uses the same SHA-256 class identities as the original implementation. Only the trusted window action `plugin` receives file paths or changes approvals. Commands and projects only use device IDs. `commands.blood` gates agent edits, hand edits and previews and serves paginated descriptors and health; `plugins` never returns paths. New active settings require the approved file to match. Revocation disconnects both live and offline workers and reactivates the project with the new shelf. As with the original, close other studio instances before changing trust.

`render/*.blood` is compiled into the renderer. It reads the process-local approval records registered by the studio (not a path supplied by a project), sends 256-frame audio and timed events to the isolated worker, aligns lanes and click, and compensates the delay when offline. No worker launch, locks or blocking receive on the live sample path. Preparation is synchronous off that path. Late live blocks use aligned dry input, never an internal substitute instrument, and the shelf reports misses. Active unavailable racks prevent offline use. Consumers must check `cadence_renderer_failed` after rendering. `print.c` only adapts the renderer’s C ABI for the studio. `print.blood` drives that pre-mix tap, checks sound, health and staleness, uses the import sink for embedded or managed media and commits one undoable edit with routing and detector transfer. `print_track` advances cooperatively in 4096-frame chunks; `print_plugins` is the older synchronous exact-song command without release. Preparation, slow media, a worker timeout or the final commit can momentarily delay control input; this is not a hard real-time guarantee.

`worker/clap/` is the unmodified subset of [CLAP 1.2.7](https://github.com/free-audio/clap/tree/1.2.7/include/clap) headers used here, MIT, with its license. Source tarball SHA-256 `77fe893cbe6973afa85c736bc50f2a96888ba238b29b6aec8ecb60f81e2e899d`. See also the [Steinberg interfaces and license](../../vendor/vst3/README.md). VST is a registered trademark of Steinberg Media Technologies GmbH.

For regression tests use the synthetic calibration fixture, not a real plug-in.
In a private, unprivileged x86-64 Linux guest with Landlock ABI 3+, run from
the source root with the built worker in `OUT`:

```sh
cc -std=gnu11 -shared -fPIC blood/plugins/check/calibration.c -o Calibration.clap
cc -std=gnu11 blood/plugins/check/worker.c -o OUT/check-worker
OUT/check-worker "$PWD/Calibration.clap" "$(sha256sum Calibration.clap | cut -d' ' -f1)"
```

The check uses the fixture's fault-injection controls. A missing kernel capability exercises the refusal case only.

In the same private guest, run `python3 blood/plugins/check/host.py OUT/cadence-studio Calibration.clap guest`. This exercises the real silent window protocol, not a UI click-through. Use `unsupported` instead of `guest` on kernels with Landlock ABI <3 to check fail-closed probing and built-in printing. Both modes create a new private library and socket, not an existing profile.

For the renderer's note-order regression, stage `check/events.blood` alongside the Blood sources in the temporary `blood/sound` workspace created by `blood/renderer/build`. Run `blood test --release blood/sound/events.blood` there using the same SDK. The check examines the actual note packets before IPC and does not load a device.
