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


def capacity(exe, folder):
    desk = Feed(exe, folder, None)
    try:
        desk.pulse()
        desk.send("new")
        names = {}
        for i in range(253):
            name = f"Cut {i}"
            ident = desk.command("checkpoint", name=name)["version"]
            names[ident] = name
            edit(desk, f"Tempo {i}", 121 + i % 2)
        reject(desk, "checkpoint", name="Over capacity")
        for i in range(10):
            edit(desk, f"Move {i}", 110 + i % 2)
        tree = desk.command("versions", limit=256)
        assert tree["total"] == 256 and not tree["warning"]
        assert {v["version"]: v["checkpoint"] for v in tree["versions"] if v["checkpoint"]} == names
        desk.send("undo")
        assert desk.command("project")["bpm"] == 110
        desk.send("redo")
        assert desk.command("project")["bpm"] == 111
        desk.command("restore", version=ident)
        assert desk.command("checkpoint", name="Renamed")["version"] == ident
        desk.send("save_as", path=str(folder / "Full.cadence"))
    finally:
        desk.close()
    desk = Feed(exe, folder, folder / "Full.cadence")
    try:
        desk.pulse()
        names[ident] = "Renamed"
        tree = desk.command("versions", limit=256)
        assert {v["version"]: v["checkpoint"] for v in tree["versions"] if v["checkpoint"]} == names
        print("253 named checkpoints protected across further edits, immediate Undo, Redo, rename and reopen; 254th rejected")
    finally:
        desk.close()


def main(exe, source):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        path = folder / "Working.cadence"
        shutil.copyfile(source, path)
        desk = Feed(Path(exe).resolve(), folder, path)
        try:
            root, a, b, c = exercise(desk)
            desk.send("save")
            assert json.loads(path.read_bytes()) == desk.command("project")
            assert desk.command("versions")["saved"] == c
            desk.command("checkpoint", name="Final tempo")
            d = edit(desk, "Later", 128)
        finally:
            desk.close()
        before = path.read_bytes()
        versions, = (folder / "library/versions").glob("*.json")
        assert versions.stat().st_mode & 0o077 == 0
        assert versions.parent.stat().st_mode & 0o077 == 0
        desk = Feed(Path(exe).resolve(), folder, path)
        try:
            desk.pulse()
            history = desk.command("versions")
            assert history["current"] == history["saved"] == c and history["return_version"] == d, history
            nodes = {n["version"]: n for n in history["versions"]}
            assert set(nodes) == {root, a, b, c, d}
            assert nodes[c]["checkpoint"] == "Final tempo"
            assert nodes[a]["checkpoint"] == "First cut"
            desk.command("redo", version=d)
            assert desk.command("project")["bpm"] == 128
            desk.command("restore", version=b)
            assert desk.command("project")["bpm"] == 101
            desk.send("undo")
            assert desk.command("project")["bpm"] == 114
            desk.command("redo", version=c)
            desk.pulse()
            assert not desk.snapshot["dirty"]
            assert path.read_bytes() == before
            print("Restart: original IDs, named nodes, saved cursor, unsaved return, both redo paths and clean flag: OK")
        finally:
            desk.close()
        other = folder / "Copy.cadence"
        shutil.copyfile(path, other)
        for profile, song in [(folder, other), (folder / "separate", path), (folder, path)]:
            profile.mkdir(exist_ok=True)
            if profile == folder and song == path:
                data = json.loads(path.read_bytes())
                data["name"] = "Outside"
                path.write_text(json.dumps(data))
            desk = Feed(Path(exe).resolve(), profile, song)
            try:
                desk.pulse()
                assert desk.command("versions")["total"] == 1
                reject(desk, "restore", version=b)
                assert desk.command("project") == json.loads(song.read_bytes())
            finally:
                desk.close()
        print("Equal-byte copy, second profile and outside replacement never inherit another tree: OK")
        capacity(Path(exe).resolve(), folder)


if __name__ == "__main__":
    main(*sys.argv[1:])
