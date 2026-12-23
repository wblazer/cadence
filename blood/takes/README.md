# Takes

`host` module, staged by the studio. The open editor holds an uncommitted document and bounded undo records (stack and donor mute, not sample copies). The committed project remains visible to history and agent queries. Auditions use the live renderer with a temporary loop and are never saved. Keep validates and commits once. Dry Print uses the shared offline renderer, creates a separate region and mutes, rather than replaces, the editable source.

The sole C adapter (`print.c`) turns a Blood byte slice into the renderer's frame-counted stereo float buffer on Linux x86-64. Render offsets, source rate, duration, publication, cleanup and project edits are in Blood. PCM for printing and microphone recordings goes through the existing imports path. Punch is initiated only by an explicit editor action. Each batch archives a single stereo WAV in Imports; individual lanes point to windows in one adopted sample. Set aside and discarding the draft retain the WAV.

Punch alignment uses the device's captured frame clock and the project's tempo map, not hardware latency calibration. The device exposes a single input peak. Capture is archived at stop, not periodically checkpointed. No input monitoring.

## Launcher

The launcher stores pad choices, not copied audio. It converts the log into the same `launch_take` model edit for live monitoring and for a final editable B. A new cue replaces only the pending event on the affected row. Pin reads just the sounding pads. The renderer follows the project conductor, with notes repeating in beats and regions repeating in seconds; the timeline loop is not used. No project mutation is committed until Keep.

Monitors are prepared on the control thread up to 16 beats ahead and extended while playing, subject to ordinary project limits. The renderer is replaced on changes and extensions, not updated by an audio-thread launch queue. Preparation latency can affect immediate or late launches, and instrument/effect tails may reset at a handoff. This is not a sample-synchronous promise. Failed plans leave the previous monitor active; a failed extension finishes at the prepared limit. A shorter end can be chosen at review.

## Checks

Run `check/stack.py` and `check/punch.py` with two arguments: the native studio executable and Salt Glass's `.cadence` file. For `check/jam.py`, pass the executable, Low Tide and Switchyard. Set `CADENCE_CATALOG` to the absolute catalog assets directory. These integration checks use private temporary homes, socket pairs, project copies and file-backed virtual ALSA only.
