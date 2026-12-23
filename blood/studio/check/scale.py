#!/usr/bin/env python3
"""Open the scale fixture and edit the last track through the real studio."""

import json
import os
from pathlib import Path
import sys
import tempfile
import time

from control import Feed


def fixture(source):
    song = json.loads(Path(source).read_bytes())
    template = song["tracks"][1]
    tracks = [dict(template, id=n, name=f"Layer {i + 1}", clips=[])
              for i, n in enumerate([1, *range(3, 2051)])]
    notes = [dict(id=2051 + i, start=i * 2, length=2, velocity=0.7, pitch=48 + i)
             for i in range(8)]
    tracks[-1]["clips"] = [dict(id=2, name="Last voice", start=0, length=16, muted=False, notes=notes)]
    song.update(name="Scale check", tracks=tracks, loop_start=0, loop_end=16, looping=True)
    return song


def check(desk, root, song, started):
    pulse = desk.pulse()
    assert desk.snapshot["name"] == song["name"]
    assert len(desk.snapshot["tracks"]) == 2049
    assert len(pulse["peaks"]) == 2049 and len(pulse["stereo"]) == 4098
    print("Open to snapshot + pulse", round(time.monotonic() - started, 3), "s")
    ids = []
    offset = 0
    pages = 0
    while offset is not None:
        page = desk.command("tracks", offset=offset, limit=256)
        assert page["total"] == 2049
        ids.extend(t["id"] for t in page["tracks"])
        offset = page["next_offset"]
        pages += 1
    assert pages == 9 and ids == [t["id"] for t in song["tracks"]]
    print(pages, "pages,", len(set(ids)), "distinct IDs, last", ids[-1])
    desk.send("select", track=2050, clip=2)
    desk.send("play")
    playing = desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["peaks"][-1] > 0.01)
    assert not any(playing["peaks"][:-1]) and len(playing["stereo"]) == 4098
    print("Last row stereo", playing["stereo"][-2:], "channels", len(playing["stereo"]))
    before = desk.generation
    start = time.monotonic()
    desk.send("edit", label="High layer", edits=[dict(op="track", track=2050, gain=0.25, name="Quiet")])
    assert desk.generation != before
    desk.send("edit", generation=before, edits=[dict(op="track", track=2050, gain=1)], ok=False)
    entry = desk.command("history")["edits"][0]
    assert entry["tracks"] == [2050] and entry["label"] == "High layer", entry
    print("Last row edit, stale rejection + history", round(time.monotonic() - start, 3), "s")
    desk.send("edit", edits=[dict(op="move_track", track=2050, index=0)])
    desk.pulse()
    assert desk.snapshot["tracks"][0]["id"] == 2050
    assert desk.pulse()["playing"]
    desk.send("stop")
    desk.send("undo")
    desk.send("undo")
    a, b = root / "A.cadence", root / "B.cadence"
    desk.send("save_as", path=str(a))
    assert json.loads(a.read_bytes()) == song
    desk.send("redo")
    desk.send("redo")
    desk.send("save_as", path=str(b))
    assert not desk.snapshot["dirty"] and desk.snapshot["path"] == str(b)
    edited = json.loads(b.read_bytes())
    moved = song["tracks"].pop()
    moved.update(gain=0.25, name="Quiet")
    song["tracks"].insert(0, moved)
    assert edited == song
    desk.send("open", path=str(b))
    desk.pulse()
    assert len(desk.snapshot["tracks"]) == 2049 and desk.snapshot["tracks"][0]["name"] == "Quiet"
    print("Reordered during playback, two Undo + two Redo, exact Save As and reopen:", b.stat().st_size, "bytes")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        path = root / "scale.cadence"
        song = fixture(sys.argv[2])
        path.write_text(json.dumps(song, separators=(",", ":")))
        started = time.monotonic()
        desk = Feed(str(Path(sys.argv[1]).resolve()), root, path)
        try:
            check(desk, root, song, started)
        finally:
            desk.close()
