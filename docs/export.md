# Export a loop, phrase or full mix

Press **Ctrl+E**. Name the file, pick WAV, FLAC, Stems ZIP or MIDI and choose
the time to print. The window shows the active side in a comparison, any
solo count and the resulting length. Export does not change the song,
move the playhead or keep a take. Reopen to start at **Whole song**.

| Range | What it means |
| --- | --- |
| Whole song | Beat zero to the real end of this side, even if A and B differ in length. Audio includes release tails by default. |
| Loop | The stored loop markers, once, even if looping is off. Not the temporary A/B cue. |
| Clip / multiple clips | From the first selected clip's start to the last selected end, including gaps. With no group, uses the focused clip, not a subset of its notes. |
| Custom | Type zero-based quarter beats (including decimals) or one-based bars like `#5`. From `#2` to `#5` exports bars 2, 3 and 4. The end itself is excluded. |

The last three default to **Exact**. A range controls **when**, not **who**:
all audible tracks, sends, bus effects and sidechains still contribute.
Solo before exporting if you only want one part. A muted clip can still
mark time. Only material in the current song or staged side is printed;
uncommitted live input, an active preview, click and external MIDI gear aren't recorded.

## Exact or tails?

- **Exact** writes just the selected frames, without adding a fade or
  crossfading the join. It can begin on a held note or an echo. For a
  seamless repeat, choose boundaries that already meet musically; this
  isn't a second pass around the loop.
- **Tails** stops score notes and audio regions at the end and lets
  releases and effects play on. Later notes and clips don't start. The
  extra duration is the longer of 4 seconds and the longest patch release
  plus 2 seconds. The last 80 ms fade. It's a fixed allowance, **not**
  silence detection: a short sound may leave silence and a feedback
  effect or self-generating plug-in can outlast the fade.

At sample rate `R`, the exact frame interval is
`[round(seconds_at(start) × R), round(seconds_at(end) × R))`. Each endpoint
is rounded independently on the conductor map. The renderer starts at
the song origin and discards the earlier output after compensating rack
latency, so a short late cut may take as long as a much longer mix.
Every pass renders afresh: random or externally timed plug-ins can differ
between passes. Missing media or offline plug-in failures still fail the
audio job; the studio doesn't silently substitute a different mix.

## File contents

- **WAV** and **FLAC** share a stereo 24-bit master. FLAC is lossless, up
  to 96 kHz. WAV and stems accept 8–192 kHz, default 48 kHz. WAV must fit
  in a standard 4 GiB RIFF file.
- **Stems ZIP** holds aligned stereo 32-bit float WAVs for final channels
  feeding Master, including buses, and nonzero shared FX returns. Sum those
  files **once** at unity before mastering. Don't add bus members on top
  or mix in the separate 24-bit `Reference.wav`. Silent stems are omitted.
  Every file starts at zero. For an excerpt, `manifest.json` gives the
  original start/end beats and frames (excluding tails), a rebased clock,
  actual frame count including tails and the omitted channel reasons.
  Import MIDI for the same range if you want a matching ruler.
- **MIDI** is a score, not the rendered sound. It carries audible parts'
  notes, performance and conductor at 960 ticks per quarter. Held notes
  retrigger at zero; notes ending at the start or beginning at the end
  are excluded. The cut chases bend, modulation, expression, brightness
  and pressure before the first note, closes notes and resets changed
  controls at the end. Sustain is already in note durations. The initial
  tempo and meter follow the cut; a pickup gets another meter mark at the
  next downbeat. As with full-song MIDI, ramps use stepped tempo messages
  plus Cadence's exact map. Score timing is not audio swing, and MIDI
  cannot reproduce audio regions, the mixer, effect tails or synth state.
  Overlapping expressions share a MIDI channel; more than 15 melodic
  parts reuse channels. Use stems to preserve the mix.

The ZIP is stored, not compressed or ZIP64. For `N` candidate final
outputs and `F` stereo frames, allow `F × (8 × (N + 2) + 6)` bytes plus
headers and metadata. The estimate budgets both returns and all
potentially audible outputs, even ones that end up silent in this cut.
At 48 kHz, 64 outputs for five minutes would need about 7.2 GiB even
without tails. Two seconds need about 49 MiB. The preflight refuses an
estimate at or above the standard ZIP limit; shorten the range, choose a
lower rate or solo fewer outputs. Disk space is separate.

## CLI and MCP

Use the existing `export` command or `cadence_export` tool. Use only a
managed name, never a path. These examples assume the musician asked
for a bounce; substitute current bounds, names and revision.

```sh
./cadence ctl files
./cadence ctl export format=stems range=selection preview=true
./cadence ctl export format=flac name=Lift range=loop tail=exact
./cadence ctl export format=wav name=Bridge range=custom start=8 end=16.5 tail=release if_side=b --if-revision 12
./cadence ctl export format=midi name=Bridge range=custom start=8 end=16.5 if_side=b --if-revision 12
```

```json
{"name":"Hook","format":"stems","range":"custom","start":8,"end":16.5,"tail":"exact","sample_rate":48000,"if_side":"a","if_revision":12}
```

`preview:true` returns `data.bounce` without writing, not an audio
audition. Check the side, beats, frames or ticks, duration and, for stems,
`zip_upper_bytes` and `fits_zip`. This doesn't test free space, media,
plug-ins or destination availability. To audition use `listen` separately.
Changing side or selection doesn't bump the revision. Pin `if_side`
(`a` also means the current song with no proposal), `if_revision` and
explicit custom beats when reproducing a preview. Overwriting needs
approval and `if_revision`. Never combine overwrite with preview.

The file worker renders a snapshot; the reply includes `data.path`,
`data.rendered_revision` and `data.bounce` for that snapshot. A later
edit doesn't retarget the job. Large renders can outlive the client
timeout; check `files` before retrying. For a very large manifest,
`manifest_in_zip` names the complete record instead of returning a
multi-megabyte copy in the reply.
