#!/usr/bin/env python3
"""Check parameter lane editing and persistence without creating any notes."""

import json
import os
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
from control import Feed


def check(desk, root):
    desk.pulse()
    devices = desk.command("production")["devices"]
    lanes = {(d["kind"], p["key"]): (p["automation"], p.get("requires"))
             for d in devices for p in d["params"] if p.get("automation")}
    bands = ("low_db", "bell1_db", "bell2_db", "bell3_db", "high_db")
    assert lanes == {("relay", "feedback"): ("linear", None), ("stereo_field", "width_pct"): ("linear", None),
                     ("precision_eq", "hp_hz"): ("log", "hp_slope"), ("precision_eq", "lp_hz"): ("log", "lp_slope"),
                     **{("precision_eq", key): ("linear", None) for key in bands}}

    def lane(key, *values):
        return dict(key=key, points=[dict(beat=beat, value=v) for beat, v in enumerate(values)])

    def edit(*ops, ok=True):
        desk.send("edit", label="Ride an insert", edits=ops, ok=ok)

    def change(index, **fields):
        return dict(op="insert", track=1, index=index, **fields)

    def slots(project):
        return next(t for t in project["tracks"] if t["id"] == 1)["inserts"]

    wet = lane("wet", .4, .7)["points"]
    feedback = lane("feedback", 0, .9)
    low = lane("lp_hz", 500, 22000)
    high = lane("hp_hz", 20, 2000)
    width = lane("width_pct", 0, 200)
    original = desk.command("project")
    edit(dict(op="inserts", track=1, effects=[
        dict(kind="relay", params=dict(feedback=.34), mix=.25, mix_curve=wet, param_curve=feedback),
        dict(kind="precision_eq", param_curve=low)]),
        change(1, params=dict(lp_slope=1)),
        dict(op="inserts", effects=[dict(kind="stereo_field", param_curve=width)]))
    desk.pulse()
    project = desk.command("project")
    assert slots(project)[0]["param_curve"] == feedback and slots(project)[1]["param_curve"] == low
    assert slots(desk.snapshot)[0]["mix_curve"] == wet and slots(desk.snapshot)[0]["param_curve"] == feedback
    assert desk.snapshot["inserts"][0]["param_curve"] == width
    revision = desk.generation
    for bad in (None, {}, dict(key="feedback"), lane("mode", 1), lane("drift", .2), lane("width_pct", 1),
                lane("feedback", -.001), lane("feedback", .9001), lane("feedback", None),
                dict(key="feedback", points=[dict(beat=2, value=.1)] * 2),
                dict(key="feedback", points=[dict(beat=project["length"] + 1, value=.1)])):
        edit(change(0, param_curve=bad), ok=False)
    edit(change(1, params=dict(lp_slope=0)), ok=False)
    edit(change(1, param_curve=high), ok=False)
    assert desk.generation == revision and desk.command("project") == project
    edit(change(1, param_curve=high, params=dict(hp_slope=2)), change(1, move_to=0))
    eq, relay = slots(desk.command("project"))
    assert eq["param_curve"] == high and relay == slots(project)[0]
    edit(change(1, param_curve=lane("feedback")))
    restored = slots(desk.command("project"))[1]
    assert "param_curve" not in restored and restored["mix_curve"] == wet
    assert restored["mix"] == .25 and restored["params"]["feedback"] == .34
    desk.send("undo")
    desk.command("save_chain", name="Static", track=1)
    static = json.loads((root / "library/chains/Static.cadence-chain").read_bytes())
    assert all(not {"mix_curve", "param_curve"}.intersection(s) for s in static["effects"])
    desk.send("undo")
    assert desk.command("project") == project
    desk.send("undo")
    assert desk.command("project") == original
    desk.send("redo")
    long = [dict(beat=i / 1024, value=.25) for i in range(4097)]
    edit(change(0, param_curve=dict(key="feedback", points=long)), ok=False)
    edit(change(0, param_curve=dict(key="feedback", points=long[:-1])))
    for key in bands:
        bound = 18 if key.startswith("bell") else 15
        edit(change(1, param_curve=lane(key, -bound, 0, bound), mix_curve=wet))
        edit(change(1, param_curve=lane(key, bound + .01)), ok=False)
        eq = slots(desk.command("project"))[1]
        assert eq["param_curve"] == lane(key, -bound, 0, bound) and eq["mix_curve"] == wet
    target = root / "Ride.cadence"
    desk.send("save_as", path=str(target))
    desk.send("open", path=str(target))
    assert slots(desk.command("project"))[0]["param_curve"]["points"] == long[:-1]
    assert slots(desk.command("project"))[1] == eq
    print("Nine targets, native units, slope guards, 4096 points, wet coexistence, reorder, clear, Undo, static chain and reopen")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        desk = Feed(Path(sys.argv[1]).resolve(), root, None)
        try:
            check(desk, root)
        finally:
            desk.close()
