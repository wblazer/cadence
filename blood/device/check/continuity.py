#!/usr/bin/env python3
"""Compare the private ALSA file stream with and without live editor/MCP edits."""

from array import array
import hashlib
import json
import math
import os
from pathlib import Path
import sys
import tempfile
import time

sys.dont_write_bytecode = True
BLOOD = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(BLOOD / "studio/check"))
from control import Feed
from production import Client


def performance(tail):
    song = json.loads((BLOOD / "catalog/assets/apricot-radio.cadence").read_text())
    if tail:
        kick, silent = song["tracks"][2], song["tracks"][-1]
        assert kick["id"] == 280 and silent["id"] == 2391
        clip = kick["clips"][0]
        clip["notes"] = [clip["notes"][0]]
        kick.update(clips=[clip], delay=0, reverb=0)
        song.update(tracks=[kick, silent])
    return song


def capture(exe, root, tail, edit):
    path = root / "song.cadence"
    path.write_text(json.dumps(performance(tail)))
    desk = Feed(exe, root, path)
    client = None
    try:
        assert desk.pulse()["sample_rate"] == 48000
        setup = [dict(op="inserts", effects=[
            dict(kind="bus_comp", params=dict(threshold_db=-27)),
            dict(kind="relay", mix=.33, params=dict(feedback=.53)),
            dict(kind="atrium", mix=.82, params=dict(decay_s=4)),
            dict(kind="soft_clip"), dict(kind="peak_limit")])]
        desk.send("edit", edits=setup, label="Monitor the returns")
        desk.pulse()
        client = Client(exe, root)
        original = client.call("project")
        rev = original["revision"]
        desk.send("play")
        first = desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > .58)
        if edit:
            changes = [dict(op="track", track=2391, gain=.43, pan=-.2),
                       dict(op="patch", track=2391, patch=dict(tone=.34))]
            result = client.call("edit", edits=changes, if_revision=rev, label="Set the later entry")
            assert result["revision"] == rev + 1 and result["data"]["committed"]
            desk.wait(lambda m: m["kind"] == "snapshot" and m["generation"] == rev + 1)
            client.call("edit", False, edits=changes, label="Stale", if_revision=rev)
            desk.send("undo")
            assert client.call("project")["data"] == original["data"]
            for i in range(12):
                desk.send("preview", edits=[dict(op="track", track=2391, pan=-.5 + .08*i)])
            desk.send("preview_end")
            assert client.call("project")["data"] == original["data"]
        after = desk.wait(lambda m: m["kind"] == "pulse" and m["beat"] > 5.5)
        assert after["playing"] and after["xruns"] == first["xruns"]
        desk.send("stop")
        desk.pulse()
        time.sleep(.08)
    finally:
        if client:
            client.close()
        desk.close()
    pcm = array("f")
    pcm.frombytes((root / "stream.raw").read_bytes())
    assert not any(pcm[-2048:])
    start = next(i for i, x in enumerate(pcm) if abs(x) > 1e-7) // 2
    cut = pcm[2*start:2*(start+120000)]
    assert len(cut) == 240000 and all(math.isfinite(v) for v in cut)
    return cut


def check(exe, baseline):
    for tail in (False, True):
        with tempfile.TemporaryDirectory() as directory:
            ref = capture(exe, Path(directory), tail, False)
        with tempfile.TemporaryDirectory() as directory:
            actual = capture(exe, Path(directory), tail, True)
        bad = sum(a != b for a, b in zip(actual, ref))
        def level(samples):
            window = samples[2*72000:2*96000]
            return 10 * math.log10(max(sum(x*x for x in window) / len(window), 1e-30))
        print(f"{'Isolated tail' if tail else 'Apricot Radio'} 120000 frames: {bad} changed samples, "
              f"1.5–2 s RMS {level(actual):.3f} vs {level(ref):.3f} dBFS, "
              f"reference {hashlib.sha256(ref).hexdigest()}", flush=True)
        assert level(ref) > -110 and (bad > 0 if baseline else bad == 0)


if __name__ == "__main__":
    os.umask(0o077)
    os.environ["CADENCE_CATALOG"] = str(BLOOD / "catalog/assets")
    check(Path(sys.argv[1]).resolve(), "--baseline" in sys.argv)
