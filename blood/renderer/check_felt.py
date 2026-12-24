#!/usr/bin/env python3
"""Measure centered Felt on the existing Moth Atlas performance, without key/random pan."""

import json
import math
import sys
import tempfile

from check_voices import CATALOG, PATCHES, Render, energy, load


def check(lib):
    song = json.loads((CATALOG / "assets/moth-atlas.cadence").read_text())
    track = next(t for t in song["tracks"] if t["id"] == 66)
    song.update(tracks=[track], inserts=[])
    track.update(pan=0, reverb=0, delay=0, inserts=[])
    for name, patch in PATCHES.items():
        if patch["instrument"] != "felt":
            continue
        track["patch"] = dict(patch, mods=[], width=.75, params=dict(patch["params"], mode=0))
        with Render(lib, song) as r:
            lib.play(r.p, 1)
            stereo = r.block(round(lib.seconds_at(r.p, 14) * 48000))
            left, right = stereo[::2], stereo[1::2]
            balance = 20 * math.log10(energy(left) / energy(right))
            spread = max(abs(l - r) for l, r in zip(left, right))
            print(f"{name}: L/R {balance:+.3f} dB, peak difference {spread:.5f}")
            assert abs(balance) < .4 and spread > .001


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(load(sys.argv[1], directory))
