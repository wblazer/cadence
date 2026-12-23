# Work in a linked score

`cadence_inspect` returns `score` when the open song follows a text file: `path`, `status`, `trouble`, `conflict`. Then phrases and structure can be edited as text. Without `score`, use MCP. Never create or link a score unless asked.

**A saved score is live at once.** It is one step in Undo, not a take. For an idea the musician should compare first, use `propose`.

**A score sync is not a native save.** If `cadence_inspect` shows `save_bound`, `dirty` still refers to that `.cadence` project. The studio's Save writes it even while the score is linked. With only a score, Save reports its automatic save status. Unlinking never writes the native project. Don't call `cadence_save` to force a score sync: it saves a native project. Overwrite only with approval and the current `if_revision`.

1. Read the file fresh. The studio writes hand edits into it, so an old copy is stale.
2. Change only the lines you mean to. Keep IDs, comments and spacing. Never rewrite the whole file from memory.
3. Test the new text before saving: `cadence-notation < draft.score` says `ok` or names the line. `--notes` lists every note with its beat. The program sits beside `cadence`.
4. Compare the file with what you read in step 1. If it changed, redo your edit on the new text.
5. Save, wait half a second, then `cadence_inspect`. If `score.trouble` is true your edit isn't playing: `status` says why.

To vary one repeat, add a line under its clip. Beats count from the start of the clip:

```
play 0 hook x4
change 11 A4 B4               # another note
change 7 A4 A4!0.6 at 7.05    # softer and a little late
change 15 A4 .                # leave it out
```

Don't touch a `studio` line or change IDs: sounds, effects and expression hang on them. If the checker says nothing plays a pattern, edit the clip's own lines instead.

Lines like these may be the musician's own playing. Keep them. If you rewrite the phrase under one, point it at the new note.

On `conflict`, read `status`. Usually both of you changed the same thing, or the file didn't show the musician's latest edit. Set your line to match the song, or ask. The musician chooses a side in Cadence. If they asked you to change the very thing they just changed, save the song's value first, then your change.

Use MCP for sounds, effects, automation, expression, recordings, mixing and measured listening. They live in `Song.score.cadence`; don't edit that file.
