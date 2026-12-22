# Audio setup

Press **Space** to play. Cadence starts on the system output unless you've
chosen another port. **Ctrl+I → Audio setup** opens the same panel as the
speaker and sample rate in the wide status bar.

## Hear the right output

- Select **Play through**, choose a port, then **Apply**. **Revert** or
  **Esc** before applying leaves the current route alone. **System default**
  follows the system route; choosing a named port pins that endpoint.
- **Play song** tests with the actual song at its current master level.
  There is no loud test tone. The level beside playback is digital signal
  from the mix, not a measurement at the speaker. Start at a safe volume.
- **Live** requests 128 frames for responsive playing at 44.1 or 48 kHz
  on supported mono/stereo ports. **Normal** requests 256. **Mix** tries
  512 to give busy projects more time. Unsupported sizes can fall back to
  256 or the device's choice. `CADENCE_LOW_LATENCY=1` requests Live at
  launch on Linux, without saving it just by starting the app.
- The live readout shows the client rate and the last actual callback size.
  At 48 kHz, 256 frames take 5.33 ms. This is one block, **not** measured
  key-to-sound or round-trip delay. An xrun means the driver reported an
  overrun or underrun. Try a larger buffer if you hear gaps.
- **Out · kHz** affects playback only. Leave it on **Auto** unless you need
  a specific rate. Recording uses the input's rate. Neither choice retunes
  the song or changes export settings.

## Record one mic or a pair

Choose **Record from**. **Auto** uses the first two channels or centers
a mono input. For a mic plugged into jack 2 choose **Mono**, then **+**
to select 2. That single channel goes to both sides, not just the right ear.
**Stereo** takes adjacent left/right channels, starting at the displayed
number. A missing channel fails rather than silently recording another one.

The list uses device descriptions, not recording probes. Some drivers
advertise ports in both directions; not every listed route works both ways.
**Check level · 8 s** explicitly opens the selected input, including an
unapplied draft. It only measures peaks. Stop early with **Stop check** or
close the panel. No file is written, no PCM goes to playback, and it does
not arm recording. A quiet reading can mean the wrong port or channel.

**Apply** stores the choice; **Record audio → Start recording** starts a
take. Use headphones with Play along. Stop and listen before adding it to
the song. Device changes are locked during a take, including its review.
If input breaks, review the uninterrupted portion or look in Imports.

## When the route fails

Cadence tries a new output silently before releasing a working one. A
failed change keeps the previous output. Switching can restart held voices
and effects; between phrases is best. Some exclusive interfaces cannot be
opened twice. If busy, use **Play through → Release output**, then **Retry**
or select the new settings and apply. Release is temporary, not a saved mute.

If the driver disconnects, the timeline runs silently and offline export
still works. Click the retry message, or use **Audio setup → Retry** after
reconnecting. **Use system default** explicitly restores the default output
at Auto / Normal. Cadence won't switch an unavailable pinned route to
another speaker or microphone on its own.

Linux uses CPAL's ALSA endpoints, including ALSA routes through PipeWire.
This isn't a PipeWire graph editor. It won't list every graph node,
change system defaults or detect downstream rerouting when the server
keeps the client stream alive. Ports are shown with their IDs so identical
display names can be distinguished. Refresh after plugging in a device.

## Scope and automation

Selections are local to this Cadence data directory (`audio-setup.json`),
not songs, exports, history or microphone permissions. `--silent` does not
scan or open devices. The test-only input fixture remains file-backed.
`./cadence ctl status` and the live `status` tool expose
`transport.audio_io` with selected names, requested/output block sizes,
client formats and input state. Status doesn't enumerate equipment, start
a check, provide microphone audio, switch ports or record.
