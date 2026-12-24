#!/usr/bin/env python3
"""Exercise every stock sound, rack and control on a private copy of Apricot Radio."""

import os
from pathlib import Path
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from control import Feed


def expanded(device, values):
    return {p["key"]: values.get(p["key"], p["default"]) for p in device["params"]}


def check(desk):
    desk.pulse()
    original = desk.command("project")
    bank = desk.command("production")
    devices = {d["kind"]: d for d in bank["devices"]}
    ids = {t["name"]: t["id"] for t in original["tracks"]}
    assert len(devices) >= 15
    lead, vox, key = (ids[name] for name in ("Call sign", "Vox chops", "Kick & snap"))

    def strip(target):
        return next(t for t in desk.command("project")["tracks"] if t["id"] == target)

    def change(*ops):
        desk.send("edit", edits=ops, label="Check stock controls")

    def target(kind):
        return {"chop": vox, "alloy": key}.get(kind, lead)

    source = strip(vox)["patch"]["sample"]
    for preset in bank["presets"]:
        patch = preset["patch"]
        kind = patch["instrument"]
        track = target(kind)
        change(dict(op="preset", track=track, name=preset["name"]))
        current = strip(track)["patch"]
        assert current["instrument"] == kind
        assert current["params"] == expanded(devices[kind], patch.get("params", {})), preset["name"]
        if kind == "chop":
            assert current["sample"] == source
    print(len(bank["presets"]), "production presets loaded with their declared values and defaults")

    change(dict(op="duck", track=lead, sidechain=dict(source=key, depth_db=0)))
    for chain in bank["chains"]:
        change(dict(op="chain", track=lead, name=chain["name"]))
        slots = strip(lead)["inserts"]
        assert len(slots) == len(chain["effects"])
        for slot, specification in zip(slots, chain["effects"]):
            kind = specification["kind"]
            assert slot["kind"] == kind and slot["bypass"] == specification.get("bypass", False)
            if kind in devices:
                assert slot["mix"] == specification.get("mix", 1)
                assert slot["params"] == expanded(devices[kind], specification.get("params", {}))
    print(len(bank["chains"]), "chains loaded in order with detector key available")

    for kind, device in devices.items():
        for boundary in ("min", "max"):
            params = {p["key"]: p[boundary] for p in device["params"]}
            if device["type"] == "instrument":
                change(dict(op="patch", track=target(kind), patch=dict(instrument=kind, params=params)))
                saved = strip(target(kind))["patch"]
            else:
                change(dict(op="inserts", track=lead, effects=[dict(kind=kind, params=params)]))
                saved = strip(lead)["inserts"][0]
            assert saved["params"] == params, (kind, boundary)
    print(sum(len(d["params"]) for d in devices.values()), "device controls at both bounds")

    curve = [dict(beat=i / 64, value=(i % 32) / 32) for i in range(4096)]
    start = time.monotonic()
    change(dict(op="inserts", effects=[dict(kind="soft_clip"), dict(kind="peak_limit")]),
           dict(op="insert", index=0, mix_curve=curve))
    elapsed = time.monotonic() - start
    current = desk.command("project")
    assert current["inserts"][0]["mix_curve"] == curve
    for invalid in (curve + [dict(beat=64, value=1)], [curve[0], curve[0]], curve[1::-1],
                    [dict(beat=0, value=1.1)], [dict(beat=-1, value=0)]):
        desk.send("edit", ok=False, edits=[dict(op="insert", index=0, mix_curve=invalid)], label="Bad curve")
    assert desk.command("project") == current
    assert [t["clips"] for t in current["tracks"]] == [t["clips"] for t in original["tracks"]]
    print(f"4096-point master curve committed in {elapsed:.3f}s; rejected malformed curves, clips intact")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        studio = Feed(Path(sys.argv[1]).resolve(), Path(tmp), None)
        try:
            check(studio)
        finally:
            studio.close()
