#!/usr/bin/env python3
"""Exercise live handoff, trajectories and reset boundaries on factory sessions."""

from copy import deepcopy
import ctypes as c
import json
import sys
import tempfile

from check_voices import CATALOG, PATCHES, Render, energy, load
from check_trim import session


def factory(name):
    return json.loads((CATALOG / "assets" / f"{name}.cadence").read_text())


def swap(lib, old, new, expected=1):
    lib.plan(old.p, new.p)
    cursor = lib.beat(old.p)
    assert lib.apply(old.p, new.p) == expected
    assert lib.beat(new.p) == cursor
    assert lib.playing(new.p) == lib.playing(old.p)


def seamless(lib, song, frames, rate=48000):
    with Render(lib, song, rate) as ref:
        lib.play(ref.p, 1)
        ref.block(frames)
        project = deepcopy(song)
        project["name"] = "Preview"
        with Render(lib, project, rate) as after:
            with Render(lib, song, rate) as before:
                lib.play(before.p, 1)
                before.block(frames, 127)
                swap(lib, before, after)
            assert ref.block(12289) == after.block(12289, 97)
            assert lib.beat(ref.p) == lib.beat(after.p)
            assert lib.playing(ref.p) == lib.playing(after.p)


def check_performances(lib):
    for entry in json.loads((CATALOG / "assets/songs.json").read_text()):
        song = factory(entry["file"][:-8])
        seamless(lib, song, 17319)
        song["inserts"] = [{"kind": k, "mix": 1} for k in
                           ("stereo_field", "relay", "atrium", "bus_comp", "soft_clip", "peak_limit")]
        song["inserts"][1]["mix_curve"] = [{"beat": 0, "value": .1}, {"beat": 4, "value": .45}]
        seamless(lib, song, 53387)
    song = factory("apricot-radio")
    tracks = song["tracks"]
    presets = ["Polar Bloom", "Foundation Sub", "Felt Room"]
    for name, i in zip(presets, [0, 3, 4]):
        tracks[i]["patch"] = PATCHES[name]
    tracks[2]["patch"] = {"instrument": "alloy"}
    tracks[4]["patch"] = dict(tracks[4]["patch"], fx_graph=json.loads(
        (CATALOG / "assets/fx_graphs.json").read_text())[0]["graph"])
    tracks[3]["routing"] = {"duck": {"source": tracks[2]["id"], "pre": True}}
    tracks[3]["inserts"] = [{"kind": "dynamic_eq", "params": {"external": 1}}]
    tracks[4]["inserts"] = [{"kind": k, "mix": .5} for k in ("silk", "oxide", "reverb")]
    song["inserts"] = [{"kind": "peak_limit", "mix": 1}]
    song.update(looping=True, loop_end=1)
    for rate in [8000, 44100, 48000, 96000, 192000]:
        seamless(lib, song, int(rate * .51) + 1, rate)
    song.update(looping=False)
    tracks[4]["print_latency"] = .01
    seamless(lib, song, 31719)
    print("Factory scores, automation, HQ pair, Grid, ducking, printed latency, loops and 8–192 kHz exact")


def check_controls(lib):
    song = session()
    cut = deepcopy(song)
    cut["tracks"][0]["trim_db"] = -6
    for doc in (song, cut):
        doc["tracks"] = doc["tracks"][:1]
        doc["tracks"][0].update(reverb=0, delay=0, routing={}, inserts=[])
        doc["tracks"][0]["automation"] = [q for q in doc["tracks"][0]["automation"] if q["param"] == "gain"]
    with Render(lib, song) as a, Render(lib, cut) as b, Render(lib, cut) as ref, Render(lib, song) as dry:
        for r in (a, ref, dry):
            lib.play(r.p, 1)
            r.block(21391)
        swap(lib, a, b)
        x, y, z = b.block(12000), ref.block(12000), dry.block(12000)
        assert abs(x[0]-z[0]) < .001 and energy(y) < energy(z)*.65
        assert max(abs(a-b) for a, b in zip(x[-1600:], y[-1600:])) < 2e-6
        print(f"Moving gain lane trim: RMS {energy(z[-1600:]):.6f} -> {energy(x[-1600:]):.6f}, settled to reference")
    song = factory("moth-atlas")
    song["tracks"][1]["patch"] = PATCHES["Polar Bloom"]
    edit = deepcopy(song)
    edit["tracks"][1]["patch"].update(tone=.17)
    with Render(lib, song) as a, Render(lib, edit) as b, Render(lib, song) as dry:
        for r in (a, dry):
            lib.play(r.p, 1)
            r.block(23987)
        swap(lib, a, b)
        x, y = b.block(4000), dry.block(4000)
        assert x[:8] == y[:8] and x[-200:] != y[-200:]
    print("Arc tone change applied on the sustained note, not its next attack")


def check_resets(lib):
    song = factory("moth-atlas")
    for change in ("tempo", "limiter", "note", "clip", "source", "external", "order"):
        edit = deepcopy(song)
        t = edit["tracks"][1]
        if change == "tempo":
            edit["bpm"] += 7
        elif change == "limiter":
            edit["inserts"] = [{"kind": "peak_limit"}]
        elif change == "note":
            t["clips"][0]["notes"].pop(0)
        elif change == "clip":
            t["clips"][0]["start"] += 4
        elif change == "source":
            t["patch"] = PATCHES["Polar Bloom"]
        elif change == "external":
            t["plugins"] = [{"kind": "instrument", "id": "not-registered"}]
        else:
            edit["tracks"].reverse()
        with Render(lib, song) as a, Render(lib, edit) as b, Render(lib, edit) as fresh:
            lib.play(a.p, 1)
            a.block(7200)
            lib.seek(fresh.p, lib.beat(a.p))
            lib.play(fresh.p, 1)
            swap(lib, a, b, 0)
            assert b.block(24000)[-1024:] == fresh.block(24000)[-1024:], change
    print("Reordered tracks, new clock/limiter, removed note, moved clip, source and external slot reset to fresh seek")
    song.update(length=8, loop_end=8, inserts=[{"kind": "peak_limit"}])
    song["tracks"] = []
    for n in (287900, 288001):
        seamless(lib, song, n)
    song = factory("moth-atlas")
    t = song["tracks"][1]
    hit = t["clips"][0]["notes"][0]
    with Render(lib, song) as a, Render(lib, song) as b, Render(lib, song) as ref:
        for r in (a, ref):
            lib.note(r.p, t["id"], hit["pitch"], hit["velocity"])
            assert energy(r.block(4811)) > .001
        swap(lib, a, b)
        assert not lib.playing(b.p) and b.block(3501) == ref.block(3501)
        lib.note(b.p, t["id"], hit["pitch"], 0)
        lib.panic(b.p)
        assert not any(b.block(4800)[-2048:])
        lib.seek(b.p, 0)
        assert not any(b.block(512))
    print("Idle live input retained, key-up and panic silent; quiet endings match")


def check_activation(lib):
    song = factory("moth-atlas")
    t = song["tracks"][1]
    t.update(delay=0, reverb=0, automation=[], inserts=[])
    song.update(tracks=[t], inserts=[])
    muted = deepcopy(song)
    muted["tracks"][0]["muted"] = True
    rack = dict(song, inserts=[{"kind": "relay", "mix": .3}])
    with Render(lib, song) as a, Render(lib, muted) as b, Render(lib, song) as c, Render(lib, rack) as d:
        lib.play(a.p, 1)
        assert energy(a.block(7600)) > .001
        swap(lib, a, b)
        residual = b.block(4000)[-1024:]
        assert 0 < energy(residual) < .0001
        assert energy(b.block(4000)[-1024:]) < 1e-6
        swap(lib, b, c)
        assert energy(c.block(4000)[-1024:]) > .001
        swap(lib, c, d, 2)
        assert energy(d.block(4000)[-1024:]) > .001
    print("Mute silenced the part; unmute resumed the held note; zero-latency rack change kept the voice")


def check(lib):
    for op in ("plan", "apply"):
        f = getattr(lib, "cadence_renderer_" + op + "_edit")
        f.argtypes = [c.c_void_p, c.c_void_p]
        f.restype = c.c_int
        setattr(lib, op, f)
    check_performances(lib)
    check_controls(lib)
    check_resets(lib)
    check_activation(lib)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(load(sys.argv[1], directory))
