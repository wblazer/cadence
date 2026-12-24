#!/usr/bin/env python3
"""Compare two renderer builds on the same factory performances: BEFORE AFTER."""

from copy import deepcopy
import hashlib
import itertools
import json
import sys
import tempfile

from check_voices import CATALOG, PATCHES, Render, load


def compare(before, after):
    song = json.loads((CATALOG / "assets/moth-atlas.cadence").read_text())
    track = song["tracks"][1]
    song.update(tracks=[track], inserts=[{"kind": "peak_limit"}])
    track.update(automation=[], reverb=0, delay=0, inserts=[])
    digest = hashlib.sha256()
    total = 0

    def check(patch, rate):
        nonlocal total
        track["patch"] = patch
        with Render(before, song, rate) as a, Render(after, song, rate) as b:
            for beat in (0, 2.25):
                for r in (a, b):
                    r.lib.seek(r.p, beat)
                    r.lib.play(r.p, 1)
                original = a.block(9301)
                updated = b.block(9301, 97)
                assert original.tobytes() == updated.tobytes(), (beat, rate, patch)
                assert before.beat(a.p) == after.beat(b.p)
                assert before.playing(a.p) == after.playing(b.p) == 1
                digest.update(updated)
                total += len(updated) // 2

    for patch in PATCHES.values():
        if patch["instrument"] == "arc":
            for rate in (8000, 44100, 48000, 96000, 192000):
                check(patch, rate)
    waves = ("sine", "triangle", "saw", "pulse", "noise")
    patch = deepcopy(PATCHES["Polar Bloom"])
    for pairs, a, b in itertools.product(range(4), waves, waves):
        patch["params"]["pairs"] = pairs
        patch.update(wave_a=a, wave_b=b, fm=.51 if pairs != 1 else 0)
        check(patch, 48000)
    print(f"Arc presets, rates, wave pairs, stack sizes, seeks and split blocks: {total} stereo frames exact",
          digest.hexdigest())


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as left, tempfile.TemporaryDirectory() as right:
        compare(load(sys.argv[1], left), load(sys.argv[2], right))
