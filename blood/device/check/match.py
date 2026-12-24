#!/usr/bin/env python3
from array import array
import os
from pathlib import Path
import shutil
import sys
import tempfile
import time
import wave

sys.dont_write_bytecode = True
blood = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(blood / "studio/check"))
from control import Feed


def render(desk, path, state):
    desk.send("export", format="wav", sample_rate=48000, path=str(path),
              range="custom", start=state["start"], end=state["end"], tail="exact")
    with wave.open(str(path)) as f:
        assert (f.getnframes(), f.getnchannels(), f.getsampwidth()) == (240000, 2, 3)
        raw = f.readframes(240000)
        return array("f", (int.from_bytes(raw[i:i+3], "little", signed=True) / 8388608
                           for i in range(0, len(raw), 3)))


def scan(desk, step):
    state = desk.send("match", step=step)["data"]
    deadline = time.monotonic() + 30
    while state["pending"]:
        assert time.monotonic() < deadline
        time.sleep(.1)
        state = desk.send("match", step="poll", job=state["job"])["data"]
    assert state["pinned"] and not state["playing"]
    return state


def check(desk, root):
    raw = root / "stream.raw"
    assert desk.pulse()["output"] == "streaming"
    desk.send("seek", beat=4)
    desk.wait(lambda m: m["kind"] == "pulse" and abs(m["beat"] - 4) < .001)
    pin = scan(desk, "pin")
    a = render(desk, root / "before.wav", pin)
    desk.send("seek", beat=8)
    track = desk.command("project")["tracks"][0]["id"]
    desk.send("edit", label="Test balance", edits=[dict(op="track", track=track, pan=.72),
                                                     dict(op="master", gain=.4)])
    state = scan(desk, "prepare")
    assert state["ready"] and state["start"] == pin["start"] and state["end"] == pin["end"]
    assert max(state["a_trim_db"], state["b_trim_db"]) == 0
    b = render(desk, root / "after.wav", state)
    rev = desk.generation
    print("Prepared", state)
    assert not any(raw.read_bytes())
    desk.send("match", step="play", side="a")
    time.sleep(1.15)
    desk.send("match", step="switch", side="b")
    time.sleep(1.35)
    for i in range(16):
        desk.send("match", step="switch", side="ab"[i % 2])
    desk.send("match", step="switch", side="a")
    desk.wait(lambda m: m["kind"] == "pulse" and not m["match"]["playing"])
    time.sleep(.12)
    out = array("f", raw.read_bytes())
    first = next(i//2 for i, x in enumerate(out) if x)
    start = first//256*256
    assert start and len(out)//2 > start + 241000
    out = out[2*start:]
    assert not any(out[:2]) and not any(out[2*239999:])
    for side, source, begin, end in [("a", a, 0, 36000), ("b", b, 72000, 108000),
                                     ("a", a, 180000, 240000)]:
        scale = 10 ** (state[side+"_trim_db"] / 20)
        err = max(abs(out[i] - source[i]*scale*min(1, (i//2)/240, (239999-i//2)/240))
                  for i in range(2*begin, 2*end))
        print(side, begin, end, "max error", err)
        assert err < 2e-6
    assert desk.generation == rev and not desk.pulse()["playing"]
    desk.send("match", step="switch", side="b", ok=False)
    for op in ("stop", "dismiss", "seek", "play", "clear"):
        pulse = desk.pulse()
        assert not pulse["playing"]
        print("Cancellation", op)
        boundary = raw.stat().st_size
        desk.send("match", step="play", side="b")
        time.sleep(.08)
        if op == "seek":
            desk.send("seek", beat=3)
        elif op == "play":
            desk.send("play")
            desk.send("stop")
        else:
            desk.send("match", step=op)
        p = desk.pulse()
        assert not p["match"]["playing"], op
        assert p["match"]["pinned"] == (op != "clear")
        if op in ("stop", "dismiss"):
            time.sleep(.12)
            out = array("f", raw.read_bytes()[boundary:])
            off = next(i//2 for i, x in enumerate(out) if x)//256*256
            scale = 10 ** (state["b_trim_db"] / 20)
            err = max(abs(out[off*2+i] - b[i]*scale*min(1, (i//2)/240)) for i in range(4096))
            assert err < 2e-6 and not any(out[-4096:])
            print("B restart max error", err, "then silence")
    print("Match switched on one cursor; terminal silence, stop, dismiss, seek, play and clear passed")


with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    song = root / "apricot-radio.cadence"
    shutil.copy(blood / "catalog/assets" / song.name, song)
    os.environ["CADENCE_CATALOG"] = str(blood / "catalog/assets")
    studio = Feed(Path(sys.argv[1]).resolve(), root, song)
    studio.channel.settimeout(90)
    try:
        check(studio, root)
    finally:
        studio.close()
