# Production: a reversible session

Pick the moment that tells you whether the change worked. A roomy lead might need space **between** words, not a longer tail over every word. A flat drop might need less sustain in the preceding section, not another limiter. Check a sparse passage as well as the busiest one. Keep the performance intact unless the brief says otherwise.

## A first pass on Apricot Radio

Use a copy of the factory song. The **Kick & snap** and **Heel bass** tracks overlap in the first eight beats. Try a shorter kick, then narrow the bass dip to the kick’s body. Check whether the bass recovers between hits. The following uses the factory IDs, not track numbers; look them up again in the current session.

1. `cadence_inspect {}` → song, selection, `revision`, `dirty`, current `version`. If you’re not already in the right song, **do not switch away from unsaved work**. The rest of this page omits `cadence_` and uses argument shorthand. Pin dependent calls with `if_revision`.
2. `mix {}` → master and channel summaries. `mix {track:280}` and `mix {track:719}` → full racks. Check that 280 is the kit and 719 is the bass. Check for an existing key, which `duck` would replace. Here the bass already has one insert, so appending a one-slot chain makes **index 1**.
3. `sounds {type:"preset",query:"club"}` → exact preset name. `sounds {type:"chain",query:"kick"}` → candidate chains. `sounds {name:"Bass · Kick Pocket"}` → exact processor settings. `production {kind:"alloy"}` and `production {kind:"dynamic_eq"}` → real controls. The latter chain needs an external key.
4. `listen {start:0,beats:8,exact:true,track:719}` → mix and detailed bass tap. Save the bounds, mix and bass readings. Listen to a short extract with `audio:true,stereo:true` in an audio-capable client, or monitor the song yourself.
5. Use the **current** revision in one `cadence_edit` call:

```json
{
  "label": "Kick pocket",
  "if_revision": 123,
  "edits": [
    {"op":"preset","track":280,"name":"Redline Club"},
    {"op":"patch","track":280,"patch":{"params":{"kick_ms":290,"hat_db":-2}}},
    {"op":"duck","track":719,"sidechain":{"source":280,"pre":true,"depth_db":0}},
    {"op":"chain","track":719,"name":"Bass · Kick Pocket","append":true},
    {"op":"insert","track":719,"index":1,"params":{"freq_hz":70,"range_db":3}}
  ]
}
```

This changes the **whole kit**, not just one pad. To keep an existing Alloy kit, omit `preset` and tweak only the relevant controls. The key is the whole source strip, not an isolated kick. A separate kick track gives finer control. `depth_db:0` avoids extra broadband ducking; `external:1` on the insert listens to the routed source. On the bass, read `insert_gr` at **index 1** for the bell’s peak cut. `max_reduction_db` measures the **strip duck**, so zero there is expected.

Check `ok`, `data.committed`, label and new `revision`. Repeat steps 2 and 4. Did the intended instrument and key change? Did an unrelated part vanish? Does the kick have definition without the low end disappearing? Adjust monitoring level to compare; don’t keep a louder version just because it’s louder.

**Hear the bass in isolation without soloing the kick away.** Use `listen {start:0,beats:8,exact:true,track:719,audio:true,stereo:true,preview_strip:true}`. This taps the post-fader bass with sidechain and routing still running. It leaves the transport, solo buttons and full-mix readings alone. Without `preview_strip`, the preview is the master.

**Level-match an excerpt.** Measure both versions over exactly the same preview bounds. If A reads −16.3 LUFS and B reads −14.1, request B again with `preview_trim_db:-2.2`. That turns down the attached WAV, not the project or reported measurements. For a strip preview, use that strip’s LUFS. Keep headroom on both; if necessary turn both down by the same additional amount. No integrated reading on a very short or silent section? Use a longer representative passage instead.

**Back out:** verify `history` still shows this edit at the top. `undo {if_revision:…}` reverses the batch. Edit from there for another branch. `versions` lists IDs; `restore {version:…,if_revision:…}` visits either branch. Use `versions.return_version` to get back. The revision is the concurrency guard, **not** the version to recall. On stale or missing replies, read the actual state and history first; never retry blindly.

## Correct one recorded line

Use **Tune** for a single unaccompanied vocal or instrument, not a full mix, stacked harmonies or a chord. It corrects the existing performance offline at the same duration. It doesn’t extract a voice, add notes or run while recording.

1. Read `inspect {clip:42}` with the real clip ID. Verify the source, start, length and track. Use original, online audio at 1×. Print a comp in Takes first. If `audio.original` exists, check the history before undoing or restoring anything. Save a return version for comparison.
2. Check an exposed phrase and a phrase against the backing. Use `listen` over the same beats each time. For the isolated channel use `track:ID,audio:true,stereo:true,preview_strip:true`; it includes the strip processing, not just that clip.
3. Replace the IDs and revision. For a gentle first pass:

```json
{"name":"cadence_stretch","arguments":{"clip":42,"mode":"tune","amount":0.6,"retune_ms":85,"vibrato":0.9,"if_revision":123}}
```

4. Follow the returned job in plain `inspect` → `data.stretch`, without changing selection or editing. `cancel_stretch {job,if_revision}` stops your running job. `failed` or `cancelled` does not apply a Tune edit. If there wasn’t enough confident pitch, check the source and range; don’t force a mixed or unpitched take through.
5. `ready` is already committed. Check `voiced_seconds` (detected pitched time, not a quality score), revision, clip length and history. Listen for jumps at note changes, lost slides, doubled consonants or broken breaths. Compare at equal listening level. No matching job or unexpected revision? Read the clip and history again before acting.
6. For a different pass, Undo if the Tune is still the latest edit. Or `stretch {clip:42,restore:true,if_revision:…}` restores only the original audio window. That is different from `restore {version,…}` for the entire project. Don’t stack corrections. Ordinary stretching after Tune uses the corrected material.

| Tune setting | Use |
| --- | --- |
| `amount` | 0.01–1, default 0.75. Sets how far to move the pitch, not a dry/wet crossfade. |
| `retune_ms`, `vibrato` | 0–250 ms (default 55); 0–1 movement retained (default 0.8). For a deliberately hard lock use amount 1, retune 0 ms and vibrato 0. |
| `scale`, `root` | `chromatic` by default. Use `major` or `minor` (natural) only if the material fits. Root is 0=C to 11=B, e.g. `root:9,scale:"minor"` for A minor. Chromatic ignores root. |
| `voice_range` | `wide` 65–1000 Hz by default, `low` 65–350 Hz, `high` 140–1000 Hz. Choose a range that covers the notes, not the performer’s label. |

Tune settings are flat fields used only with `mode:"tune"`. Leave out `bars`, `beats`, `seconds`, `anchors`, `semitones` and `restore`, even when zero or false. Use `semitones` without Tune for an intentional constant shift.

## Find and shape a sound

| Need | Read or change |
| --- | --- |
| Find a session | `sounds {type:"template"}` lists empty setups. `type:"song"` lists originals. `type:"mix"` finds produced variants; `origin` names the original. `song {name,if_revision}` opens a detached document and replaces your current session. Save dirty work or use `discard:true` for scratch. Recovery slots rotate; save important versions as projects. |
| Compare two mixes | Read the variant and its `origin` separately with `mix`, then `listen` over matching beats. Compare the racks, keys and automation. Use `preview_trim_db` to level-match, not a fader edit. Don’t assume track IDs or arrangement lengths match. |
| Search by role or style | `sounds {query:"drums",type:"chain"}`, `sounds {query:"garage"}`, `sounds {type:"instrument"}`. Words match together; try one broader word if empty. Follow `next_offset` until null. |
| Identify a control | `production {kind:…}` for one production device. `params[].key` is the wire name; use the stated units, min, max and step. Choices are **zero-based numbers**. `group` labels a panel, `common` lists standard patch fields. `describe effects` covers classic processors. |
| Keep the performance | `preset` replaces a patch. A following `patch` merges sparse `params`. Changing `instrument` clears old device settings; `tone`, `motion`, `width`, etc. are **patch fields**, not `params`. `describe patch` lists every patch field with range and default (`graph`, `fx_graph`, `layer`, `wave_a`/`wave_b`, `detune`, `interval`, `fm`, `lfo_rate`, `mods` and the rest); unknown fields are rejected. Check automation and the first native instrument plug-in before changing voices. |
| Save the voice too | `save_patch {track,name,if_revision}` saves the sound, inserts and shared send amounts. `recall_patch` replaces them in one Undo. It does not recreate another track’s key wiring. |
| Keep only the rack | `save_chain {track:9,name:"Air",if_revision:…}` saves the static stock slots, wet settings and bypass. No timeline curves or external plug-ins. Read `files.chains` first. A collision requires explicit `overwrite:true`; use another name unless replacement is intended. |
| Recall your rack | `recall_chain {track:3,name:"Air.cadence-chain",if_revision:…}` **replaces the entire rack and removes its automation** in one Undo. Check the destination via `mix` first. Voice, Trim, routing and sends stay put; active external detectors need an existing key. Omit `track` or set null for Master. Use the `chain` batch edit for factory chains instead. |

For a voice-led session, try `sounds {type:"template",query:"lead plate"}`. In **Vocal Pop**, inspect the Keys bus and its lead-vocal key. For house, `sounds {type:"template",query:"house"}` finds **Sub Club** with the kick separate from the tops. **Fast Breaks** has a parallel crush return, **Pocket Soul** a short tape echo, **Indie Room** a small shared room and **Wide Score** a 3/4 timeline. These start silent. Inspect the routing and meter before adding anything; don’t treat silence as a faulty signal chain.

**Start at the source.** On an existing bass performance, compare **Foundation Sub** (Ember) with **Silverline** (Arc) at similar level. If the sub disappears on a small speaker, try more Morph before boosting lows. On an existing keys part, **Golden Tines** (Felt) lets you shorten the ring at the instrument rather than gating the whole mix. Read `production` by kind (`ember`, `arc`, `felt`) for the actual mapping. Legato glide responds to overlapping notes; a patch won’t create overlap.

## Work the rack

The following are individual items **inside** `edits`. Read the desk first. Slots are zero-based and shift after a move or removal. Use the **resulting** index for subsequent operations. A rack holds six slots. **Omit `track` only for Master.**

| Intention | Edit |
| --- | --- |
| Append a processor | `{"op":"insert","track":9,"kind":"atrium","mix":0.12,"params":{"predelay_ms":32}}` |
| Change one control | `{"op":"insert","track":9,"index":0,"params":{"decay_s":1.4}}` |
| Move the second slot before the first | `{"op":"insert","track":9,"index":1,"move_to":0}` |
| Bypass without losing settings | `{"op":"insert","track":9,"index":0,"bypass":true}` |
| Delete one slot | `{"op":"insert","track":9,"index":0,"remove":true}` |
| Swap the whole rack | `{"op":"chain","track":9,"name":"Velvet Plate"}` |
| Replace explicitly | `{"op":"inserts","track":9,"effects":[{"kind":"oxide","mix":0.27,"params":{"drive_db":2}}]}` |

`chain` replaces by default; `append:true` preserves existing inserts. `inserts` **replaces everything**, including curves, and `effects:[]` clears the rack. For a single-device swap, append the new device, move it and remove the old one, or remove first if full. Keep related operations in one batch.

### Different ways to make space

- **Pop / close vocal.** Place Dynamic EQ before brightening or saturation. Use its detector listen mode to find the consonants, then turn `listen` back to 0 in the mix. Start with only a few dB of reduction. A darker plate with 30–60 ms pre-delay can keep the word clear. Check the end of the phrase, not just the loudest syllable.
- **House / garage.** Shorten the kick before compressing the whole bass line. For more movement use `duck` with a nonzero depth **instead** of double-keying. Try a recovery shorter than the gap between hits. At constant BPM a quarter is `60000 / BPM` ms. Listen across a tempo change before fixing the release.
- **Indie / live kit.** Keep dry transients. Try a wet parallel return with `add_bus {id:NEW,tracks:[ID],return_fx:"bus_comp",send_db:-18}`. Without `send_db` each listed track gets a −12 dB post-fader send; `data.created.sends` lists them. Retune later with `send {track:ID,target:NEW,db:-18,pre:false}`. Use the live `next_id` for NEW. Without `return_fx`, `add_bus` groups the main outputs instead. Listen for cymbals surging on every kick.
- **Dub / spacious electronic.** Let a filtered Relay echo pick up a phrase ending. For an insert, automate wet amount in **absolute song beats**, not clip time. A wet curve changes what comes out; it doesn’t stop dry material feeding the effect. For a true send throw use a dedicated return and control the feed separately.
- **Wide pads / acoustic layers.** Check mono before adding width. Try Stereo Field’s bass mono near the range where the side energy competes with bass; bypass and compare. Widen only if the center and attacks survive. Use a high-pass on the **Side** component of Precision EQ when the mid needs to keep its weight.

Example wet ride, assuming slot 0 is the desired effect:

```json
{"op":"insert","track":9,"index":0,"mix_curve":[{"beat":0,"value":0.04},{"beat":7.5,"value":0.04},{"beat":8,"value":0.24},{"beat":10,"value":0.04}]}
```

The curve replaces the previous curve, interpolates linearly and holds its endpoints. In `mix`, check `slots[].wet_source` on the track or Master. `bypass` forces dry. Otherwise `mix_curve` overrides the stored `mix`; editing that number alone won’t change the sound. `mix_curve:[]` restores static `mix` by **removing** the curve. Never clear automation just to change a fallback. For Volume (`gain`), Pan (`pan`) and other standard lanes, `automate` replaces the **whole lane**, so read the full `cadence_track` first.

### Lower the ride without flattening it

Read `mix {track:9}`. If `gain_automated` is true, the Volume lane sets absolute linear gain. The typed `gain` is a fallback, even outside the drawn points. To lower the entire performance by 3 dB when `trim_db` already reads −2, use one named `edit` with `{"op":"track","track":9,"trim_db":-5}`. This sets the **total** Trim, not a further −5 dB. Check the same strip over the same beats using `listen` before and after.

Trim applies after either the Volume ride or the static fader, including on buses. Omitted on disk or set to 0 dB means unity. Range −90…+12 dB; −90 is exact silence on the post-fader path, not a mute switch. Pre-fader sends and pre keys still receive signal. `trim_db` is not a Master field. `preview_trim_db` only attenuates an attached preview.

### Raise the repeats, then bring them back

Read `mix {track:9}` and `production {kind:"relay"}`. Confirm the track, song length, spare slot and phrase boundary. This example appends a quiet echo. It pushes feedback around beat 8, then returns it to 0.18 because the last point holds. Use live IDs, beats and revision.

```json
{
  "name": "cadence_edit",
  "arguments": {
    "if_revision": 123,
    "label": "Answer the phrase",
    "edits": [{
      "op": "insert", "track": 9, "kind": "relay", "mix": 0.15,
      "params": {"feedback": 0.18},
      "param_curve": {"key": "feedback", "points": [
        {"beat": 0, "value": 0.18}, {"beat": 7, "value": 0.18},
        {"beat": 8, "value": 0.48}, {"beat": 9, "value": 0.18}
      ]}
    }]
  }
}
```

For an existing Relay, use its current `index` instead of `kind` and omit `params` and `mix` to retain them. Check `slots[].param_automated` and `param_static`, then compare the same phrase and its tail. A moving control overrides the stored number. Each slot holds **one** parameter lane plus an independent wet curve. Changing keys replaces the parameter lane; omitting it preserves it. `param_curve:{"key":"feedback","points":[]}` clears only that lane, returning to the stored feedback. Null is invalid. Curves move with the slot.

Insert points are absolute native values, not offsets. Use at most 4,096 strictly increasing song beats inside the session. `production` marks supported controls with `automation`. Relay `feedback` (0–0.9) and Stereo Field `width_pct` (0–200) interpolate linearly. Width can’t widen Mono. Precision EQ `hp_hz` (20–2,000) and `lp_hz` (500–22,000) interpolate logarithmically; **enter Hz**, and enable the matching `hp_slope` or `lp_slope` named by `requires`. Precision EQ band gains `low_db`, `bell1_db`, `bell2_db`, `bell3_db` and `high_db` interpolate linearly in dB (shelves ±15, bells ±18). The band keeps its stored frequency and Q. To dip one band in the last chorus only, ride its gain from 0 to the cut and back, for example `{"key":"bell2_db","points":[{"beat":256,"value":0},{"beat":257,"value":-4},{"beat":288,"value":-4},{"beat":289,"value":0}]}`. A static EQ without a gain lane sounds exactly as before. Bypass still wins.

## Put a local sample under the controls

Use only a source you’re allowed to use. `files` lists managed imports. `import {name:"Source.wav",sampler:true,if_revision:…}` creates a playable source on a new track, not a new performance. Omit `sampler` to place ordinary timeline audio. If media is missing, relink the matching original first.

For a phone clip, use the same import with an MP4, M4A or MOV name. Cadence reads the first mono/stereo AAC, ALAC or PCM audio stream, not the video. The Nix build supplies the decoders. The standalone Linux kit needs FFmpeg 6+ and ffprobe under `/usr/bin` for these formats. Keep the `.media` folder with the saved project.

**Find the hits.** Import as ordinary timeline audio (omit `sampler`), or choose an existing dry audio clip. Inspect the clip ID, source and trim. Use a short, original, forward 1× passage, not a comp, reversed clip, stretched take or processed print. Substitute the actual clip ID and current revision:

```json
{"name":"cadence_slice","arguments":{"clip":42,"pads":8,"if_revision":123}}
```

Choose 120 ms–120 s (at most 12 million frames) from a source of at most 24 million frames. Linked media is shared. For embedded audio the patch copies the full source. Both copies and the song’s other embedded samples must fit within 9.6 million frames. If they don’t, import a shorter file; trimming the clip alone won’t free space.

This direct command makes a new selected Chop strip and an empty clip at the same start. It leaves the original playing and adds no notes. It reads the underlying trimmed source, not the clip fades, gain or track effects. Undo once to remove the strip. If there’s no usable interior cut, it fails without substituting equal slices.

`pads` is a maximum (2–8, default 8). Read `data.pads` for the actual count, starting at `data.root` 60 (C4), and `data.cuts` for the boundaries in percent **inside the trim**. `data.source_clip` is the original; `data.track` and `data.clip` are new. Read `mix {track:ID}` on that new strip before refining marks. Reinspect the revision after writes.

**Manual mapping.** The following example uses a different, explicit root.

Read `mix {track:ID}` for sample name, rate, frame count, trim and active controls. Inspect the audio `clip` for `audio.source`, offset in seconds and speed. For an embedded sample keep its existing source. For a track with several audio clips use `patch.sample_source` with that track’s **source ID**, not a clip or track ID. `sample_start` and `sample_end` are fractions of the whole sample: `0 ≤ start < end ≤ 1`. Use `production {kind:"chop"}` for mapping and fades.

```json
{"op":"patch","track":9,"patch":{"instrument":"chop","sample_start":0.1,"sample_end":0.9,"params":{"map":1,"root":36,"slices":8,"shot":1,"fade_out_ms":8}}}
```

Pads maps equal slices of the trimmed region upward from root. Keys is chromatic; Layers selects by velocity, Variants varies the slice, One pad accepts only root and Fixed keeps original speed. Confirm which pitches the existing performance uses before switching modes. The patch acts on instrument triggers; it **doesn’t rearrange an audio clip**. Keep the original audio out of the way if it would double a triggered part. For timeline cuts use `split`, `clip` or `stretch`, not a sampler patch.

For **uneven hits**, use `cut_1` through `cut_7` where listed by `production`. These are **percentages inside the trim**, not seconds or sample fractions. `cut_1:18, cut_2:67.5` makes three regions. To place a mark at time `t` in a trim from `a` to `b` seconds, use `100 × (t−a)/(b−a)`. Interior cuts override `slices` in Pads, Layers and Variants. Clear all cuts to 0 to return to equal slices.

## Check the print

**Live checks are separate.** When the musician requests a monitor change, read `inspect` → `transport.monitor` first. Use `cadence_monitor {mode:"mono"}` for (L+R)/2 to check for disappearing bass. `sides` sends (L−R)/2 to both channels so you can check which effects vanish in mono. `small` narrows the mono bandwidth to check a buried voice or harsh hats; it does not model a particular speaker. `stereo` restores normal monitoring. Use the requested mode only, without starting playback or choosing devices.

This is session-only, not an edit. It accepts an optional `if_revision`, does not increment the revision and resets to stereo when replacing the song or reconnecting output. Verify `data.monitor` and `data.output`; a silent output makes no sound. `listen` and exports always use the mix, not the monitor filter.

| Question | Measurement |
| --- | --- |
| Does the chorus lift? | `listen {master_only:true,section_beats:16}` returns up to 64 consecutive sections. Pick the span using `conductor`, not an assumed meter. Compare integrated and momentary loudness, crest and bass power, then listen to the transition. Don’t average LUFS values. |
| What’s causing the peak? | `listen {range:"selection",track:ID,exact:true}` gives the full mix across selected clip bounds plus a detailed post-fader tap. Convert `peak_frame` with `conductor {sample:N,sample_rate:48000}`. Buses may already contain their children. Don’t add the track readings. |
| Is the compressor working? | Read the strip’s `insert_gr` or `analysis.insert_gr` for Master. Match `index` to `mix` at the same revision. `peak_reduction_db` is the largest cut during the measured frames, including wet blend, not the change in output loudness. `scope:band` and `high` affect just the bell or highs, `full` the whole signal. Dynamic EQ can detect a narrow band yet reduce the whole signal in Wide mode. |
| Is the key working? | On the bass above, `max_reduction_db:0` is correct: that’s only the routing duck. Check the Dynamic EQ insert instead. Zero means no measured cut; null means no reading (bypass, dry, detector audition). Check the key, threshold and `listen:0` before increasing depth. Compare the same slot in `sections[].track_gr` or Master in `sections[].insert_gr` to find an overworked passage. |
| Is the center disappearing? | `mono_delta_db` compares the mono average `(L+R)/2` to stereo power. Identical sides give 0 dB, uncorrelated channels about −3 dB; opposed channels can cancel. `bass_correlation` isolates the low end below 120 Hz. Check the source and return separately. |
| Is the master safe? | `peak_dbfs` is the largest sample, `true_peak_dbtp` a 4× estimate that includes the samples. Use `over_0_dbtp` for risk: it checks before rounding and can be true even at a displayed 0.00, or without clipped samples. `overload_frames` counts frames above full scale at the final protection input. Not evidence of clipping in a particular insert. For protective lookahead make Peak Limit last on Master, fully wet, not bypassed and without a wet curve. In this configuration an equally active, fully wet and unautomated Soft Clip immediately before Peak Limit also gets 4× oversampling. |

`listen` reads a separate 48 kHz stereo render. Normal calls default to a 12-second cap with up to 12 seconds of pre-roll; `from_origin:false` warns that early tails or state can differ. Use `exact:true` for full history. `master_only:true` drops strip and guard readings and defaults to the full song from origin. `audio:true` defaults to six seconds of faded 24 kHz mono; add `stereo:true` for unfaded 48 kHz PCM24. Set `max_seconds` to extend a single window to 600 seconds of meters or 16 seconds of audio. Check `truncated` and actual bounds. Don’t send audio to a model unless intended.

Compare passages with `listen {ranges:[{start:8,end:24},{start:80,end:96}],track:ID}`. Read `data.analyses` in order. One exact pass measures 1–16 ordered, non-overlapping beat ranges, including the sound leading into each. Omit `track` for all strips. No preview or release in this mode. Exact scans must end within 10 minutes.

Exact excerpts and scans reuse what this studio already computed for the open song at the same sample rate, including after edits, and match a cold render sample for sample. Repeats and edits after the passage are quick. A note edit reruns that track and the mix from just before the note. Mixer edits (fader, trim, sends, inserts, Master) rerun the changed path and the mix from beat zero while other tracks are replayed, so expect longer waits late in a long song. Batch them before listening. `data.resumed_frame` on `listen` shows the starting checkpoint (zero when the pass ran from the start); `preroll_seconds` still describes the history heard. The first listen after opening a song and full-length prints take the full run-in. Use the same studio for repeated checks. Linked audio, external plug-ins and large projects can require a fresh pass.

For export parity choose the **same tail**. `listen` defaults to `tail:"exact"`; whole-song WAV export defaults to release. Use `listen {master_only:true,tail:"release"}` for the complete print, without sections or preview. `end_frame` is the musical boundary; `frames` includes `tail_frames`. To pin a selection for export, use its returned `start` and `end` in `export {format:"wav",sample_rate:48000,range:"custom",start,end,tail:"exact",name,if_revision}`. Check `rendered_revision` and `bounce`. Save the project separately under a fresh managed name. A checkpoint isn’t a file backup.

For a delivery without quiet release padding choose `tail:"natural"` on WAV, FLAC or MP3. This keeps the whole requested range, even deliberate silence. The export checks the entire release for late returns and keeps through the last post-end frame at or above −96 dBFS on either side plus up to 200 ms. No qualifying decay means no extra tail. For an intentionally quieter decay or alignment with stems use full `release` instead. Stems don't accept Natural; their manifest's `natural_frames` gives the Natural length for trimming them to match. `listen` does not support Natural.

When `bounce.pending_tail` is true, report the preview as **up to** `max_duration_seconds`. The actual export reports `frames`, `tail_frames`, `duration_seconds` and `trimmed_frames`. If `tail_limit_reached` is true, check the ending: there was still signal in the final 200 ms of the release window. Natural does not extend that window.
