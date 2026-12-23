#!/usr/bin/env python3
"""Check unapproved rack behavior using saved metadata, not plug-in code."""

import json
import os
from pathlib import Path
import sys
import tempfile

from control import Feed


def check(desk, root, song, slot):
    desk.pulse()
    first, second = song["tracks"][:2]
    assert desk.command("project")["tracks"][0]["plugins"] == first["plugins"]
    shelf = desk.command("plugins")
    assert shelf["total"] == 0
    assert [(t["track"], t["status"]) for t in shelf["tracks"]] == [
        (first["id"], "unavailable"), (second["id"], "unavailable")]
    desk.send("play")
    peaks = [0.0] * len(song["tracks"])
    while True:
        pulse = desk.pulse()
        peaks = [max(p, q) for p, q in zip(peaks, pulse["peaks"], strict=True)]
        if pulse["beat"] > 1:
            break
        assert pulse["playing"]
    desk.send("stop")
    assert peaks[0] == 0 and peaks[1] > 0.001 and max(peaks[2:4]) > 0.001, peaks
    print("Unavailable instrument silent, effect dry and other tracks audible:", peaks)
    initial = desk.generation
    rack = [dict(op="plugin_rack", track=song["tracks"][2]["id"], plugins=[slot])]
    for action in ["edit", "preview"]:
        assert "approved" in desk.send(action, ok=False, edits=rack)["text"]
    assert "approved" in desk.send("command", ok=False, command=dict(
        op="propose", label="Unapproved", edits=rack))["text"]
    for op in ["print_track", "print_plugins"]:
        desk.send("command", ok=False, command=dict(op=op, track=first["id"]))
    desk.send("command", ok=False, command=dict(op="listen", beats=1))
    for fmt in ["wav", "flac"]:
        path = root / f"mix.{fmt}"
        opts = dict(range="custom", start=0, end=1, tail="exact")
        desk.send("export", ok=False, path=str(path), **opts)
        desk.send("command", ok=False, command=dict(op="export", format=fmt, name="mix", **opts))
        assert not path.exists() and not (root / "library/exports" / path.name).exists()
    assert initial == desk.generation
    copy = root / "copy.cadence"
    desk.send("save_as", path=str(copy))
    assert json.loads(copy.read_text()) == song
    edits = [dict(op="plugin_rack", track=t["id"], plugins=[]) for t in (first, second)]
    desk.send("edit", edits=edits)
    assert not desk.command("plugins")["tracks"]
    assert not desk.command("listen", beats=1)["analysis"]["silent"]
    desk.send("undo")
    assert desk.command("plugins") == shelf
    print("Missing racks preserved, no approval through edits or preview, blocked partial renders, clear and Undo")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        path = root / "racks.cadence"
        song = json.loads(Path(sys.argv[2]).read_text())
        for i, kind in enumerate(["instrument", "effect"]):
            slot = dict(id=str(i + 1) * 64, name=f"Missing {kind}", kind=kind, bypass=False, wet=1.0, params=[])
            song["tracks"][i]["plugins"] = [slot]
        path.write_text(json.dumps(song))
        desk = Feed(str(Path(sys.argv[1]).resolve()), root, path)
        try:
            check(desk, root, song, slot)
        finally:
            desk.close()
