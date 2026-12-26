# Takes

`host` module, staged by the studio. The open editor holds an uncommitted document and bounded undo records (stack and donor mute, not sample copies). The committed project remains visible to history and agent queries. Auditions use the live renderer with a temporary loop and are never saved. Keep validates and commits once. Dry Print uses the shared offline renderer, creates a separate region and mutes, rather than replaces, the editable source.

The C adapter (`print.c`) converts a Blood byte slice to the renderer's frame-counted stereo float buffer on Linux x86-64, and binds positional writes and owned-file mode queries. Render offsets, source rate, duration, publication, cleanup, checkpointing and project edits are in Blood. PCM for printing and microphone recordings goes through the existing imports path.

## Recording

For a microphone take, the editor can send `{"action":"take","step":"keep","track":1}` with its current generation. `track` is the destination track ID, not an index. Keep places a new region at the captured start beat, leaving earlier clips, processing and routing alone. A bad ID leaves the take in review for retry. Omit `track` to create a new track. Both paths keep the archived WAV in Imports and make a single undoable project change. With missing media, set the take aside, relink the project, then import the WAV.

Both ordinary take actions (including Keep) and punch route through `takes_capture`. Call `takes_tick` after `device_tick` and `takes_stop` before device teardown. The host creates a private, exclusive stereo float WAV and syncs its header and Imports directory before opening input. A read-only descriptor from `cadence_device_capture_fd` gives the control loop access to complete frames of the device's unlinked float buffer. It uses positional reads, never changing the device cursor. Every ~40 ms the loop checks for the first readable audio or a second of new frames. A checkpoint syncs audio before publishing and syncing the new WAV length. Stop joins and flushes input, then saves the remaining frames. An interruption before the first checkpoint or between checkpoints can still lose the unsynced tail. This is process-interruption recovery, not a power-loss guarantee.

On a stalled input, interruption or archive failure the host stops recording. If finalization fails, the review buffer remains available while the studio is open. Free space or restore Imports and retry Stop or Keep. A replaced path is rejected; retry uses a fresh exclusive name rather than overwriting it. A normal Keep adopts the existing WAV. One punch batch has one source and lanes point to regions of that source. Set aside and discarding the draft retain the WAV.

Punch uses the signed first-output minus first-input device clock estimate for the current playback, including a fresh alignment after count-in. The project tempo map determines backing pre-roll and pass windows. Late input shortens the first lane rather than inventing audio. The comp pulse carries the latest input block's left and right peaks. No input monitoring or physical hardware latency calibration.

## Launcher

The [Jam controls](../README.md#jam) store pad choices, not copied audio. A new cue replaces only the pending event on the affected row. Pin reads just the sounding pads. The renderer follows the project conductor, with notes repeating in beats and regions repeating in seconds; the timeline loop is not used.

Space stops immediately in review or resumes from the same beat. Esc returns to the paused song without writing. **Write jam…** (Ctrl+Shift+J) opens a separate **Replace arrangement** step. Only confirming it applies `launch_take` as a new History version. **Back to full song** restores the pre-Jam version in one click, including from older “Clip launcher” versions when that history is available. Version history is local, not part of the song file.

Monitors are prepared on the control thread up to 16 beats ahead and extended while playing, subject to ordinary project limits. The renderer is replaced on changes and extensions, not updated by an audio-thread launch queue. Preparation latency can affect immediate or late launches, and instrument/effect tails may reset at a handoff. This is not a sample-synchronous promise. Failed plans leave the previous monitor active; a failed extension finishes at the prepared limit. A shorter end can be chosen at review.

## Checks

Run `check/stack.py`, `check/punch.py` and `check/recovery.py` with two arguments: the native studio executable and Salt Glass's `.cadence` file. For `check/jam.py`, pass the executable, Low Tide and Switchyard. Set `CADENCE_CATALOG` to the absolute catalog assets directory. These integration checks use private temporary homes, socket pairs, project copies and file-backed virtual ALSA only. Recovery builds `check/failure.c` with `cc` for isolated child-only fault injection; that file is not linked into the studio.

Run `python3 check/jam_window.py /path/to/Cadence-Native/cadence-native` against the extracted Linux kit. It needs Xvfb, xauth, xdotool and a Vulkan driver. It clicks and plays a temporary copy of Apricot Radio, checks the project and History after each Space, then writes and restores a version.
