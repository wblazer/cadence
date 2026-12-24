#!/usr/bin/env python3
"""Check the editor's five-second pin against edits, transport and version changes."""

import os
from pathlib import Path
import shutil
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from control import Feed


def match(desk, step, ok=True, **args):
    reply = desk.send("match", ok=ok, step=step, **args)
    if not ok:
        return reply["text"]
    state = reply["data"]
    assert set(state) == {"pinned", "ready", "pending", "job", "playing", "side", "start", "end",
                          "a_lufs", "b_lufs", "a_trim_db", "b_trim_db"}
    return state


def scan(desk, step):
    state = match(desk, step)
    job = state["job"]
    assert job and state["pending"]
    desk.send("command", ok=False, command=dict(op="listen", job=job))
    deadline = time.monotonic() + 30
    while state["pending"]:
        assert time.monotonic() < deadline
        time.sleep(.08)
        state = match(desk, "poll", job=job)
        assert not state["playing"]
    assert state["pinned"] and not state["job"]
    return state


def exercise(desk):
    assert desk.pulse()["output"] == "streaming"
    initial = desk.command("project")
    before = desk.command("history")
    revision = desk.generation
    desk.send("command", ok=False, command=dict(op="match", step="pin"))
    match(desk, "pin", False, generation=revision-1)
    match(desk, "pin", False, path="/not-an-input")
    match(desk, "prepare", False)
    desk.send("seek", beat=initial["length"]-.05)
    match(desk, "pin", False)
    desk.send("seek", beat=4.25)
    pin = scan(desk, "pin")
    assert pin["start"] == 4.25 and not pin["ready"]
    assert match(desk, "dismiss")["pinned"]
    assert desk.command("history") == before and desk.generation == revision
    desk.command("edit", label="Lower master", edits=[dict(op="master", gain=.37)])
    desk.send("seek", beat=16.5)
    prepared = scan(desk, "prepare")
    assert prepared["ready"] and prepared["start"] == pin["start"] and prepared["end"] == pin["end"]
    assert prepared["a_trim_db"] == prepared["b_lufs"]-pin["a_lufs"] < 0 and prepared["b_trim_db"] == 0
    assert desk.pulse()["beat"] == 16.5
    history = desk.command("history")
    match(desk, "switch", False, side="b")
    match(desk, "play", False, side="c")
    assert match(desk, "play", side="a")["playing"]
    desk.send("gesture", active=True)
    assert not match(desk, "status")["playing"]
    match(desk, "play", False, side="b")
    desk.send("gesture", active=False)
    assert match(desk, "play", side="b")["playing"]
    desk.send("device", do="output", rate=44100)
    assert not match(desk, "status")["playing"]
    assert "48 kHz" in match(desk, "play", False, side="a")
    desk.send("device", do="release")
    match(desk, "play", False, side="a")
    assert desk.command("history") == history and desk.generation == revision+1
    desk.send("undo")
    assert desk.command("project") == initial and match(desk, "status")["pinned"]
    assert not match(desk, "status")["ready"]
    same = scan(desk, "prepare")
    assert same["a_lufs"] == same["b_lufs"] and same["a_trim_db"] == same["b_trim_db"] == 0
    desk.command("edit", label="Change timing", edits=[dict(op="tempo", bpm=117)])
    assert "Timing changed" in match(desk, "prepare", False)
    desk.send("undo")
    job = match(desk, "prepare")["job"]
    match(desk, "dismiss", generation=revision)
    match(desk, "poll", False, job=job)
    job = match(desk, "prepare")["job"]
    desk.command("edit", label="Raise master", edits=[dict(op="master", gain=1)])
    match(desk, "poll", False, job=job)
    assert not match(desk, "status")["ready"]
    louder = scan(desk, "prepare")
    assert louder["a_trim_db"] == 0 and louder["b_trim_db"] == pin["a_lufs"]-louder["b_lufs"] < 0
    desk.command("song", name="Kite String")
    assert not match(desk, "status")["pinned"]
    desk.send("undo")
    assert not match(desk, "status")["pinned"]
    print("Pin stayed at beat 4.25 through edits and Undo; both trim directions and equal loudness passed")
    print("Job ownership, stale results, clock, output, gesture and song boundaries passed")


if __name__ == "__main__":
    os.umask(0o077)
    catalog = Path(os.environ["CADENCE_CATALOG"])
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        source = root / "song.cadence"
        shutil.copyfile(catalog / "apricot-radio.cadence", source)
        studio = Feed(Path(sys.argv[1]).resolve(), root, source)
        try:
            exercise(studio)
        finally:
            studio.close()
