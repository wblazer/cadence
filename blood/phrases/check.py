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
    assert frame["phrases"] == [row] and frame.get("pending") is None
    key = row["phrase"]
    desk.send("edit", edits=[note(127, start=21.75, velocity=0.743), note(114, pitch=76)])
    hand = desk.command("project")
    links = desk.command("phrases", phrase=key)
    pitch = dict(kind="pitch", phrase=key, note=127, pitch=71)
    assert "Stale" in agent(root, desk, pitch, ok=False, offset=-1)
    for bad in [dict(note=0), dict(note=999), dict(pitch=74), dict(pitch=128), dict(pitch="71"), dict(other=1)]:
        fail(desk, **(pitch | bad))
    fail(desk, kind="link", clip=2, beats=4)
    assert desk.command("project") == hand and desk.command("phrases", phrase=key) == links
    receipt = agent(root, desk, pitch)
    assert receipt["committed"] and receipt["repeats"] == 8 and receipt["kept"] == []
    assert receipt["label"] == "D5 → B4 in 8 repeats"
    assert receipt["lines"] == ["03.4.1 · E5 keeps its own pitch",
                                "06.2.4 · B4 keeps its own timing and dynamics"], receipt
    b = desk.command("phrases", phrase=key)
    assert "pending" not in b and receipt["undo"]["author"] == "agent"
    assert b["phrases"][0]["shared"][2]["pitch"] == 71
    assert [d["text"] for d in b["phrases"][0]["repeats"][5]["different"]] == ["B4 0.25 later", "B4 60% → 74%"]
    expected = copy.deepcopy(hand)
    for n in expected["tracks"][0]["clips"][0]["notes"]:
        if n["id"] in range(102, 140, 5):
            n["pitch"] = 71
    assert desk.command("project") == expected
    assert desk.command("project") == expected
    assert desk.command("phrases", phrase=key) == b
    desk.send("undo")
    assert desk.command("project") == hand and desk.command("phrases", phrase=key) == links
    desk.send("redo")
    assert desk.command("project") == expected and desk.command("phrases", phrase=key) == b
    print("8/8 first D5s; second D5, bar-three E5 and late/louder bar six intact; agent/desktop, guards, named edit, Undo/Redo")
    desk.send("edit", edits=[note(104, pitch=72, velocity=0.95)])
    changes = dict(kind="carry", phrase=key, repeat=1, only=[dict(note=104, field="pitch")])
    carry = desk.command("phrase", action=changes)
    assert carry["repeats"] == 6 and carry["kept"][0]["note"] == 114
    desk.send("undo")
    assert desk.command("phrase", action=changes)["lines"] == carry["lines"]
    fail(desk, **changes)
    assert agent(root, desk, dict(kind="unlink", phrase=key))["unlinked"] == key
    desk.send("undo")
    assert not desk.command("phrases")["phrases"]
    print("Selective pitch carry, local conflict preserved, Undo, stale pick rejected, Unlink survives Undo")


def copies(root, desk):
    fixture(desk, 1)
    action = dict(kind="copy", clip=2, beats=4, copies=7)
    fail(desk, **(action | {"copies": 128}))
    original = desk.command("project")
    for commit in (False, True):
        receipt = desk.command("phrase", action=action)
        assert receipt["repeats"] == 7 and len(receipt["created"]["notes"]) == 35
        assert desk.command("phrases")["phrases"][0]["phrase"] == receipt["phrase"]
        if commit:
            assert receipt["phrase"] > first and set(receipt["created"]["notes"]).isdisjoint(ids)
        else:
            first, ids = receipt["phrase"], receipt["created"]["notes"]
            desk.send("undo")
        if not commit:
            assert desk.command("project") == original and not desk.command("phrases")["phrases"]
    links = desk.command("phrases", phrase=receipt["phrase"])
    assert len(links["phrases"][0]["repeats"]) == 8
    desk.send("undo")
    assert desk.command("project") == original and not desk.command("phrases")["phrases"]
    desk.send("redo")
    assert desk.command("phrases", phrase=receipt["phrase"]) == links
    desk.send("undo")
    desk.send("edit", edits=[note(102, pitch=71)])
    desk.send("redo", ok=False)
    assert not desk.command("phrases")["phrases"]
    print("7 in-clip copies; 35 new IDs, stable links and disjoint IDs across history branches")


def assert_no_change(desk, **action):
    before = desk.command("project"), desk.command("phrases"), desk.command("history")
    message = fail(desk, **action)
    assert (desk.command("project"), desk.command("phrases"), desk.command("history")) == before
    return message


def notes(desk):
    return {n["id"]: n for t in desk.command("project")["tracks"] for c in t["clips"] for n in c["notes"]}


def exceptions(root, desk):
    fixture(desk, 4)
    key = link(desk)["phrase"]
    desk.send("edit", edits=[note(102, pitch=72), note(108, pitch=71), note(107, start=5.75, velocity=0.9),
                             dict(op="remove_notes", clip=2, notes=[112])])
    pitch = dict(kind="pitch", phrase=key, note=102, pitch=71)
    assert_no_change(desk, **(pitch | {"note": 112}))
    answer = desk.command("phrase", action=pitch)
    assert answer["repeats"] == 1
    assert [k["text"] for k in answer["kept"]] == [
        "C5 keeps its own pitch", "B4 already plays here", "D5 is left out here"]
    assert "02.2.4 · D5 keeps its own timing and dynamics" in answer["lines"]
    assert notes(desk)[117]["pitch"] == 71
    desk.send("undo")
    desk.send("edit", edits=[note(117, pitch=70)])
    assert "No linked notes can change" in assert_no_change(desk, **pitch)
    fixture(desk, 2)
    key = link(desk)["phrase"]
    desk.send("edit", edits=[note(102, start=1.625, pitch=71), note(107, start=5.75)])
    result = desk.command("phrase", action=dict(kind="carry", phrase=key, repeat=1))
    assert result["lines"] == ["02.2.4 · B4 keeps its own timing"]
    assert notes(desk)[107]["start"] == 5.75
    desk.send("undo")
    print("Missing match, local anchor, overlap, all-conflict refusal, pitch and local timing in the same move")


def add_remove(root, desk):
    fixture(desk, 4)
    key = link(desk)["phrase"]
    new = dict(id=900, start=1, length=0.25, pitch=60, velocity=0.5)
    desk.send("edit", edits=[note(108, pitch=68), dict(op="add_notes", clip=2, notes=[new]),
                             dict(op="remove_notes", clip=2, notes=[103])])
    carry = dict(kind="carry", phrase=key, repeat=1)
    receipt = desk.command("phrase", action=carry)
    assert [k["text"] for k in receipt["kept"]] == ["G#4 was changed here, so it stays"]
    after = notes(desk)
    assert 113 not in after and after[108]["pitch"] == 68
    row = desk.command("phrases", phrase=key)["phrases"][0]
    ids = [r["notes"][-1] for r in row["repeats"]]
    assert ids == [900, *receipt["created"]["notes"]]
    assert [after[i]["start"] for i in ids] == [1, 5, 9, 13]
    desk.send("edit", edits=[note(ids[2], pitch=62)])
    desk.command("phrase", action=carry | {"repeat": 3})
    assert {notes(desk)[i]["pitch"] for i in ids} == {62}
    print("Add/remove by ID, changed local note retained, newly minted notes linked on subsequent carry")


def presence(root, desk):
    fixture(desk, 4)
    key = link(desk)["phrase"]
    desk.send("edit", edits=[dict(op="split", clip=2, beat=10, id=50)])
    row = desk.command("phrases", phrase=key)["phrases"][0]
    assert [r["state"] for r in row["repeats"]] == ["here", "here", "apart", "apart"]
    assert "split" in assert_no_change(desk, kind="carry", phrase=key, repeat=3)
    desk.send("edit", edits=[note(100, pitch=60)])
    assert desk.command("phrase", action=dict(kind="carry", phrase=key, repeat=1))["repeats"] == 1
    desk.send("undo")
    fixture(desk, 1)
    desk.send("edit", edits=[dict(op="duplicate_clip", clip=2, id=20, start=8),
                             dict(op="duplicate_clip", clip=2, id=30, start=16)])
    assert "in the way" in assert_no_change(desk, kind="copy", clip=2, copies=3)
    assert_no_change(desk, kind="link", clip=2, clips=[20, 555])
    row = link(desk, clips=[20, 30, 20])
    desk.send("edit", edits=[dict(op="clip", clip=20, name="Bridge", start=33.5),
                             dict(op="remove_clip", clip=30),
                             dict(op="duplicate_clip", clip=2, id=40, start=48), note(102, pitch=71)])
    key = row["phrase"]
    repeats = desk.command("phrases", phrase=key)["phrases"][0]["repeats"]
    assert [r["state"] for r in repeats] == ["here", "here", "gone"]
    assert repeats[1]["song_beat"] == 33.5
    assert "deleted" in assert_no_change(desk, kind="carry", phrase=key, repeat=3)
    assert desk.command("phrase", action=dict(kind="carry", phrase=key, repeat=1))["repeats"] == 1
    assert desk.command("clip", clip=40)["notes"][2]["pitch"] == 74
    desk.send("undo")
    desk.send("undo")
    assert desk.command("phrases", phrase=key)["phrases"] == [row]
    desk.send("new")
    assert not desk.command("phrases")["phrases"]
    desk.send("undo")
    assert desk.command("phrases", phrase=key)["phrases"] == [row]
    print("Explicit clips, overlap refusal, split, moved/renamed, deleted and independent duplicate; links restored across Open history")


def recycled(root, desk):
    fixture(desk, 4)
    key = link(desk)["phrase"]
    gone = notes(desk)[112]
    desk.send("edit", edits=[dict(op="remove_notes", clip=2, notes=[112])])
    for route in ("action", "command"):
        write = dict(label="Reinsert", edits=[dict(op="add_notes", clip=2, notes=[gone])])
        if route == "action":
            desk.send("edit", **write)
        else:
            desk.command("edit", **write)
        desk.send("edit", edits=[note(102, pitch=71)])
        action = dict(kind="carry", phrase=key, repeat=1)
        assert desk.command("phrase", action=action)["repeats"] == 2
        assert notes(desk)[112]["pitch"] == 74
        desk.send("undo")
        desk.send("undo")
        desk.send("undo")
    desk.send("undo")
    desk.send("edit", edits=[note(102, pitch=71)])
    assert desk.command("phrase", action=action)["repeats"] == 3
    assert notes(desk)[112]["pitch"] == 71
    desk.send("undo")
    fixture(desk, 4)
    desk.send("edit", edits=[dict(op="remove_notes", clip=2, notes=[112])])
    desk.send("edit", edits=[dict(op="add_notes", clip=2, notes=[gone])])
    row = link(desk)
    desk.send("undo")
    desk.send("undo")
    earlier = desk.command("phrases", phrase=row["phrase"])["phrases"][0]
    assert earlier["repeats"][2]["notes"][2] == 0
    desk.send("redo")
    desk.send("redo")
    assert desk.command("phrases", phrase=row["phrase"])["phrases"] == [row]
    print("Reused ID detached on edit and command, original ownership restored by Undo")


def alignment(root, desk):
    fixture(desk)
    desk.send("edit", edits=[note(124, start=19.06, velocity=0.72), note(125, pitch=62),
                             dict(op="remove_notes", clip=2, notes=[132]),
                             dict(op="transpose", clip=2, notes=list(range(105, 110)), semitones=-12)])
    found = desk.command("phrases", clip=2, beats=4)["found"]
    assert found["different"] == 3 and found["repeats"] == 7
    row = link(desk)
    assert row["repeats"][5]["notes"] == [130, 131, 0, 133, 134]
    assert row["repeats"][4]["different"][0]["text"] == "E4 → D4"
    desk.send("edit", edits=[note(129, start=21.06, velocity=0.72), note(104, pitch=71)])
    assert desk.command("phrase", action=dict(kind="carry", phrase=row["phrase"], repeat=1))["repeats"] == 6
    now = notes(desk)
    assert (now[129]["pitch"], now[129]["start"], now[129]["velocity"], now[127]["pitch"]) == (71, 21.06, 0.72, 74)
    desk.send("undo")
    fixture(desk, 3)
    row = link(desk)
    desk.send("edit", edits=[dict(op="transpose", clip=2, notes=[102, 107, 112], semitones=-3)])
    desk.send("edit", edits=[dict(op="tempo", bpm=120)])
    desk.send("undo")
    assert desk.command("phrase", action=dict(kind="carry", phrase=row["phrase"], repeat=2)) == dict(committed=False, repeats=0)
    desk.send("redo")
    assert all(not r["different"] for r in desk.command("phrases")["phrases"][0]["repeats"])
    desk.send("undo")
    desk.send("undo")
    assert desk.command("phrases", phrase=row["phrase"])["phrases"] == [row]
    print("Matching excludes unrelated melody; late, changed and absent notes recognized; crossing D5s follow IDs; no-change catch-up")


def boundaries(root, desk):
    fixture(desk, 4)
    for invalid in [dict(start=-1), dict(beats=0.125), dict(name="  "), dict(name="ä"*65),
                    dict(name="a\nb"), dict(clips=[None]), dict(clip=0), dict(clips=[1])]:
        assert_no_change(desk, **(dict(kind="link", clip=2, beats=4) | invalid))
    desk.send("edit", edits=[dict(op="transpose", clip=2, notes=list(range(110, 120)), semitones=-12)])
    row = agent(root, desk, dict(kind="link", clip=2, beats=4, name="é"*64))["phrases"][0]
    assert row["author"] == "agent" and len(row["repeats"]) == 2
    desk.send("edit", edits=[note(104, start=11.125)])
    for kind in ["link", "copy"]:
        action = dict(kind=kind, clip=2, start=8, beats=4)
        if kind == "copy":
            action["copies"] = 1
        assert "already linked" in assert_no_change(desk, **action)
    agent(root, desk, dict(kind="unlink", phrase=row["phrase"]))
    fixture(desk, 1)
    desk.send("edit", edits=[dict(op="clip", clip=2, length=8, muted=True),
                             dict(op="performance", clip=2, points=[dict(beat=1, state=dict(bend=2048))])])
    assert "wheel" in assert_no_change(desk, kind="copy", clip=2, beats=4, copies=1)
    desk.command("phrase", action=dict(kind="copy", clip=2, copies=1))
    clips = desk.command("project")["tracks"][0]["clips"]
    assert len(clips) == 2 and all(c["muted"] and c["performance"][0]["state"]["bend"] == 2048 for c in clips)
    fixture(desk, 1)
    points = [dict(id=100+i, start=i/4, length=0.125, pitch=70, velocity=0.7) for i in range(257)]
    desk.send("edit", edits=[dict(op="clip", clip=2, length=65), dict(op="replace_notes", clip=2, notes=points)])
    assert "256" in assert_no_change(desk, kind="copy", clip=2, copies=1)
    assert "Too many" in assert_no_change(desk, kind="link", clip=2, beats=0.25)
    assert "31" in assert_no_change(desk, kind="copy", clip=2, beats=64, copies=32)
    print("Validation, cross-phrase claims after moving a note, agent-owned unlink, wheel guard and muted whole-copy; 256/128/8192 limits")


def low_tide(root, desk):
    original = desk.command("project")
    source = original["tracks"][0]["clips"][0]
    assert source["performance"]
    fail(desk, kind="copy", clip=2, beats=4, copies=1)
    copy_action = dict(kind="copy", clip=2, copies=2)
    result = desk.command("phrase", action=copy_action)
    assert len(result["created"]["clips"]) == 2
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
    desk.send("redo")
    assert [r["phrase"] for r in desk.command("phrases")["phrases"]] == [1]
    desk.send("undo")
    assert desk.command("phrases", phrase=2)["phrases"] == [row]
    receipt = desk.command("phrase", action=dict(kind="pitch", phrase=row["phrase"], note=802, pitch=55))
    assert receipt["repeats"] == 2
    desk.send("undo")
    assert desk.command("project") == original
    desk.send("new")
    desk.send("undo")
    desk.send("redo")
    assert not desk.command("phrases")["phrases"]
    desk.send("undo")
    assert desk.command("phrases", phrase=row["phrase"])["phrases"] == [row]
    print("Low Tide: full clip copies keep wheel/touch data through real save; session-only links; meter-aware pitch and Undo")


def restart(exe, source):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path = root / source.name
        shutil.copyfile(source, path)
        for step in range(3):
            desk = Feed(exe, root, path)
            try:
                desk.pulse()
                if step == 0:
                    original = desk.command("versions")["current"]
                    row = link(desk)
                elif step == 1:
                    assert desk.command("phrases", phrase=row["phrase"])["phrases"] == [row]
                    agent(root, desk, dict(kind="unlink", phrase=row["phrase"]))
                else:
                    assert desk.command("phrases")["phrases"] == []
                assert desk.command("versions")["current"] == original
                assert path.read_bytes() == source.read_bytes()
            finally:
                desk.close()
        print("Link-only and unlink-only changes survived restart without changing the song file or version")


def main():
    os.umask(0o077)
    exe, project = map(lambda arg: Path(arg).resolve(), sys.argv[1:])
    restart(exe, project)
    for check in (handoff, copies, low_tide, exceptions, add_remove, presence, recycled, alignment, boundaries):
        with session(exe, project) as (root, desk):
            check(root, desk)


if __name__ == "__main__":
    main()
