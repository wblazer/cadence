#!/usr/bin/env python3
"""Check strip trim against an existing absolute gain lane."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True
from control import Feed


def check(desk):
    desk.pulse()
    before = desk.command("project")
    track = next(t for t in before["tracks"] if t["patch"]["instrument"] == "kit"
                 and any(a["param"] == "gain" and a["points"] for a in t["automation"]))
    tid = track["id"]

    def strip(project):
        return next(t for t in project["tracks"] if t["id"] == tid)

    def change(db, ok=True, **kwargs):
        desk.send("edit", ok=ok, edits=[dict(op="track", track=tid, trim_db=db)],
                  label="Balance the kit", **kwargs)

    assert "trim_db" not in track and strip(desk.snapshot)["trim_db"] == 0
    rev = desk.generation
    for value in (-90.001, 12.001, None, "-6", True):
        change(value, ok=False)
    desk.send("edit", ok=False, edits=[dict(op="master", trim_db=-6)], label="Invalid master trim")
    assert desk.generation == rev and desk.command("project") == before
    change(-6)
    desk.pulse()
    assert desk.generation == rev + 1 and strip(desk.snapshot)["trim_db"] == -6
    change(-3, ok=False, generation=rev)
    after = desk.command("project")
    assert strip(after) == dict(track, trim_db=-6)
    desk.send("undo")
    assert desk.command("project") == before
    desk.send("redo")
    assert desk.command("project") == after
    for db in (-90, 12):
        change(db)
        assert strip(desk.command("project")) == dict(track, trim_db=db)
    change(0)
    assert desk.command("project") == before
    print("Sparse trim: bounds, stale edits, snapshot, original lane, exact reset, one Undo and Redo")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        path = root / "source.cadence"
        shutil.copyfile(Path(os.environ["CADENCE_CATALOG"]) / "six-forty-six.cadence", path)
        desk = Feed(Path(sys.argv[1]).resolve(), root, path)
        try:
            check(desk)
        finally:
            desk.close()
