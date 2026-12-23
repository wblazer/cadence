#!/usr/bin/env python3
"""Exercise trusted offline classification on both patch and timeline media."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "storage/check"))
from control import Feed
from offline import prepare


def blocked(desk, root):
    target = root / "missing.wav"
    denied = desk.send("export", format="wav", sample_rate=48000, path=str(target), ok=False)
    assert "relink" in denied["text"].lower() and not target.exists()
    command = dict(op="export", format="wav", name="Missing")
    desk.send("command", command=command, ok=False)
    assert not (root / "library/exports/Missing.wav").exists()
    desk.send("save_as", path=str(root / "missing.cadence"), ok=False)
    assert not (root / "missing.cadence").exists()


def check(desk, root):
    desk.pulse()
    desk.send("open", path=str(root / "lost.cadence"))
    desk.pulse()
    assert desk.snapshot["path"] == str(root / "lost.cadence")
    blocked(desk, root)
    desk.send("play")
    desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > 0.05)
    desk.send("stop")
    desk.send("new")
    desk.send("undo")
    blocked(desk, root)
    desk.send("open", path=str(root / "real.cadence"), ok=False)
    blocked(desk, root)
    desk.send("open", path=str(root / "trusted.cadence"))
    desk.send("export", format="wav", sample_rate=8000, range="custom", start=0, end=1,
              tail="exact", path=str(root / "real.wav"))
    assert (root / "real.wav").stat().st_size > 44
    desk.send("undo")
    blocked(desk, root)
    desk.send("redo")
    desk.send("save_as", path=str(root / "collected.cadence"))
    for name in ["empty", "broken", "header", "invalid"]:
        desk.send("open", path=str(root / f"{name}.cadence"))
        blocked(desk, root)
    for name in ["symlink", "hardlink", "pipe", "folder", "conflict", "badid", "badcrc"]:
        before = desk.generation
        desk.send("open", path=str(root / f"{name}.cadence"), ok=False)
        assert desk.generation == before
        blocked(desk, root)
    print("Missing/damaged sources: live transport, detached history, blocked save and export, trusted reopen, unsafe inputs rejected")
    desk.send("open", path=str(root / "lost.cadence"))
    original = json.loads((root / "lost.cadence").read_bytes())
    item = original["media"][0]
    filename = item["sample"]["disk"]["id"] + ".wav"
    tape = root / "trusted.cadence.media" / filename
    other = root / "broken.cadence.media" / filename
    revision = desk.generation
    desk.send("import", path=str(other), ok=False)
    desk.send("import", path=str(tape), generation=revision-1, ok=False)
    assert desk.generation == revision
    blocked(desk, root)
    desk.send("import", path=str(tape))
    assert desk.generation == revision + 1
    peaks = desk.send("wave", source=item["id"], bins=240)["data"]["peaks"]
    assert len(peaks) == 240 and max(peaks) > 0
    desk.send("undo")
    blocked(desk, root)
    desk.send("redo")
    repaired = root / "restored.cadence"
    desk.send("save_as", path=str(repaired))
    song = json.loads(repaired.read_bytes())
    disk = song["media"][0]["sample"]["disk"]
    assert disk["id"] != item["sample"]["disk"]["id"]
    assert disk["crc32"] == item["sample"]["disk"]["crc32"]
    assert song["tracks"][0]["patch"]["sample"]["disk"] == disk
    assert len(song["tracks"]) == len(original["tracks"])
    assert json.loads((root / "lost.cadence").read_bytes()) == original
    desk.send("new")
    cached = root / "library/media" / (disk["id"] + ".wav")
    if cached.exists():
        cached.unlink()
    desk.send("open", path=str(repaired))
    assert desk.send("wave", source=item["id"], bins=240)["data"]["peaks"] == peaks
    print("Matching Import restored timeline and patch in one revision, rejected wrong/stale input, Undo, Redo, Save As and cache-free reopen: OK")


def main(executable, sessions):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        prepare(root, Path(sessions) / "Printed instruments/Copper Hour.cadence")
        shutil.copyfile(root / "lost.cadence", root / "trusted.cadence")
        shutil.copytree(root / "real.cadence.media", root / "trusted.cadence.media")
        desk = Feed(Path(executable).resolve(), root, None)
        try:
            check(desk, root)
        finally:
            desk.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
