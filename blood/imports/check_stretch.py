#!/usr/bin/env python3
"""Check spectral output, time pins, selection guards and cleanup in a real studio."""

import base64
import binascii
import math
import struct
import sys
import tempfile
import time
import wave
from pathlib import Path

from check import Studio, mono, run


def wait(s, job, expected="ready"):
    end = time.monotonic() + 25
    percent = 0
    while time.monotonic() < end:
        status = s.command("status")
        state = status["stretch"]
        assert state and job == state["job"] and percent <= state["percent"] <= 100, state
        percent = state["percent"]
        if state["state"] in ("rendering", "cancelling"):
            time.sleep(.015)
            continue
        assert state["state"] == expected, state
        if expected == "ready":
            assert percent == 100 and state["committed"] and "variation" not in status
            assert state["undo"] == status["undo"] and state["undo"]["author"] == state["author"]
            assert state["version"] == s.command("versions")["current"]
            if state["author"] == "agent":
                assert not status["transport"]["playing"]
        else:
            assert not state.get("committed") and "variation" not in status
        return state
    raise TimeoutError(state)


def pitch(s):
    path = s.root / "reed.wav"
    mono(path, 1, 48000)
    s.send("import", path=str(path))
    _, original = s.saved()
    source = original["media"][0]["id"]
    for invalid in ({"restore":True}, {"seconds":1}, {"beats":1,"seconds":1},
                    {"bars":0}, {"semitones":25}, {"mode":"x"}, {"seconds":5},
                    {"beats":2,"anchors":[{"beat":1,"seconds":.001}]}):
        s.command("stretch", ok=False, **invalid)
    job = s.agent("stretch", seconds=1.2, semitones=7)
    assert job["state"] == "rendering"
    state = wait(s, job["job"])
    assert state["seconds"] == 1.2 and state["input_source"] == source
    _, changed = s.saved()
    assert changed["media"][0] == original["media"][0]
    pcm = base64.b64decode(changed["media"][-1]["sample"]["pcm_f32le"])
    frames = list(struct.iter_unpack("<ff",pcm))
    assert len(frames) == 57600
    assert all(l == r for l,r in frames)
    samples = [l for l,r in frames[6000:-6000]]
    target = 220*2**(7/12)
    step = math.tau*target/48000
    def power(cents):
        omega = step*2**(cents/1200)
        return math.hypot(sum(x*math.cos(i*omega) for i,x in enumerate(samples)),
                          sum(x*math.sin(i*omega) for i,x in enumerate(samples)))
    error = max(range(-16,17),key=power)
    assert abs(error) <= 4 and power(error) / len(samples) > .08
    s.send("undo")
    assert s.saved()[1] == original
    s.send("redo")
    assert s.saved()[1] == changed
    job = s.agent("stretch",semitones=-3)
    assert job["input_source"] == source
    wait(s,job["job"])
    _, again = s.saved()
    assert len(again["media"]) == 2
    assert again["tracks"][-1]["clips"][0]["audio"]["original"]["linear_pitch"] == 4
    restore = s.command("stretch",restore=True)
    assert restore["state"] == "ready" and restore["committed"]
    _, restored = s.saved()
    assert restored["media"] == original["media"]
    assert restored["tracks"][-1]["clips"][0]["length"] == original["tracks"][-1]["clips"][0]["length"]
    print(f"Music: 220 Hz → {target:.4f} Hz, error {error} cents; 57,600 frames, mono null exact; immediate edit, undo/redo, redraw from original and Restore")
    s.send("new")


def drums(s):
    s.send("edit",edits=[{"op":"tempo","bpm":120},{"op":"tempo_point","beat":2,"bpm":90,"ramp":True}])
    path = s.root / "drums.wav"
    rate = 44100
    hits = [0,.1,.3,.5,.7,.95]
    samples = [0] * rate
    for t in hits:
        i = round(t*rate)
        samples[i] = 28000
        for j in range(1,2000):
            samples[i+j] = round(math.sin(j*.25)*math.exp(-.0027*j)*11000)
    with wave.open(str(path),"wb") as out:
        out.setparams((1,2,rate,0,"NONE",""))
        out.writeframes(struct.pack(f"<{rate}h",*samples))
    s.send("import",path=str(path))
    job = s.command("stretch",beats=2,anchors=[{"seconds":.3,"beat":1}],mode="drums")
    state = wait(s,job["job"])
    assert state["attacks"] == len(hits)
    _, doc = s.saved()
    pcm = base64.b64decode(doc["media"][-1]["sample"]["pcm_f32le"])
    frames = list(struct.iter_unpack("<ff",pcm))
    assert len(frames) == math.ceil(-4*math.log(.75)*rate)
    peaks = [i for i,(left,right) in enumerate(frames) if left > .7]
    def warp(sec):
        beat = sec/.3 if sec <= .3 else 1+(sec-.3)/.7
        fraction = math.log(1-beat/8)/math.log(.75)
        frame = round(fraction*len(frames))
        assert abs(frame-(-4*math.log(1-beat/8)*rate)) < 1
        return frame
    expected = [warp(t) for t in hits]
    assert peaks == expected, (peaks, expected)
    assert all(frames[i][0] == 28000/32768 for i in peaks)
    print(f"Drums: 120→90 BPM ramp and .3s→beat 1 pin; all {len(peaks)} full-level attacks at expected frames", peaks)
    s.send("new")


def disk(s):
    path = s.root / "tape.wav"
    mono(path,33)
    s.send("import",path=str(path))
    clip = s.command("status")["selection"]["clip"]
    s.send("edit",edits=[{"op":"clip","clip":clip,"length":32*112/60,"audio":{"offset":1,"reverse":True}}])
    saved, original = s.saved()
    cache = set(s.media.iterdir())
    revision = s.generation
    job = s.command("stretch",seconds=88)["job"]
    s.agent("cancel_stretch",job=job,ok=False)
    s.command("cancel_stretch",job=job+1,ok=False)
    assert s.command("cancel_stretch",job=job)["state"] == "cancelling"
    wait(s,job,"cancelled")
    assert s.generation == revision and set(s.media.iterdir()) == cache
    job = s.agent("stretch",seconds=88)["job"]
    s.agent("cancel_stretch",job=job)
    wait(s,job,"cancelled")
    assert s.generation == revision and set(s.media.iterdir()) == cache
    job = s.command("stretch",seconds=88)["job"]
    s.send("select",clip=2)
    wait(s,job,"cancelled")
    assert set(s.media.iterdir()) == cache and s.generation == revision
    s.send("select",clip=clip)
    job = s.command("stretch",seconds=88)["job"]
    s.send("edit",edits=[{"op":"rename","name":"Different"}])
    wait(s,job,"cancelled")
    s.send("undo")
    assert set(s.media.iterdir()) == cache and s.saved()[1] == original
    s.send("select",clip=clip)
    material = original["media"][0]["sample"]["disk"]["id"] + ".wav"
    bound = s.saved()[0]
    sidecar = Path(str(bound)+".media")/material
    before = s.generation
    job = s.command("stretch",seconds=33)["job"]
    with sidecar.open("ab") as changed:
        changed.write(b"\0")
    wait(s,job,"failed")
    assert s.generation == before and set(s.media.iterdir()) == cache
    sidecar.write_bytes((s.media/material).read_bytes())
    job = s.command("stretch",seconds=36,semitones=3)["job"]
    first = wait(s,job)
    assert len(set(s.media.iterdir())-cache) == 1
    first_audio, = set(s.media.iterdir())-cache
    first_pcm = first_audio.read_bytes()
    s.command("undo")
    assert first_audio.read_bytes() == first_pcm and s.saved()[1] == original
    job = s.command("stretch",seconds=36,semitones=-3)["job"]
    second = wait(s,job)
    assert second["version"] != first["version"]
    s.command("restore", version=first["version"])
    assert first_audio.read_bytes() == first_pcm
    assert not s.command("listen", start=0, beats=1)["analysis"]["silent"]
    s.command("restore", version=second["version"])
    _, changed = s.saved()
    linked = changed["media"][-1]["sample"]["disk"]
    assert linked["frames"] == 288000
    raw = (s.media/(linked["id"]+".wav")).read_bytes()[44:]
    assert binascii.crc32(raw) == linked["crc32"]
    assert max(a for a,b in struct.iter_unpack("<ff",raw)) > .1
    s.send("undo")
    assert s.saved()[1] == original
    s.send("redo")
    assert s.saved()[1] == changed and saved.exists()
    print("Disk: 32s reversed trim → 36s / 288,000 frames; stale job, author, selection and revision guards; cancellation cleanup and both rendered branches intact")


def closing(exe):
    with tempfile.TemporaryDirectory() as tmp:
        s = Studio(str(Path(exe).resolve()), Path(tmp))
        try:
            source = s.root / "long.wav"
            mono(source,32)
            s.send("import",path=str(source))
            before = set(s.media.iterdir())
            s.command("stretch",seconds=80)
            assert set(s.media.iterdir()) != before
        finally:
            s.close()
        assert set(s.media.iterdir()) == before
        print("Closing an active disk job removed its temporary file")


if __name__ == "__main__":
    run(sys.argv[1], [pitch, drums, disk])
    closing(sys.argv[1])
