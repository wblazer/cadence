#!/usr/bin/env python3
"""Check song switches, including equal contents, score detachment and recovery."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import wave

sys.dont_write_bytecode = True
from control import Feed


def detached(desk, name):
    desk.pulse()
    frame = desk.snapshot
    assert frame["name"] == name and frame["dirty"]
    assert not frame["path"] and not frame["score_path"]


def external(desk, root):
    tape = root / "tape.wav"
    with wave.open(str(tape), "wb") as f:
        f.setparams((1, 2, 8000, 0, "NONE", ""))
        f.writeframes(b"\x00\x20\x00\xe0" * (4000 * 31))
    desk.send("import", path=str(tape))
    first = root / "first.cadence"
    desk.send("save_as", path=str(first))
    media = json.loads(first.read_bytes())["media"][0]
    filename = media["sample"]["disk"]["id"] + ".wav"
    (root / "library/media" / filename).unlink()
    tape.unlink()
    desk.send("new")
    desk.send("open", path=str(first))
    peaks = desk.send("wave", source=media["id"], bins=64)["data"]
    desk.send("new")
    desk.send("undo")
    detached(desk, "Second")
    assert desk.send("wave", source=media["id"], bins=64)["data"] == peaks
    second = root / "second.cadence"
    desk.send("save_as", path=str(second))
    assert (root / "first.cadence.media" / filename).read_bytes() == (root / "second.cadence.media" / filename).read_bytes()
    print("Detached disk history: restored peaks and copied audio without import source or cache")


def check(desk, root, song):
    desk.pulse()
    before = song.read_bytes()
    data = json.loads(before)
    name = data["name"]
    wave = data["media"][0]["id"]
    peaks = desk.send("wave", source=wave, bins=71)["data"]
    assert not desk.command("history")["edits"]
    copy = root / "same.cadence"
    desk.send("save_as", path=str(copy))
    desk.send("open", path=str(song))
    entry = desk.command("history")["edits"][0]
    assert entry["switches_song"] and entry["label"] == "Open session"
    desk.send("undo")
    detached(desk, name)
    desk.send("redo")
    detached(desk, name)
    assert desk.send("wave", source=wave, bins=71)["data"] == peaks
    desk.send("new", name="Second")
    desk.pulse()
    assert desk.snapshot["name"] == "Second"
    desk.send("open", path=str(root / "missing.cadence"), ok=False)
    desk.send("undo")
    detached(desk, name)
    assert desk.send("wave", source=wave, bins=71)["data"] == peaks
    desk.send("save_as", path=str(root / "detached.cadence"))
    assert (root / "detached.cadence").read_bytes() == before
    assert song.read_bytes() == copy.read_bytes() == before
    desk.send("redo")
    detached(desk, "Second")
    desk.command("song", name="Apricot Radio")
    desk.send("undo")
    detached(desk, "Second")
    external(desk, root)
    score = root / "Example.score"
    shutil.copyfile(Path(__file__).resolve().parents[2] / "score/Example.score", score)
    text = score.read_bytes()
    desk.send("open", path=str(score))
    desk.pulse()
    assert desk.snapshot["score_path"] == str(score)
    desk.send("undo")
    detached(desk, "Second")
    desk.send("redo")
    detached(desk, "Eight bars")
    assert score.read_bytes() == text
    print("Identical Open, New, missing path, media/peaks, factory, score, detached Undo/Redo: OK")


def main(executable, sessions):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        song = root / "Copper Hour.cadence"
        source = Path(sessions) / "Printed instruments" / song.name
        shutil.copyfile(source, song)
        if Path(str(source) + ".media").is_dir():
            shutil.copytree(str(source) + ".media", str(song) + ".media")
        desk = Feed(Path(executable).resolve(), root, song)
        try:
            check(desk, root, song)
        finally:
            desk.close()
        fresh = Feed(Path(executable).resolve(), root, None)
        try:
            fresh.pulse()
            original = fresh.snapshot["name"]
            assert fresh.command("files")["recovery"]
            fresh.command("recover", slot=1)
            detached(fresh, "Eight bars")
            fresh.send("undo")
            detached(fresh, original)
            fresh.send("redo")
            detached(fresh, "Eight bars")
            print("Recover previous session, Undo to startup and Redo: OK")
            stack = root / "Salt Glass.cadence"
            shutil.copyfile(Path(sessions) / "Salt Glass" / stack.name, stack)
            fresh.send("open", path=str(stack))
            pick = dict(op="comp", clip=153, action=dict(kind="pick", lane=2, start=4, end=6))
            original_stack = fresh.command("project")
            applied = fresh.command("edit", label="Use the second lane", edits=[pick])
            assert applied["changed"] and fresh.command("project") != original_stack
            fresh.send("seek", beat=4)
            assert fresh.pulse()["beat"] >= 4
            fresh.send("stop")
            fresh.send("undo")
            assert fresh.command("project") == original_stack
            assert fresh.pulse()["beat"] == 0
            print("Comp pick applied directly; seek, Stop and single Undo: OK")
            generation = fresh.generation
            fresh.send("comp", do="open", clip=153, generation=generation-1, ok=False)
            fresh.send("comp", do="open", clip=153)
            assert fresh.command("status")["take_editor"]["clip"] == 153
            assert fresh.pulse()["comp"]["clip"] == 153
            fresh.send("device", do="input", channels="auto")
            fresh.send("device", do="release", ok=False)
            fresh.send("new", ok=False)
            fresh.send("edit", edits=[dict(op="tempo", bpm=128)], ok=False)
            fresh.send("preview", edits=[dict(op="master", gain=0.2)], ok=False)
            fresh.send("take", step="start", ok=False)
            fresh.send("command", command=dict(op="undo"), ok=False)
            fresh.send("play")
            fresh.send("pause")
            fresh.command("panic")
            fresh.send("comp", do="close")
            assert fresh.generation == generation and not fresh.command("status").get("take_editor")
            print("Comp lock: private draft, reads and input selection, routed transport, rejected stale open, writes and capture: OK")
        finally:
            fresh.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
