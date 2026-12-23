# Linux audio

`blood/device/build OUT` builds the Blood stream loops and WAV encoder. Link
`libcadence_device.a` before `libcadence_renderer.a`, ALSA, libm, pthreads
and libdl. Put `cadence_device.h` and `renderer.h` on the include path for
`pcm.c`. The driver build uses binutils to hide the embedded Blood runtime
from the other Blood libraries and the host.

The `host` package stages `device.blood` with its other modules. `DeviceIO`
belongs in the root provider. The serialized control thread owns one device
session and can synchronously export with a separate offline renderer.
`device_start` sets the trusted cache directory from storage before loading.
New projects are prepared before touching the live handle. `device_load`
errors leave that handle unchanged. After opening a different song the caller
should stop and seek explicitly. A missing output is not a load error: the
transport continues at the same rate with an unavailable-device diagnostic.
Silent mode never opens or scans hardware.

`pcm.c` binds the renderer ABI, threads, ALSA, mapped review buffers and
transactional file writes. Only the output thread drives live rendering,
transport and meter reads. Commands enter a bounded FIFO; its producer waits
when full. The renderer runs outside the mutex; each block publishes a meter
snapshot and signals any pending swap. The thread is not hard real time:
the block boundary uses a mutex, review can page fault, and ALSA may block.
An interrupted recording exposes its partial audio for review, not silence
inserted to disguise a dropout. Keep creates a private WAV for the host to
import at `device.take_beat`. Temporary capture storage and exports need
local disk space. Files use ordinary RIFF stereo PCM24 (not RF64).

`python3 blood/device/check/run.py OUT PROJECT.cadence` tests a **built**
renderer and driver on a self-contained song with audible content. It uses
only a private ALSA file/null configuration. Supply any extra libraries
needed by the renderer after the project argument.
