#!/usr/bin/env python3
"""Exercise static chain recall in a private profile."""

import json
import os
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
from control import Feed


def check(desk, root):
    desk.pulse()
    files = root / "library/chains"
    track, key = 1, 280
    name = "Warm lead"
    path = files / f"{name}.cadence-chain"
    points = [dict(beat=0, value=.3), dict(beat=8, value=.7)]
    rack = [dict(kind="relay", mix=.45, mix_curve=points, params=dict(feedback=.3)),
            dict(kind="chorus", bypass=True, mix=.5, time=.4)]

    def reject(op, **fields):
        rev = desk.generation
        desk.send("command", ok=False, command=dict(op=op, **fields))
        assert desk.generation == rev

    def edit(*ops):
        desk.send("edit", label="Shape a rack", edits=ops)

    def strip(project):
        return next(t for t in project["tracks"] if t["id"] == track)

    edit(dict(op="inserts", track=track, effects=rack))
    source = desk.command("project")
    rev = desk.generation
    result = desk.command("save_chain", name=name, track=track)
    assert result["saved_revision"] == rev and desk.generation == rev
    assert desk.command("files")["chains"] == [path.name]
    data = path.read_bytes()
    saved = json.loads(data)
    static = [dict(s) for s in strip(source)["inserts"]]
    assert static[0].pop("mix_curve") == points
    assert saved == dict(version=1, name=name, effects=static)
    reject("save_chain", name=path.name, track=track)
    reject("save_chain", name="../escaped", track=track)
    reject("save_chain", name=name, track=0, overwrite=True)
    assert path.read_bytes() == data
    desk.command("recall_chain", name=path.name, track=None)
    master = desk.command("project")
    assert master == dict(source, inserts=static)
    desk.send("undo")
    assert desk.command("project") == source
    desk.command("recall_chain", name=name, track=track)
    after = desk.command("project")
    assert strip(after) == dict(strip(source), inserts=static)
    desk.send("undo")
    assert desk.command("project") == source
    edit(dict(op="inserts", effects=[]))
    reject("save_chain", name="Empty")
    desk.send("undo")
    edit(dict(op="duck", track=track, sidechain=dict(source=key, depth_db=0)),
         dict(op="insert", track=track, kind="bus_comp", params=dict(external=1)))
    desk.command("save_chain", name=name, track=track, overwrite=True)
    desk.send("undo")
    reject("recall_chain", name=name, track=track)
    reject("recall_chain", name=name)
    assert desk.command("project") == source
    desk.send("redo")
    desk.command("recall_chain", name=name, track=track)
    assert strip(desk.command("project"))["routing"]["duck"]["source"] == key
    print("Static chain on Master and track, one Undo, overwrite and external key guards")
    for effects in [[], [rack[0]], [dict(kind="delay", params={})], static * 4]:
        path.write_text(json.dumps(dict(saved, effects=effects)))
        reject("recall_chain", name=name, track=track)
    path.unlink()
    secret = root / "untouched"
    secret.write_bytes(data)
    path.symlink_to(secret)
    reject("recall_chain", name=name, track=track)
    reject("save_chain", name=name, track=track, overwrite=True)
    assert path.is_symlink() and secret.read_bytes() == data and not desk.command("files")["chains"]
    print("Rejected malformed, automated, oversize, traversal and linked chain files")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        desk = Feed(Path(sys.argv[1]).resolve(), root, None)
        try:
            check(desk, root)
        finally:
            desk.close()
