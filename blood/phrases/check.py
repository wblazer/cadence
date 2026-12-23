#!/usr/bin/env python3
"""Exercise the assembled Blood studio over a private window channel and agent socket."""

import copy
import json
import os
from pathlib import Path
import shutil
import socket
import sys
import tempfile
from contextlib import contextmanager

sys.path.insert(0, str(Path(__file__).absolute().parents[1] / "studio/check"))
from control import Feed


@contextmanager
def session(exe, source):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path = root / source.name
        shutil.copyfile(source, path)
        desk = Feed(exe, root, path)
        try:
            desk.channel.settimeout(30)
            desk.pulse()
            assert desk.snapshot["name"] == json.loads(path.read_bytes())["name"]
            yield root, desk
        finally:
            desk.close()


def agent(root, desk, action, ok=True, offset=0):
    request = {"command": {"op": "phrase", "action": action}, "if_revision": desk.generation + offset}
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
        stream.settimeout(10)
        stream.connect(str(root / "studio.sock"))
        stream.sendall(json.dumps(request).encode() + b"\n")
        with stream.makefile("rb") as reader:
            answer = json.loads(reader.readline())
    reply = answer["Ok"]
    assert reply["ok"] == ok, reply
    desk.generation = reply["revision"]
    return reply["data"] if ok else reply["error"]


def fixture(desk, bars=8):
    desk.send("new")
    bar = [(0, 0.5, 64), (0.5, 1, 67), (1.5, 0.5, 74), (2, 1, 69), (3, 0.75, 74)]
    notes = [dict(id=100 + 5*b + k, start=4*b + start, length=length, pitch=pitch,
                  velocity=0.6 if k else 0.8)
             for b in range(bars) for k, (start, length, pitch) in enumerate(bar)]
    desk.send("edit", edits=[dict(op="clip", clip=2, length=bars*4),
                             dict(op="replace_notes", clip=2, notes=notes)])


def note(ident, **fields):
    return dict(op="note", clip=2, note=ident, **fields)


def link(desk, **fields):
    data = desk.command("phrase", action=dict(kind="link", clip=2, beats=4, **fields))
    return data["phrases"][-1]


def fail(desk, **action):
    generation = desk.generation
    result = desk.send("command", ok=False, command=dict(op="phrase", action=action))
    assert desk.generation == generation
    return result["text"]


def handoff(root, desk):
    fixture(desk)
    assert desk.command("phrases", clip=2, beats=4)["found"]["repeats"] == 8
    old = desk.generation
    row = link(desk, name="Hook")
    assert desk.generation == old+1 and row["author"] == "you"
    assert row["repeats"][5]["notes"] == list(range(125, 130))
    frame = desk.wait(lambda x: x["kind"] == "phrases" and x["generation"] == desk.generation)
    assert frame["phrases"] == [row] and frame["pending"] is None
    key = row["phrase"]
    desk.send("edit", edits=[note(127, start=21.75, velocity=0.743), note(114, pitch=76)])
    hand = desk.command("project")
    links = desk.command("phrases", phrase=key)
    pitch = dict(kind="pitch", phrase=key, note=127, pitch=71)
    assert "musician" in agent(root, desk, dict(kind="unlink", phrase=key), ok=False)
    assert "Stale" in agent(root, desk, pitch, ok=False, offset=-1)
    for bad in [dict(note=0), dict(note=999), dict(pitch=74), dict(pitch=128), dict(pitch="71"), dict(other=1)]:
        fail(desk, **(pitch | bad))
    fail(desk, kind="link", clip=2, beats=4)
    assert desk.command("project") == hand and desk.command("phrases", phrase=key) == links
    receipt = agent(root, desk, pitch)
    assert receipt["staged"] and receipt["repeats"] == 8 and receipt["kept"] == []
    assert receipt["label"] == "D5 → B4 in 8 repeats"
    assert receipt["lines"] == ["03.4.1 · E5 keeps its own pitch",
                                "06.2.4 · B4 keeps its own timing and dynamics"], receipt
    b = desk.command("phrases", phrase=key)
    assert b["pending"] == {k: receipt[k] for k in ("label", "lines", "kept")}
    assert b["phrases"][0]["shared"][2]["pitch"] == 71
    assert [d["text"] for d in b["phrases"][0]["repeats"][5]["different"]] == ["B4 0.25 later", "B4 60% → 74%"]
    expected = copy.deepcopy(hand)
    for n in expected["tracks"][0]["clips"][0]["notes"]:
        if n["id"] in range(102, 140, 5):
            n["pitch"] = 71
    assert desk.command("project") == expected
    desk.command("compare", side="a")
    assert desk.command("project") == hand
    assert desk.command("phrases", phrase=key)["phrases"] == links["phrases"]
    fail(desk, **pitch)
    fail(desk, kind="unlink", phrase=key)
    desk.send("undo", ok=False)
    desk.send("keep")
    assert desk.command("project") == expected
    assert desk.command("phrases", phrase=key) == dict(b, pending=None)
    desk.send("undo")
    assert desk.command("project") == hand and desk.command("phrases", phrase=key) == links
    desk.send("redo")
    assert desk.command("project") == expected and desk.command("phrases", phrase=key) == dict(b, pending=None)
    print("8/8 first D5s; second D5, bar-three E5 and late/louder bar six intact; agent/desktop, guards, Keep from A, Undo/Redo")
    desk.send("edit", edits=[note(104, pitch=72, velocity=0.95)])
    changes = dict(kind="carry", phrase=key, repeat=1, only=[dict(note=104, field="pitch")])
    carry = desk.command("phrase", action=changes)
    assert carry["repeats"] == 6 and carry["kept"][0]["note"] == 114
    desk.send("discard")
    assert desk.command("phrase", action=changes)["lines"] == carry["lines"]
    desk.send("keep")
    fail(desk, **changes)
    desk.command("phrase", action=dict(kind="unlink", phrase=key))
    desk.send("undo")
    assert not desk.command("phrases")["phrases"]
    print("Selective pitch carry, local conflict preserved, Discard, stale pick rejected, Unlink survives Undo")


def copies(root, desk):
    fixture(desk, 1)
    action = dict(kind="copy", clip=2, beats=4, copies=7)
    fail(desk, **(action | {"copies": 128}))
    original = desk.command("project")
    for commit in (False, True):
        receipt = desk.command("phrase", action=action)
        assert receipt["repeats"] == 7 and len(receipt["created"]["notes"]) == 35
        assert desk.command("phrases")["phrases"][0]["phrase"] == 0
        desk.command("compare", side="a")
        assert desk.command("phrases")["phrases"] == []
        desk.send("keep" if commit else "discard")
        if not commit:
            assert desk.command("project") == original and not desk.command("phrases")["phrases"]
    links = desk.command("phrases", phrase=1)
    assert len(links["phrases"][0]["repeats"]) == 8
    desk.send("undo")
    assert desk.command("project") == original and not desk.command("phrases")["phrases"]
    desk.send("redo")
    assert desk.command("phrases", phrase=1) == links
    desk.send("undo")
    desk.send("edit", edits=[note(102, pitch=71)])
    desk.send("redo", ok=False)
    assert not desk.command("phrases")["phrases"]
    print("7 in-clip copies; 35 new IDs, A/B, Discard, Keep, Undo/Redo, history fork")


def low_tide(root, desk):
    original = desk.command("project")
    source = original["tracks"][0]["clips"][0]
    assert source["performance"]
    fail(desk, kind="copy", clip=2, beats=4, copies=1)
    copy_action = dict(kind="copy", clip=2, copies=2)
    result = desk.command("phrase", action=copy_action)
    assert len(result["created"]["clips"]) == 2
    desk.send("keep")
    target = root / "kept.cadence"
    desk.send("save_as", path=str(target))
    saved = json.loads(target.read_bytes())
    assert "phrases" not in saved and "links" not in saved
    clips = saved["tracks"][0]["clips"]
    assert [c["start"] for c in clips] == [0, 16, 32]
    assert all(c["performance"] == source["performance"] and c["name"] == source["name"] for c in clips)
    desk.send("undo")
    assert desk.command("project") == original
    row = link(desk)
    assert row["phrase"] == 2
    assert len(row["repeats"]) == 2
    receipt = desk.command("phrase", action=dict(kind="pitch", phrase=row["phrase"], note=802, pitch=55))
    assert receipt["repeats"] == 2
    desk.send("keep")
    desk.send("undo")
    assert desk.command("project") == original
    desk.send("new")
    desk.send("undo")
    desk.send("redo")
    assert not desk.command("phrases")["phrases"]
    desk.send("undo")
    assert not desk.command("phrases")["phrases"]
    print("Low Tide: full clip copies keep wheel/touch data through real save; session-only links; meter-aware pitch and Undo")


def main():
    os.umask(0o077)
    exe, project = map(lambda arg: Path(arg).resolve(), sys.argv[1:])
    for check in (handoff, copies, low_tide):
        with session(exe, project) as (root, desk):
            check(root, desk)


if __name__ == "__main__":
    main()
