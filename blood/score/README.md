# Scores

A `.score` is a song you can read and edit in any text editor while Cadence plays it. Save the file and the open song changes under the playhead. Edit in Cadence and the matching line changes in the file.

It is optional. `.cadence` sessions work as before.

## Try it

Copy [Example.score](Example.score) into a new, writable folder. Open that copy in the Blood studio and press Play. The eight bars use the built-in Felt Piano; no studio file is needed. Change `E5` to `C5` on the `change 21` line, save, and listen at 12.6 seconds (bar 6, beat 2). Only that note changes. Undo in Cadence restores the file. The comments in the example suggest three other experiments.

Use a copy because Cadence writes into it. Keep one text editor open, reload outside changes, and wait for the studio to finish saving before closing. To keep a separate native snapshot, use `cadence score build Example.score Eight.cadence` with a new output name.

## Another phrase

```
song "Afternoon" 16 108          # title, beats, BPM
meter 0 4/4
tempo 8 120 ramp

pattern hook C4+E4+G4:2 . A4

track 1 "Piano" "Felt Piano" gain=0.8
clip 2 "Answer" 0 16
  play 0 hook x4
  line 0 C2:4 G2:4 A2:4 F2:4
  change 11 A4 B4                # only the third answer

end
```

## Writing one

Time is in quarter-note beats, counted from 0. `1/3` and `0.5` both work. Beats inside a clip count from the start of that clip. Everything after `#` is yours.

| Line | Meaning |
|---|---|
| `song "Title" BEATS BPM` | First line |
| `meter BEAT 7/8`, `tempo BEAT BPM [ramp]` | Changes over time |
| `studio MARK` | Written by Cadence when the score needs its studio file. Leave it as it is |
| `loop START END on\|off`, `mix master=0.85 swing=0.2 click` | Optional |
| `pattern NAME CELLS…` | A phrase to reuse. Define it above the tracks |
| `track ID "Name" "Sound" [settings]` | `gain= pan= reverb= delay= mute solo`, and `tone= resonance= morph= fm= motion= width= detune= attack= decay= sustain= release= lfo= layer=` |
| `clip ID "Name" START BEATS [mute]` | Holds the lines under it |
| `line BEAT CELLS…` | Notes, one after another. Use several lines for layers |
| `play BEAT NAME [x4] [+12]` | A pattern, repeated and transposed |
| `change BEAT OLD NEW [at BEAT]` | One note of what the lines above made. `change 11 A4 .` removes it |
| `end` | Last line. Cadence ignores a file without it, so a half-finished save does nothing |

A cell is one beat long at velocity 0.8 unless it says otherwise:

| Cell | |
|---|---|
| `C4` `F#3` `Bb2` `60` | A note. C4 is middle C |
| `kick` `rim` `snare` `clap` `tom` `hat` `open` `crash` `ride` `shaker` `perc` | Kit sounds |
| `C4+E4+G4` | A chord |
| `.` | A rest |
| `C4:1/2` | Takes half a beat |
| `C4:1~0.4` | Takes a beat, sounds for 0.4 |
| `C4!0.6` | Velocity |
| `C4>0.02` `C4<0.02` | Played a little late, or early |
| `:1/2 !0.6 C4 D4 E4` | Sets the length or velocity of the cells after it |
| `\|` | Ignored. Put it at bar lines |

What follows the last note of a chord applies to the whole chord: `C4+E4+G4:2!0.7`.

IDs are any whole numbers, unique across tracks and clips. Keep them: they are how Cadence knows a renamed or moved clip is still the same one. Sounds are the built-in names in Cadence's browser. A wrong name gets three suggestions.

## Checking without Cadence

```sh
cadence-notation < song.score          # ok, or the line that's wrong and why
cadence-notation --notes < song.score  # every note with its beat, to aim a change
```

## Without an open studio

```sh
cadence score export Song.cadence Song.score    # session to score
cadence score check Song.score                  # reads it the way the studio does: sounds and studio file too
cadence score build Song.score New.cadence      # score back to a session
```

`check` and `build` also say what they leave out. None of these replaces a file. `cadence-notation` must sit beside `cadence`, or be named by its full path in `CADENCE_NOTATION`.

## Linking it to an open song

Open a `.score` as you would a session, or link the open song to a new one. Over the studio's JSON pipe:

| Action | |
|---|---|
| `{"action":"open","path":"/full/Song.score"}` | Open a score and follow it |
| `{"action":"link_score","path":"/full/New.score"}` | Write the open song as a new score and follow it. An existing file is refused |
| `{"action":"resolve_score","keep":"file"}` or `"cadence"` | Settle a conflict |
| `{"action":"unlink_score"}` | Stop following. Both stay as they are |

All but `unlink_score` need the current `generation`. The snapshot carries `score_path`, `score_status`, `score_trouble` and `score_conflict`. Trouble means the file and song differ and someone should look. Conflict means both sides changed the same thing, so offer the two choices.

The score saves itself. It doesn't update a separate `.cadence` project. When the snapshot has a native `path`, `dirty` tracks that project and `save` writes it, unless it changed on disk. `save_as` sets a new native path and leaves the score linked.

With only a score linked, `dirty` tracks the score instead. `save` then reports automatic saving or the problem stopping it. Unlinking doesn't write either file. It restores the native save point, so a song opened directly from a score needs a native save after unlinking.

## What happens when it's open

- **You save the file.** Cadence waits until the save has finished, checks the whole score, and applies it as one step you can undo. Playback carries on. Notes you didn't touch keep their identity.
- **You edit in Cadence.** About half a second later the file gets the smallest edit that says the same thing. Your comments, spacing and patterns stay. Moving one note of a repeat adds one `change` line, and moving it again edits that line. Undo puts the old text back exactly.
- **Both change.** Different notes, or different properties of one note, are joined. If both sides changed the same property, neither is touched. For notes the status gives the original beat in the clip, both values and the original bar position in the song. Make them match, undo yours, or choose a side. The losing side is kept, in Undo or in a file beside the score.
- **The file changes what you just changed in Cadence.** A saved file doesn't say which version it was edited from. If it shows none of your latest edits and rewrites one of them, Cadence asks. To say you mean it from the file, save the song's value first, then your change.
- **Someone saves an older copy.** If Cadence recognizes an older copy with a separate edit, it keeps both and writes your edits back into the file. A file that includes part of a hand edit can look current even if it isn't. Reload the latest text before editing.
- **The file goes back to an older version.** One edit back is applied, with Undo as the way forward. Further back than that, Cadence asks.
- **The file has a new tempo.** Recordings keep their length in seconds, so their beats are rewritten in the file.
- **The score has a mistake.** The last good song keeps playing, and Cadence won't write to the file until it reads again.
- **A take is waiting or recording is on.** File changes wait.
- **You open another song.** The link ends. The file is left alone.

## What text doesn't hold

`Name.score.cadence` appears beside the score when the song has something text can't say: a custom sound (written `studio` in place of a sound name), effects, automation, sends, expression, plug-ins or recordings (`audio` clips). It is an ordinary session. Rename, move and copy the two together. Where they differ on something the score does say, the score wins.

A score that has one says so near the top: `studio 4f2a9c01`. The same mark ends the studio file's name inside Cadence.

- **It's missing, or it belongs to another score.** The score won't open or build, and the message names the line. Put the right file back, or delete that line to go on with what's there.
- **It goes missing while the song is open.** Cadence saves it again.
- **A track or clip gets a new ID in the text.** Its effects, automation or expression are stored under the old ID. Cadence stops and says which ID to give back. If the clip was renamed as well, it opens and says what was left out.
- **An older score has no `studio` line.** It opens with the file beside it and says so. Cadence adds the line the next time it saves. If that file is missing, nothing in the text shows it.

Two copies of a pair share a mark, so Cadence can't tell if their studio files get swapped.

The score writes beats to four decimals and velocity to three. That is under 0.1 ms. The studio file, when there is one, has the exact values from when it was last written.

A `change` finds its note by beat and pitch. When the phrase moves, Cadence compares unchanged `change` lines with the last version it knows. If the target disappeared or might be another note of the same pitch, it stops and names the line. Sometimes it can suggest the new beat. It doesn't move the line for you. If you rewrite the `change` itself, or the old score isn't available, it can't compare the two. Check your target with `cadence-notation --notes`.

When a hand edit touches most of a repeat, such as humanizing or a new level for the whole clip, the repeat is written out as plain lines. The pattern stays, but editing it does nothing, so Cadence and the checker name every pattern that nothing plays.

A clip is laid out again as plain lines, keeping its comments, only when no smaller edit reads back correctly. Removing a clip in Cadence removes the comments directly above it too.

## What Cadence remembers

To recognize an older copy, Cadence keeps score text in its own data folder, under `scores` (up to 32 prior versions within a 4 MiB text budget). This isn't a backup. A different computer, moved file, changed title, missing history or changed studio mark can prevent comparison. If a stale copy needs merging, open it in the studio: the command-line checker and builder won't rewrite it.

Between two outside programs, the last save wins, as with any file. Cadence protects what was done in Cadence.

## When to use this, and when MCP

Use the score to write phrases, restructure a song, vary one repeat, or review a change as a diff. It suits notes on a grid best.

Use MCP or the app for sound design, mixing by ear, automation, recordings, and heavily played parts. A humanized performance is exact in a score but not pleasant to read: every note carries its own timing and velocity.

An agent should offer larger ideas as a take through MCP so they can be compared first. A saved score is live at once, with Undo as the way back.
