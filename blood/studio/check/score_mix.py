#!/usr/bin/env python3
"""Check routed edits by ear and the window and managed MIDI destinations."""

import json
import os
from pathlib import Path
import struct
import sys
import tempfile

from control import Feed


def cue(desk, edit, start):
    before = desk.command("project")
    audio = desk.command("listen", start=start, beats=2)["analysis"]
    assert not audio["silent"]
    receipt = desk.command("edit", label="Mix", edits=[edit])
    assert receipt["undo"]["label"] == "Mix"
    changed = desk.command("listen", start=start, beats=2)["analysis"]
    assert changed["rms_dbfs"] != audio["rms_dbfs"]
    desk.send("undo")
    assert desk.command("project") == before
    assert desk.command("listen", start=start, beats=2)["analysis"] == audio


def check(desk, root, song):
    desk.pulse()
    lead, other, bus = song["tracks"]
    assert desk.command("project") == song
    desk.send("select", track=other["id"], clip=other["clips"][0]["id"])
    cue(desk, dict(op="master", gain=0.2), 8)
    cue(desk, dict(op="track", track=lead["id"], muted=True), 8)
    desk.send("edit", edits=[dict(op="track", track=bus["id"], solo=False)])
    cue(desk, dict(op="master", gain=0.25), 0)
    desk.send("undo")
    opts = dict(range="custom", start=4.25, end=12.5)
    plan = desk.command("export", format="midi", preview=True, **opts)["bounce"]
    assert plan["ppq"] == 960 and plan["ticks"] == 7920 and plan["has_notes"]
    assert not list(root.rglob("*.mid*"))
    for ext in ["mid", "midi"]:
        dest = root / f"score.{ext}"
        desk.send("export", path=str(dest), tail="release", ok=False, **opts)
        assert not dest.exists()
        desk.send("export", path=str(dest), **opts)
        desk.send("export", path=str(dest), ok=False, **opts)
    stored = desk.command("export", name="Score.mid", format="midi", **opts)
    path = Path(stored["path"])
    assert path == root / "library/exports/Score.mid"
    data = path.read_bytes()
    assert data == (root / "score.mid").read_bytes() == (root / "score.midi").read_bytes()
    assert data[:14] == struct.pack(">4sIHHH", b"MThd", 6, 1, 3, 960)
    assert data.count(b"MTrk") == 3 and data.count(b"\xff\x2f\x00") == 3
    print("Solo bus, silent layers, rising gain, mute and exact Undo; identical type-1 MIDI to .mid, .midi and managed, 960 PPQ")


def fixture(source):
    song = json.loads(Path(source).read_bytes())
    song.pop("conductor", None)
    lead, other, bus = (song["tracks"][i] for i in (0, 1, 4))
    song["tracks"] = [lead, other, bus]
    bus["solo"] = True
    lead["gain"] = 0
    lead["automation"] = [dict(param="gain", points=[dict(beat=8, value=0), dict(beat=9, value=1)])]
    for track in (lead, other):
        c = track["clips"][0]
        track["clips"] = [dict(id=c["id"], name="Phrase", start=0, length=16, muted=False,
                               notes=[dict(id=n["id"], pitch=60 + i, velocity=0.6, start=beat, length=2)
                                      for i, (beat, n) in enumerate(zip((0, 7, 12), c["notes"]))])]
    return song


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        path = root / "mix.cadence"
        song = fixture(sys.argv[2])
        path.write_text(json.dumps(song))
        desk = Feed(str(Path(sys.argv[1]).resolve()), root, path)
        try:
            check(desk, root, song)
        finally:
            desk.close()
