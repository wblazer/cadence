#!/usr/bin/env python3
"""Probe post-fader routing and detectors on the automated Kite String reed."""

import ctypes as c
import json
import math
import sys
import tempfile

from check_voices import CATALOG, Render, load


def session():
    song = json.loads((CATALOG / "assets/kite-string.cadence").read_text())
    reed = next(t for t in song["tracks"] if t["id"] == 3)
    assert any(curve["param"] == "gain" for curve in reed["automation"])
    buses = [{"id": i, "gain": 1, "reverb": 0} for i in range(101, 105)]
    reed["routing"] = {"sends": [{"target": b["id"], "pre": i == 0, "db": 0}
                                 for i, b in enumerate(buses[:2])]}
    for i, bus in enumerate(buses[2:]):
        bus["routing"] = {"duck": {"source": 3, "pre": i == 0, "threshold_db": -45}}
    song.update(tracks=[reed, *buses], inserts=[])
    return song


def taps(lib, song):
    with Render(lib, song) as r:
        lib.play(r.p, 1)
        out = (c.c_float * 512)()
        levels = (c.c_float * 10)()
        duck = (c.c_float * 5)()
        snapshots = []
        for _ in range(256):
            lib.render(r.p, out, 256)
            lib.cadence_renderer_last(r.p, levels, duck, 5)
            snapshots.append((*levels[:6], *duck[3:]))
        return list(zip(*snapshots))


def near(actual, ref, factor):
    assert max(map(abs, ref)) > .001
    assert max(abs(x - y * factor) for x, y in zip(actual, ref)) < 1e-5


def check(lib):
    lib.cadence_renderer_last.argtypes = [c.c_void_p, c.c_void_p, c.c_void_p, c.c_size_t]
    lib.cadence_renderer_last.restype = c.c_float
    song = session()
    reed, pre, post, *_ = song["tracks"]
    ref = taps(lib, song)
    assert min(ref[6]) < .8 and min(ref[7]) < .8
    reed.update(trim_db=0, gain=0)
    assert taps(lib, song) == ref
    for db in (-90, -6, 12):
        reed["trim_db"] = db
        now = taps(lib, song)
        factor = 0 if db == -90 else math.pow(10, db / 20)
        assert ref[2:4] == now[2:4] and ref[6] == now[6]
        for i in (0, 1, 4, 5):
            near(now[i], ref[i], factor)
        if db == -90:
            assert min(now[7]) == 1
    reed["trim_db"] = 0
    pre["trim_db"] = -6
    now = taps(lib, song)
    near(now[2], ref[2], math.pow(10, -.3))
    assert now[:2] == ref[:2] and now[4:] == ref[4:]
    print("Trim: gain automation, -90/-6/+12 dB, pre/post sends and keys, return trim OK")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(load(sys.argv[1], directory))
