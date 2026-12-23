# Linux audio

`blood/device/build OUT` builds the Blood stream loops and WAV encoder. Link
`libcadence_device.a` before `libcadence_renderer.a`, ALSA, libm, pthreads
and libdl. Put `cadence_device.h` and `renderer.h` on the include path for
`pcm.c`. The driver build uses binutils to hide the embedded Blood runtime
from the other Blood libraries and the host.

The `host` package stages `device.blood` with its other modules. `DeviceIO`
belongs in the root provider. The serialized control thread owns one device
session and can synchronously export with a separate offline renderer.
`device_bounce` handles preview, full/loop/selection/custom spans and exact
or release tails. It warms the offline renderer from zero to preserve
delay and reverb history. The host supplies an authorized absolute target;
publication uses `RENAME_NOREPLACE` unless explicitly confirmed.
`device_start` sets the trusted cache directory from storage before loading.
New projects are prepared before touching the live handle. `device_load`
errors leave that handle unchanged. After opening a different song the caller
should stop and seek explicitly. A missing output is not a load error: the
transport continues at the same rate with an unavailable-device diagnostic.
Silent mode never opens or scans hardware.

`pcm.c` binds the renderer ABI, threads, ALSA, mapped review buffers and
transactional file writes. Only the output thread drives live rendering,
transport and meter reads. Commands enter a bounded FIFO; its producer waits
when full. Each completed block publishes a meter
snapshot. The producer and consumer exchange a third buffer atomically;
neither can overwrite the other's buffer. A hazard pointer pins the current
renderer across a block. Only the control thread waits to reclaim the old
renderer or review mapping. There is no application mutex or heap allocation
in the steady-state output loop. This is not hard real time: review can page
fault and the ALSA library can block.
An interrupted recording exposes its partial audio for review, not silence
inserted to disguise a dropout. Keep creates a private WAV for the host to
import at `device.take_beat`. Temporary capture storage and exports need
local disk space. Files use ordinary RIFF stereo PCM24 (not RF64).

For punch, `device_tick` exposes `input_left`, `input_right` (selected
channel peaks; mono duplicated), `capture_offset` (seconds) and
`capture_aligned`. The corresponding optional snapshot indices are 9–12.
Index 5 remains the larger peak. When aligned, the signed offset is the
first output frame of the latest explicit play command during the take
minus the first captured frame. Add backing pre-roll separately. A second
play command, e.g. after count-in, requires a new snapshot and anchor.
Both clocks are monotonic estimates corrected by the ALSA queue depths
where available. File/null ports use software time. Missing timestamps
leave alignment false. This is not a measurement of acoustic or total
hardware latency, later interruptions or clock drift.

Only the internal recording checkpoint owner may call
`int32_t cadence_device_capture_fd(void)` on the serialized control thread
during recording. It opens the pinned temporary capture read-only and
close-on-exec through Linux `/proc/self/fd`, returning −1 on failure.
Keep it private, use `pread`, and close it after checkpointing. This file
has no header: stereo IEEE f32 little-endian L,R at the output rate, 8
bytes/frame, selected mono duplicated. Only the first `fstat` size rounded
down to a multiple of 8 is readable. Capture seconds may also count a
buffered suffix. Stop joins and flushes; the existing descriptor then sees
the complete prefix. Never pass a descriptor or a file path to UI or agents.

`python3 blood/device/check/run.py OUT PROJECT.cadence` tests a **built**
renderer and driver on a self-contained song with audible content. It uses
only a private ALSA file/null configuration. Supply any extra libraries
needed by the renderer after the project argument.

`python3 blood/device/check/interrupt.py OUT/cadence-studio blood/catalog/assets/apricot-radio.cadence`
checks the running host with isolated ALSA file output. A playback underrun
can surface on write or while waiting for space. Both count as an xrun and
retry the unwritten audio after preparing the stream. A disconnected device
or failed prepare requires Reconnect. Capture overruns still interrupt the take.

On an ALSA I/O plug-in such as PipeWire, the downstream delay at underrun
can exceed the entire negotiated playback buffer. Preparing the same small
buffer can then leave a gap on every graph cycle. In this case only, the
output thread tries a larger queue once per connection, bounded by the
1,536 frames already used for Mix. This can add playback latency. The
renderer block, selected profile, recording configuration and system
settings stay unchanged. A rejected size (`EINVAL`) retries the original
size. Other reconfiguration failures report output loss.

With ALSA headers and the built device and renderer headers in `OUT`, run
the isolated recovery check (success, unsupported size and I/O failure):

```
cc -I "$OUT" -O2 -ffunction-sections -fdata-sections -Wl,--gc-sections \
    blood/device/check/quantum.c -o "$OUT/quantum"
"$OUT/quantum" && "$OUT/quantum" 22 && "$OUT/quantum" 5
```
