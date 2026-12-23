#!/usr/bin/env python3
"""Exercise versions through the private editor connection."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True
from control import Feed


def edit(desk, label, bpm):
    result = desk.command("edit", label=label, edits=[dict(op="tempo", bpm=bpm)])
    assert result["changed"] and result["undo"]["label"] == label
    return result["version"]


def reject(desk, op, **fields):
    before = desk.generation
    desk.send("command", ok=False, command=dict(op=op, **fields))
    assert desk.generation == before


def exercise(desk):
    desk.pulse()
    root = desk.command("versions")["current"]
    initial = desk.command("project")
    reject(desk, "propose", label="Not an edit", edits=[dict(op="tempo", bpm=113)])
    assert desk.command("project") == initial
    a = edit(desk, "Faster", 114)
    revision = desk.generation
    assert desk.command("checkpoint", name="First cut")["version"] == a
    assert desk.generation > revision
    desk.send("command", ok=False, generation=revision, command=dict(op="restore", version=root))
    reject(desk, "checkpoint", name=" ")
    reject(desk, "restore", version=0)
    b = edit(desk, "Bring it back", 101)
    desk.send("undo")
    c = edit(desk, "Push", 127)
    tree = desk.command("versions", limit=2)
    assert tree["current"] == c and tree["total"] == 4
    assert tree["next_offset"] == 2 and [v["version"] for v in tree["versions"]] == [c, b]
    page = desk.command("versions", offset=2)
    assert page["next_offset"] == 0
    first, source = page["versions"]
    assert source["version"] == root and source["parent"] == 0
    assert first["version"] == a and first["checkpoint"] == "First cut"
    assert first["children"] == [c, b] and first["preferred"] == c
    reject(desk, "redo", version=b)
    desk.command("restore", version=b)
    assert desk.command("project")["bpm"] == 101
    tree = desk.command("versions")
    assert tree["current"] == b and tree["return_version"] == c
    desk.command("restore", version=tree["return_version"])
    assert desk.command("project")["bpm"] == 127
    desk.send("undo")
    desk.command("redo", version=b)
    desk.send("undo")
    desk.send("redo")
    assert desk.command("project")["bpm"] == 101
    assert [e["label"] for e in desk.command("history")["edits"]] == ["Bring it back", "Faster"]
    desk.command("restore", version=root)
    assert desk.command("project") == initial
    desk.command("restore", version=c)
    assert desk.command("versions")["total"] == 4
    print("Two futures, checkpoint, paging, guarded restore/return, selected and default Redo: OK")
    return root, a, b, c


def main(exe, source):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        path = folder / "Working.cadence"
        shutil.copyfile(source, path)
        desk = Feed(Path(exe).resolve(), folder, path)
        try:
            exercise(desk)
            desk.send("save")
            assert json.loads(path.read_bytes()) == desk.command("project")
        finally:
            desk.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
