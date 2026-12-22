# Print a track to audio

Try it on a layered Grid part: select the track, press **Ctrl+P**, type
**Print**, then choose **Print track to audio**. Check the name, song time
and release, then click **Print audio**. You can also start in **Track**
or **Sound → Plug-ins**. Closing the progress window cancels the print.

The new stereo clip sits directly below the muted original. Cut it, draw
fades, reverse a phrase or stretch it like any recording. **Undo** removes
the print and restores the original including its sidechain connections.

| Recorded, at the current audio rate | Still live on the print |
| --- | --- |
| The full song from beat zero, ignoring the playhead, loop and metronome | FX Grid and built-in inserts |
| Notes, swing, expression, instrument Grid, sampler and audio clips | Level, pan, mix automation, Delay and Space |
| Enabled native rack, including its mapped controls | Output, sends, ducking, buses and master |

Where a control drives both the instrument and the FX Grid, its instrument
sound is recorded. Moving it later affects only the live effect. Sidechain
listeners follow the new track, including pre-fader keys. A track receiving
another output or send cannot be printed; print the inputs instead. A
detector input is fine. No master mix, other tracks or external hardware
MIDI are recorded.

The native worker stops. A print of a native rack keeps its delay
compensation, even without that rack installed, so time-based effects,
automation and the other tracks don't shift. This reduces processing
load, **not** monitoring latency. For an exact comparison, render at the
print sample rate.
Pause before switching for a clean transition: an in-flight change can
restart a strip's effect state or refill its delay buffer.

The clip keeps the song's length. Its recording includes the full export
release window shown in the dialog. On a natural stop, the original right
edge rings out into the live effects. Trimming that edge, reversing,
changing speed, adding a fade-out or moving the end away from the song
end stops the extra release. To hear more of a long decay, extend the song
before printing. Printed audio plays in seconds, not as a tempo-following
instrument. For a different tempo, return and print again.

## Share or revise

Save the song. Send the `.cadence` file **and its adjacent `.media` folder**
if present. The recording uses that folder above 30 seconds (including
release) or when it won't fit in the embedded audio budget. Keep the
originals too: a muted track is still part of the song. The other musician
doesn't need the printed track's plug-ins to play or edit its audio.

To hear the current original again, select the active print, open **Track**
and choose **Return to source**. Check both names and confirm. This mutes
the print and transfers solo and any duck keys back. Both tracks keep their
own edits, including their respective mixer settings. They never update
one another. Return is one Undo. Reprinting creates a new clip and track;
it never replaces an older take. If you deleted the original or duplicated
the print, there is no link to guess. A missing native device must be
approved by the musician, replaced or bypassed before returning. Return
checks approved files for changes without loading them. If a verified
device still fails to start, Undo to hear the print again.

## Shared controls

Ask first. With a committed song, send `cadence_print_track` with `track`
and a fresh `if_revision`. The reply starts a job, not a new revision.
Read `cadence_inspect` and match `data.print.job` until `state` is
`ready`, `cancelled` or `failed`. On success `track` and `clip` identify
the new audio; read the new revision before any other edit. Use
`cadence_cancel_print` with your job number and `if_revision` to cancel.
Changing the document, selection or audio setup during printing can cancel
the job. On a lost reply, inspect the song and history; don't retry blindly.

For `cadence_return_to_source`, inspect both tracks first. Supply the print
as `track`, its `print_source` as `source`, and a fresh `if_revision`.
The older `cadence_print_plugins` still requires an enabled native rack and
waits for the result. It prints the exact song span **without** the extra
release. Prefer `cadence_print_track` for new work and long tracks.
