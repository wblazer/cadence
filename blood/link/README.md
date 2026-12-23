# The studio behind the Blood window

`link.c` starts one `cadence --blood` process and exchanges JSON lines with it over a
private socketpair. That process owns the audio engine, history, files and the normal
agent socket. The Blood window draws what it is told and sends requests back.

- `cadence_link_open` runs `CADENCE_ENGINE` (absolute), or `cadence` beside the window's
  own executable. Returns 1 or 0.
- `cadence_link_send` queues one request, at most 256 KiB, no newline. 0 means it was not
  queued.
- `cadence_link_poll` copies one message. 0 is nothing yet, -1 is disconnected, and any
  other negative number is the size the buffer needs. The message stays queued.
- `cadence_link_close` lets the studio finish a note take and write its recovery copy,
  then reaps it. After two seconds it is killed.

Environment: `CADENCE_BLOOD_SILENT=1` for no sound device, `CADENCE_BLOOD_PROJECT` to open
a song at startup, and `CADENCE_HOME` and `CADENCE_SOCKET` as in the Rust app.

## Rules worth keeping

- **One revision guards everyone.** The window, agents and the live score all edit
  against `generation`. A late edit is refused and a fresh snapshot follows. Nothing merges
  silently.
- **Drags preview, then commit once.** `preview` sounds a change without history and holds
  off agents. One `edit` ends it as one Undo step.
- **The feed never touches the audio callback.** Snapshots are encoded on their own
  thread, two messages are queued at most, and a stalled window simply gets the newest state.
- **Paths and devices belong to the person.** Only this pipe can open or write arbitrary
  paths, choose devices or record a microphone. The agent socket cannot.
- **A score sync is not a native save.** With a `.cadence` path, `dirty` tracks that file
  and `save` writes it, even when a score is linked. With only a score, `dirty` tracks
  the score until unlink. Unlink restores the native checkpoint; a song opened directly
  from a score then needs a native save.
- **Results must not wait for a dialog.** Session code asks `Studio::showing`, which is
  always true here.

The service is `crates/studio/src/actions/blood.rs`. Test it with
`node crates/bridge/tests/blood.mjs target/debug/cadence`.
