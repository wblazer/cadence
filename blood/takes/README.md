# Takes

`host` module, staged by the studio. The open editor holds an uncommitted document and bounded undo records (stack and donor mute, not sample copies). The committed project remains visible to history and agent queries. Auditions use the live renderer with a temporary loop and are never saved. Keep validates and commits once. Dry Print uses the shared offline renderer, creates a separate region and mutes, rather than replaces, the editable source.

The sole C adapter (`print.c`) turns a Blood byte slice into the renderer's frame-counted stereo float buffer on Linux x86-64. Render offsets, source rate, duration, publication, cleanup and project edits are in Blood. PCM for printing and microphone recordings goes through the existing imports path. Punch is initiated only by an explicit editor action. Each batch archives a single stereo WAV in Imports; individual lanes point to windows in one adopted sample. Set aside and discarding the draft retain the WAV.

Punch alignment uses the device's captured frame clock and the project's tempo map, not hardware latency calibration. The device exposes a single input peak. Capture is archived at stop, not periodically checkpointed. No input monitoring.

Run `check/stack.py` and `check/punch.py` with two arguments: the native studio executable and Salt Glass's `.cadence` file. Set `CADENCE_CATALOG` to the absolute catalog assets directory. These integration checks use private temporary homes, socket pairs, project copies and file-backed virtual ALSA only.
