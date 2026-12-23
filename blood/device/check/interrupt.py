#!/usr/bin/env python3
"""Check ALSA playback recovery against a running studio using private file output."""
from array import array
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "studio/check"))
from control import Feed


def check(desk, root):
    stream = root / "stream.raw"
    desk.pulse()
    desk.send("play")
    desk.wait(lambda m: m["kind"] == "pulse" and m["beat"] > 0.15)
    for name, xruns in [("wait-underrun", 1), ("interrupt", 1), ("underrun", 2),
                        ("disconnect", None), ("prepare-failure", None)]:
        fault = root / name
        fault.touch()
        desk.wait(lambda m: m["kind"] == "pulse" and not fault.exists())
        pulse = desk.pulse()
        if xruns is None:
            assert pulse["output"] == "unavailable" and pulse["problem"] == "Audio output disconnected", pulse
            desk.send("device", do="retry")
            pulse = desk.pulse()
        else:
            assert pulse["xruns"] == xruns, pulse
        assert pulse["output"] == "streaming" and not pulse["problem"], pulse
        start = stream.stat().st_size
        after = desk.wait(lambda m: m["kind"] == "pulse" and m["beat"] > pulse["beat"] + 0.35)
        assert after["output"] == "streaming" and after["playing"], after
        samples = array("f", stream.read_bytes()[start + 32768:])
        assert samples and max(map(abs, samples)) > 0.001, name
        print(name, "reopened" if xruns is None else "recovered", len(samples) // 2, "stereo frames, peak", max(map(abs, samples)))


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    library = root / "interrupt.so"
    subprocess.run(["cc", "-Wall", "-Wextra", "-shared", "-fPIC", Path(__file__).with_suffix(".c"),
                    "-ldl", "-o", library], check=True)
    os.environ["LD_PRELOAD"] = str(library)
    studio = Feed(Path(sys.argv[1]).resolve(), root, Path(sys.argv[2]).resolve())
    try:
        check(studio, root)
    finally:
        studio.close()
