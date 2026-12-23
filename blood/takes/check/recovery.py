#!/usr/bin/env python3
"""Terminate isolated virtual recordings and verify the actual Imports WAVs."""

import base64
from contextlib import contextmanager
import json
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time

from punch import Punch, verify_archive


@contextmanager
def session(fault=None):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path = root / "Salt Glass.cadence"
        shutil.copyfile(sys.argv[2], path)
        extra = {}
        if fault:
            library = root / "failure.so"
            subprocess.run(["cc", "-shared", "-fPIC", Path(__file__).with_name("failure.c"),
                            "-ldl", "-o", library], check=True)
            (root/fault).touch()
            extra["LD_PRELOAD"] = str(library)
        desk = Punch(Path(sys.argv[1]).resolve(), root, path, extra)
        try:
            desk.pulse()
            yield desk, root / "library/imports", root
        finally:
            if desk.process.poll() is None:
                desk.close()
            else:
                desk.feed.close()
                desk.channel.close()
            assert path.read_bytes() == Path(sys.argv[2]).read_bytes()


def start(d, punch, seconds=0.128):
    if punch:
        d.comp("open", clip=153)
        d.comp("set", range=[1, 2], lead_in="off", cycle=True)
        d.comp("punch")
    else:
        d.send("take", step="start")
    pulse = d.wait(lambda m: (m.get("take") or {}).get("seconds", 0) >= seconds)
    assert pulse["take"]["phase"] == "recording"
    if punch:
        assert pulse["comp"]["level"] == [0.25, 0.75]
    return pulse["take"]["seconds"]


def only(folder):
    path, = folder.glob("take-*.wav")
    return path


def verify_import(d, root, wav, rate):
    dest = root / "Kept.cadence"
    d.send("save_as", path=str(dest))
    before = json.loads((root / "Salt Glass.cadence").read_bytes())
    after = json.loads(dest.read_bytes())
    assert len(after["tracks"]) == 1+len(before["tracks"])
    assert after["media"][:-1] == before["media"]
    sample = after["media"][-1]["sample"]
    assert sample["sample_rate"] == rate
    assert base64.b64decode(sample["pcm_f32le"]) == wav.read_bytes()[44:]
    d.send("undo")
    undone = root / "Undone.cadence"
    d.send("save_as", path=str(undone))
    assert json.loads(undone.read_bytes())["media"] == before["media"]
    d.send("redo")
    d.send("open", path=str(dest))
    assert only(wav.parent) == wav


def interrupt(punch, mode, seconds):
    with session() as (d, folder, root):
        active = start(d, punch, seconds)
        if mode == "disconnect":
            d.close()
        else:
            if mode == "SIGKILL":
                d.process.kill()
            else:
                d.process.terminate()
            d.process.wait(timeout=5)
        wav = only(folder)
        n = verify_archive(wav)
        assert n >= (seconds-1.08 if mode == "SIGKILL" else active-0.01)*48000
        print("punch" if punch else "ordinary", mode, round(active, 3), "s · recovered", n)
        if mode == "SIGKILL" and seconds > 1:
            reopened = Punch(Path(sys.argv[1]).resolve(), root, root / "Salt Glass.cadence")
            try:
                reopened.pulse()
                reopened.send("import", path=str(wav))
                verify_import(reopened, root, wav, 48000)
            finally:
                reopened.close()


def ordinary(rate):
    with session() as (d, folder, root):
        d.send("device", do="output", rate=rate)
        start(d, False)
        d.send("take", step="stop")
        d.send("take", step="hear")
        d.send("take", step="keep")
        wav = only(folder)
        n = verify_archive(wav, rate)
        verify_import(d, root, wav, rate)
        start(d, False)
        d.send("take", step="discard")
        aside, = set(folder.glob("take-*.wav"))-{wav}
        assert verify_archive(aside, rate) > 0
        print(rate, "Hz · Keep, Undo, Redo, reopen and set aside ·", n, "frames")


def unsafe():
    with session() as (d, folder, root):
        safe = folder.rename(root/"original")
        folder.symlink_to(safe, target_is_directory=True)
        d.send("take", step="start", ok=False)
        assert not list(safe.iterdir())
        folder.unlink()
        safe.rename(folder)
        folder.chmod(0o777)
        d.send("take", step="start", ok=False)
        folder.chmod(0o700)
        start(d, False)
        d.send("take", step="stop")
        wav = only(folder)
        original = wav.read_bytes()
        wav.unlink()
        wav.write_bytes(b"replacement")
        d.send("take", step="keep", ok=False)
        assert wav.read_bytes() == b"replacement"
        d.send("take", step="keep")
        fresh, = set(folder.glob("take-*.wav"))-{wav}
        assert fresh.read_bytes() == original and wav.read_bytes() == b"replacement"
        print("unsafe paths refused · retry recovered the original without overwriting replacement")


def timing():
    with session("late") as (d, folder, root):
        a = struct.pack("<ff", 0.25, -0.75)
        b = struct.pack("<ff", -0.5, 0.125)
        raw = a*9600 + b*240000
        (root/"input.raw").write_bytes(raw)
        start(d, True)
        later = d.wait(lambda m: (m.get("comp") or {}).get("seconds", 0) > 0.3)
        assert later["comp"]["level"] == [0.5, 0.125]
        assert d.comp("stop")["lane_count"] == 3
        d.comp("keep")
        lane = d.command("takes", clip=153)["lanes"][2]
        assert lane["audio"]["offset"] == 0 and 1.1 < lane["visible"][0] < 1.4
        wav = only(folder).read_bytes()[44:]
        assert wav == raw[:len(wav)]
        print("late input moved phrase to beat", lane["visible"][0], "· levels changed independently")
    with session() as (d, folder, root):
        d.comp("open", clip=153)
        d.comp("set", range=[4, 4.5], lead_in="backing", cycle=False)
        d.comp("punch")
        d.wait(lambda m: m["kind"] == "comp" and m.get("lane_count") == 3)
        d.comp("keep")
        lane = d.command("takes", clip=153)["lanes"][2]
        offset = lane["audio"]["offset"]
        duration = 20*math.log(109.5/108)
        assert 1.95 < offset < 2.15 and abs(lane["seconds"]-duration) < 1e-8
        assert lane["visible"] == [4, 4.5]
        assert verify_archive(only(folder)) >= (offset+duration)*48000
        print("backing offset", offset, "s · exact half-beat across tempo ramp", duration)


def faults(punch):
    with session("full") as (d, folder, root):
        start(d, punch)
        wav = only(folder)
        first = verify_archive(wav)
        d.wait(lambda m: (m.get("take") or {}).get("phase") == "review")
        assert verify_archive(wav) == first
        if punch:
            d.send("comp", do="stop", ok=False)
        else:
            d.send("take", step="keep", ok=False)
        (root/"full").unlink()
        if punch:
            assert d.comp("stop")["lane_count"] >= 4
            d.comp("keep")
        else:
            d.send("take", step="keep")
            verify_import(d, root, wav, 48000)
        recovered = verify_archive(only(folder))
        assert recovered >= first+48000
        print("punch" if punch else "ordinary", "ENOSPC · first", first, "retry", recovered)
    with session("interrupted") as (d, folder, root):
        start(d, punch)
        if punch:
            sheet = d.wait(lambda m: m["kind"] == "comp" and m.get("lane_count") == 3)
            assert "Interrupted" in sheet["note"]
            d.comp("keep")
            path = root / "Recovered.cadence"
            d.send("save_as", path=str(path))
            d.send("open", path=str(path))
            lane = d.command("takes", clip=153)["lanes"][-1]
            assert abs(lane["audio"]["offset"]+lane["seconds"]-16384/48000) < 1e-7
        else:
            d.wait(lambda m: (m.get("take") or {}).get("phase") == "review")
            d.send("take", step="keep")
            verify_import(d, root, only(folder), 48000)
        assert verify_archive(only(folder)) == 16384
        print("punch" if punch else "ordinary", "EPIPE · 16384 exact frames and reopen")
    with session("stall") as (d, folder, root):
        start(d, punch)
        d.wait(lambda m: (m.get("take") or {}).get("seconds", 0) >= 16384/48000)
        stopped = time.monotonic()
        if punch:
            d.wait(lambda m: m["kind"] == "comp" and m.get("lane_count") == 3)
        else:
            d.wait(lambda m: (m.get("take") or {}).get("phase") == "review")
        elapsed = time.monotonic()-stopped
        assert 3.8 < elapsed < 5.0 and verify_archive(only(folder)) == 16384
        print("punch" if punch else "ordinary", "stalled for", round(elapsed, 2), "s · auto-stop")


if __name__ == "__main__":
    os.umask(0o077)
    for kind in [False, True]:
        interrupt(kind, "SIGKILL", 0.128)
        interrupt(kind, "SIGKILL", 2.5)
        interrupt(kind, "disconnect", 0.128)
        interrupt(kind, "SIGTERM", 0.128)
        faults(kind)
    for hz in [44100, 48000, 96000]:
        ordinary(hz)
    unsafe()
    timing()
