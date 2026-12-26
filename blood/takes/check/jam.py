#!/usr/bin/env python3
"""Exercise the live launcher through the studio window protocol."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

from stack import Desk


def exercise(d, root):
    d.pulse()
    original = d.generation
    board = d.command("launcher", limit=2)
    serial = board["generation"]

    def launch(kind, ok=True, **action):
        nonlocal serial
        cmd = dict(op="launch", generation=serial, action=dict(kind=kind, **action))
        msg = d.send("command", command=cmd, ok=ok)
        if not ok:
            return msg
        state = msg["data"]
        assert state["generation"] == serial + 1
        serial += 1
        return state

    assert not board["active"] and board["next_offset"] == 2
    d.send("seek", beat=3.5)
    d.wait(lambda m: m["kind"] == "pulse" and abs(m["beat"] - 3.5) < 1e-5)
    opened = launch("open")
    assert opened["phase"] == "ready" and opened["return_beat"] == 3.5
    d.send("command", command=dict(op="launch", generation=0, action={"kind":"back"}), ok=False)
    d.send("comp", do="open", clip=2, ok=False)
    launch("fire", clips=[2, 2], ok=False)
    launch("scene", scene=0, ok=False)
    launch("grid", grid="pulse")
    launch("fire", clips=[2])
    live = d.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > 0.13 and max(m["peaks"]) > 0)
    print("first pad", live["beat"], "meters", live["peaks"])
    launch("snapshot")
    launch("scene", scene=1, grid="two_bars")
    launch("stop", track=1, grid="bar")
    board = d.command("launcher")
    assert board["scene_list"][-1]["clips"] == [2]
    row = board["track_list"][0]
    assert row["playing"]["clip"] == 2 and row["queued"] == dict(beat=4, clip=None, once=False)
    assert board["track_list"][1]["queued"]["beat"] == 7.5
    launch("cancel")
    assert all(t["queued"] is None for t in d.command("launcher")["track_list"])
    launch("back", ok=False)
    launch("fire", clips=[202], once=True, grid="pulse")
    f = d.wait(lambda m: m["kind"] == "pulse" and m["beat"] > 4.05)
    print("meter change", f["beat"], "meters", f["peaks"])
    launch("scene", scene=1, grid="half_pulse")
    row = d.command("launcher")["track_list"][2]
    assert row["queued"]["beat"] == 4.25, row
    d.wait(lambda m: m["kind"] == "pulse" and m["beat"] > 4.27)
    assert d.command("launcher")["track_list"][2]["playing"]["clip"] == 402
    state = launch("finish", grid="pulse")
    assert state["phase"] == "finishing" and state["finish_beat"] == 4.5, state
    d.wait(lambda m: m["kind"] == "pulse" and not m["playing"] and m["beat"] == 4.5)
    print("review", d.command("launcher")["phase"], "at", state["finish_beat"])
    assert d.generation == original
    launch("take", end=5, ok=False)
    receipt = launch("take")
    assert not receipt["active"] and receipt["committed"]
    assert receipt["undo"]["label"] == "Jam 2: replaced arrangement (4.5 beats)" and receipt["undo"]["author"] == "you"
    d.pulse()
    assert d.snapshot["before_jam"] == original, (d.snapshot["generation"], d.snapshot["before_jam"], original)
    assert d.generation == original + 1
    assert d.command("versions")["current"] == receipt["version"]
    path = root / "Jam.cadence"
    d.send("save_as", path=str(path))
    take = json.loads(path.read_text())
    assert take["length"] == 4.5
    starts = [[c["start"] for c in t["clips"]] for t in take["tracks"]]
    assert starts[0] == [0, 4.25] and starts[1][-1] == 4.25 and starts[2] == [4.25], starts
    print("take clip starts", starts)
    d.send("undo")
    restored = root / "Restored.cadence"
    d.send("save_as", path=str(restored))
    assert json.loads(restored.read_text()) == json.loads((root / "Low Tide.cadence").read_text())
    d.send("redo")
    d.send("open", path=str(path))
    launch("open")
    launch("scene", scene=1)
    d.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > 0.2)
    assert launch("finish", grid="now")["phase"] == "review"
    assert launch("restart")["events"] == 0
    assert not launch("back")["active"]
    print("commit, save, undo, redo, reopen, restart and return passed")


def audio(d, root, path):
    dst = root / "Switchyard.cadence"
    shutil.copyfile(path, dst)
    d.send("open", path=str(dst))
    serial = d.command("launcher")["generation"]

    def launch(kind, **action):
        nonlocal serial
        result = d.command("launch", generation=serial, action=dict(kind=kind, **action))
        serial += 1
        assert result["generation"] == serial
        return result

    launch("open")
    launch("fire", clips=[290], once=True)
    signal = d.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["peaks"][6] > 0)
    print("Doppler one shot", signal["beat"], "peak", signal["peaks"][6])
    d.wait(lambda m: m["kind"] == "pulse" and m["beat"] > 4.05)
    assert d.command("launcher")["track_list"][6]["playing"] is None
    launch("fire", clips=[101, 290], grid="pulse")
    d.wait(lambda m: m["kind"] == "pulse" and m["beat"] > 9.05 and m["peaks"][6] > 0)
    launch("finish", grid="now")
    assert launch("take", end=9)["committed"]
    out = root / "Doppler.cadence"
    d.send("save_as", path=str(out))
    p = json.loads(out.read_text())
    clips = p["tracks"][6]["clips"]
    assert [(c["start"], c["length"], c["audio"]["source"]) for c in clips] == [(0, 4, 291), (5, 4, 291)]
    assert p["media"] == json.loads(dst.read_text())["media"]
    print("audio launch · 2 windows share source 291 · original PCM intact")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path = root / "Low Tide.cadence"
        shutil.copyfile(sys.argv[2], path)
        desk = Desk(Path(sys.argv[1]).resolve(), root, path)
        try:
            exercise(desk, root)
            if len(sys.argv) == 4:
                audio(desk, root, sys.argv[3])
        finally:
            desk.close()
