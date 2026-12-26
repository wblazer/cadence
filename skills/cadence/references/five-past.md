# Five Past · a duet in the gaps

On the unedited **Apricot Radio**, select the first **Call sign** clip (bars 1–4), stopped.

**Musician:** Loop my phrase without playing. Give me a soft teacup echo five eighth notes late, only where the lead rests. Keep the original intact.

**Agent:** Five Past loops bars 1–4. Listen for two rising taps in bar 2 and three descending ones in bar 4. The lead is untouched. Turn up Teacup’s Morph for more bite.

**Musician:** Undo Five Past.

**Agent:** The original loop settings are back and Teacup is gone.

## Chart for the agent

Read the live score; don’t use these numbers on another phrase. Measure beats 0–16 before editing. Use one `cadence_edit` batch labeled **Five Past**, with the current `if_revision`:

**Loop and sound.** `loop` enabled over the selected clip `[0,16)`. `add_track` **Teacup**, instrument `bell`, with the live `next_id`. Target that ID below. Use this `patch` value in a `patch` edit. A short envelope gives the sine a ceramic strike. Morph controls the strike, not the note length.

```json
{
  "attack":0.004, "decay":0.19, "sustain":0.17, "release":0.18, "morph":0.48, "tone":0.71,
  "graph":{"name":"Teacup","left":6,"nodes":[
    {"id":1,"unit":{"kind":"osc","ratio":3.53}},
    {"id":2,"unit":{"kind":"envelope","decay":0.065,"sustain":0}},
    {"id":3,"unit":{"kind":"multiply","a":1,"b":2}},
    {"id":4,"unit":{"kind":"control","source":"morph"}},
    {"id":5,"unit":{"kind":"multiply","a":3,"b":4}},
    {"id":6,"unit":{"kind":"osc","phase":5,"index":0.26}}
  ]}
}
```

**Part.** `track`: Volume (`gain`) 0.75, Pan (`pan`) 0.24, Reverb (`reverb`) 0.16, Delay (`delay`) 0. `add_clip` **Five Past** matching the source span. Echo lead attacks at 3.5, 4, 12, 12.75 and 13, each +2.5 beats and +12 semitones. Make each note 0.18 beats. Expected `[start,pitch,velocity]` rows, to expand into note objects:

```json
[[6,82,0.51],[6.5,84,0.42],[14.5,80,0.54],[15.25,79,0.38],[15.5,77,0.47]]
```

Check the new clip and graph, then measure beats 0–16 again. Leave playback stopped. One Undo restores the original loop and removes the added track.
