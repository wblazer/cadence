#!/usr/bin/env python3
"""Offline renderer regression checks. No audio device, new score or audio file."""

from array import array
import ctypes as c
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile


CATALOG = Path(__file__).resolve().parents[1] / "catalog"
BANK = json.loads((CATALOG / "production/voices.json").read_text())
PATCHES = {p["name"]: p["patch"] for p in BANK["presets"]}


def load(build, temporary):
    path = Path(temporary) / "voices.so"
    subprocess.run(["cc", "-shared", "-Wl,--whole-archive", Path(build) / "libcadence_renderer.a",
                    "-Wl,--no-whole-archive", "-lm", "-lpthread", "-ldl", "-o", path], check=True)
    lib = c.CDLL(str(path))
    p, n, i, b, u, d = c.c_void_p, c.c_size_t, c.c_int, c.c_uint8, c.c_uint64, c.c_double
    for name, result, args in [
        ("new", p, [n, p, c.c_uint32, i, p, n]), ("free", None, []), ("render", None, [p, n]),
        ("play", None, [i]), ("seek", None, [d]), ("playing", i, []), ("beat", d, []),
        ("note", None, [u, b, c.c_float]), ("expression", None, [u, i, b, b, b, b]),
        ("release_at", u, [d]), ("seconds_at", d, [d]), ("panic", None, []),
        ("isolate", i, [u]), ("failed", i, []),
        ("reductions", n, [p, n]),
    ]:
        function = getattr(lib, "cadence_renderer_" + name)
        function.argtypes = [p, *args]
        function.restype = result
        setattr(lib, name, function)
    return lib


class Render:
    def __init__(self, lib, song, sr=48000, offline=False):
        self.lib = lib
        raw = json.dumps(song, separators=(",", ":")).encode()
        error = c.create_string_buffer(512)
        self.p = lib.new(raw, len(raw), None, sr, offline, error, len(error))
        assert self.p, error.value

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.lib.free(self.p)

    def block(self, n, size=256):
        out = array("f", [0.0]) * (2*n)
        ptr = out.buffer_info()[0]
        for i in range(0, n, size):
            self.lib.render(self.p, ptr + i*8, min(size, n-i))
        assert not self.lib.failed(self.p)
        assert all(math.isfinite(x) and abs(x) < 1.0 for x in out)
        return out


def solo(patch):
    return {"length": 8, "tracks": [{"id": 1, "gain": 1, "reverb": 0, "patch": patch, "clips": []}]}


def energy(samples):
    return math.sqrt(sum(x*x for x in samples) / len(samples))


def frequency(samples, rate):
    mono = samples[::2]
    at = [i - a/(b-a) for i, (a, b) in enumerate(zip(mono, mono[1:])) if a <= 0 < b]
    assert len(at) >= 4
    return (len(at)-1) * rate / (at[-1]-at[0])


def strike(lib, patch, key, velocity, sr=48000, size=256):
    with Render(lib, solo(patch), sr) as r:
        lib.note(r.p, 1, key, velocity)
        return r.block(round(sr * 0.38), size)


def check_presets(lib):
    prints = set()
    for preset in BANK["presets"]:
        patch = preset["patch"]
        key = 36 if preset["category"] == "Bass" else 60
        soft = strike(lib, patch, key, 0.35)
        hard = strike(lib, patch, key, 0.95)
        assert hard == strike(lib, patch, key, 0.95, size=113)
        assert 0.001 < energy(soft) < 0.92 * energy(hard), preset["name"]
        assert max(map(abs, hard)) < 0.85, preset["name"]
        prints.add(hard.tobytes())
    assert len(prints) == len(PATCHES)
    for device in BANK["devices"]:
        for rate in (8000, 48000, 192000):
            for key, field in [(0, "min"), (127, "max")]:
                settings = {p["key"]: p[field] for p in device["params"]}
                patch = {"instrument": device["kind"], "params": settings, "resonance": 1,
                         "motion": 1, "width": 1, "fm": 1, "tone": 1}
                strike(lib, patch, key, 1.0, rate)
    print(len(prints), "presets: response, split blocks and device limits OK")


def check_glide(lib):
    sub = PATCHES["Foundation Sub"]
    patch = {**sub, "params": {**sub["params"], "glide_ms": 200}}
    for rate in (8000, 44100, 48000, 192000):
        with Render(lib, solo(patch), rate) as r:
            lib.note(r.p, 1, 45, 0.8)
            x = r.block(rate // 3)
            assert abs(frequency(x[-rate//3:], rate) - 110) < 0.1
            lib.note(r.p, 1, 57, 0.8)
            up = r.block(rate // 5)
            assert abs(up[0] - x[-2]) < 0.05
            mid = frequency(up[len(up)//3:2*len(up)//3], rate)
            assert 145 < mid < 166, mid
            assert abs(frequency(r.block(rate // 6), rate) - 220) < 0.1
            lib.note(r.p, 1, 57, 0)
            r.block(rate // 5)
            assert abs(frequency(r.block(rate // 6), rate) - 110) < 0.1
            lib.expression(r.p, 1, 4096, 0, 127, 64, 0)
            r.block(rate // 25)
            assert abs(frequency(r.block(rate // 5), rate) - 110*2**(1/12)) < 0.1
            lib.expression(r.p, 1, 0, 0, 0, 64, 0)
            muted = r.block(rate // 6)
            assert energy(muted[-rate//25:]) < 1e-5
            lib.expression(r.p, 1, 0, 0, 127, 64, 0)
            r.block(rate // 20)
            lib.note(r.p, 1, 45, 0)
            tail = r.block(rate // 2)
            assert energy(tail[:rate//50]) > 0.01 and max(map(abs, tail[-1024:])) < 1e-5
    print("110 Hz sub: overlap glide, held-key return, bend and release OK")


def check_timing(lib):
    song = json.loads((CATALOG / "assets/apricot-radio.cadence").read_text())
    song["looping"] = False
    for track in song["tracks"]:
        if track["id"] in (719, 950, 2065):
            track["patch"] = PATCHES[{719: "Basement 808", 950: "Golden Tines", 2065: "Polar Bloom"}[track["id"]]]
    limited = {**song, "inserts": [{"kind": "soft_clip"}, {"kind": "peak_limit"}]}
    for rate in (8000, 48000):
        with Render(lib, song, rate, True) as dry, Render(lib, limited, rate, True) as wet:
            end = 3.25
            assert lib.release_at(dry.p, end) == lib.release_at(wet.p, end)
            n = round(lib.seconds_at(dry.p, end)*rate)
            for r in (dry, wet):
                lib.play(r.p, 1)
                r.block(n)
                assert lib.playing(r.p)
            assert abs(lib.beat(dry.p) - lib.beat(wet.p)) < 1e-9
            for r in (dry, wet):
                lib.play(r.p, 1)
                r.block(1)
                assert not lib.playing(r.p) and lib.beat(r.p) == end
        with Render(lib, limited, rate, False) as live, Render(lib, limited, rate, True) as export:
            for r in (live, export):
                lib.seek(r.p, 11.0)
                lib.play(r.p, 1)
            assert live.block(rate, 179) == export.block(rate)
            before = lib.beat(live.p)
            lib.play(live.p, 0)
            assert lib.beat(live.p) == before
            lib.play(live.p, 1)
            live.block(rate // 10)
            assert lib.beat(live.p) > before
            lib.panic(live.p)
        silent = {**solo(PATCHES["Foundation Sub"]), "bpm": 60, "length": 4, "inserts": limited["inserts"]}
        for offline in (False, True):
            with Render(lib, silent, rate, offline) as r:
                lib.play(r.p, 1)
                assert not any(r.block(4*rate))
                assert lib.playing(r.p) and lib.beat(r.p) == 4
                r.block(1)
                assert not lib.playing(r.p) and lib.beat(r.p) == 4
    print("Apricot Radio: lookahead play, seek, export, release and silent stop boundaries OK")


def check_taps(lib):
    song = solo(PATCHES["Foundation Sub"])
    active = {"kind": "bus_comp", "params": {"threshold_db": -42, "ratio": 5, "attack_ms": 0.1}}
    song["tracks"][0]["inserts"] = [
        active, {**active, "bypass": True}, {**active, "mix": 0}, {"kind": "precision_eq"},
        {"kind": "dynamic_eq", "params": {"listen": 1, "freq_hz": 110}},
    ]
    song["inserts"] = [{"kind": "dynamic_eq", "params": {"mode": 2, "threshold_db": -48, "freq_hz": 110}}]
    limited = {**song, "inserts": [*song["inserts"], {"kind": "peak_limit"}]}
    values = (c.c_float * 7)()

    def take(r, expected):
        assert lib.reductions(r.p, values, len(values)) == expected
        return values[:expected]

    with Render(lib, limited) as live, Render(lib, limited, offline=True) as dry:
        assert lib.isolate(dry.p, 1)
        assert lib.reductions(live.p, None, 0) == lib.reductions(dry.p, None, 0) == 0

    with Render(lib, song, offline=True) as plain, Render(lib, limited, offline=True) as block, \
            Render(lib, limited, offline=True) as sample:
        for r, count in [(plain, 6), (block, 7), (sample, 7)]:
            assert lib.reductions(r.p, None, 0) == count
            lib.note(r.p, 1, 45, 1)
            r.block(73)
            assert lib.reductions(r.p, None, 0) == count
        for n in (1, 7, 159, 512, 1024):
            block.block(n, 31)
            plain.block(n, 127)
            expected = take(block, 7)
            assert expected[:6] == take(plain, 6)
            assert expected[1:5] == [-1.0]*4 and expected[6] == 1.0
            assert take(block, 7) == [-1.0]*7
            readings = []
            for _ in range(n):
                sample.block(1)
                readings.append(take(sample, 7))
            assert expected == [min(row) for row in zip(*readings)]
        assert 0 < expected[0] < 1 and 0 < expected[5] < 1, expected
        block.block(128)
        assert lib.reductions(block.p, values, 1) == 7 and 0 < values[0] < 1
        assert take(block, 7) == [-1.0]*7
    print("Insert reductions: packed order, sentinel, pre-roll, alignment, all-sample minima and clear OK")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        library = load(sys.argv[1], directory)
        check_presets(library)
        check_glide(library)
        check_timing(library)
        check_taps(library)
