#!/usr/bin/env python3
"""Silent single-hit and existing-performance tests. Pass the renderer build directory."""

from array import array
import base64
import ctypes as c
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[3]
CATALOG = ROOT / "blood/catalog"
BANK = json.loads((CATALOG / "production/drums.json").read_text())


def library(build, temp):
    so = Path(temp) / "renderer.so"
    subprocess.run(["cc", "-shared", "-Wl,--whole-archive",
                    Path(build) / "libcadence_renderer.a", "-Wl,--no-whole-archive",
                    "-lm", "-lpthread", "-ldl", "-o", so], check=True)
    lib = c.CDLL(str(so))
    ptr, text, size = c.c_void_p, c.c_char_p, c.c_size_t
    lib.cadence_renderer_new.argtypes = [text, size, text, c.c_uint32, c.c_int, text, size]
    lib.cadence_renderer_new.restype = ptr
    lib.cadence_renderer_last.argtypes = [ptr, ptr, ptr, size]
    lib.cadence_renderer_last.restype = c.c_float
    for name, args in [("note", [c.c_uint64, c.c_uint8, c.c_float]), ("play", [c.c_int]),
                       ("render", [ptr, size]), ("free", [])]:
        fn = getattr(lib, "cadence_renderer_" + name)
        fn.argtypes = [ptr] + args
        fn.restype = None
    return lib


class Renderer:
    def __init__(self, lib, project, rate):
        self.lib = lib
        data = json.dumps(project, separators=(",", ":")).encode()
        error = c.create_string_buffer(512)
        self.r = lib.cadence_renderer_new(data, len(data), None, rate, 1, error, len(error))
        assert self.r, error.value

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.lib.cadence_renderer_free(self.r)

    def note(self, key, velocity):
        self.lib.cadence_renderer_note(self.r, 1, key, velocity)

    def track_peak(self):
        pair = (c.c_float * 2)()
        self.lib.cadence_renderer_last(self.r, pair, None, 1)
        return max(map(abs, pair))

    def render(self, frames, block=256):
        result = array("f", [0]) * (frames * 2)
        start = result.buffer_info()[0]
        for i in range(0, frames, block):
            self.lib.cadence_renderer_render(self.r, start + i * 8, min(block, frames - i))
        return result


def solo(patch):
    return {"version": 1, "bpm": 120, "length": 16, "master": 1,
            "tracks": [{"id": 1, "patch": patch, "gain": 1, "pan": 0,
                        "reverb": 0, "delay": 0, "clips": []}]}


def hit(lib, patch, key, velocity=1.0, rate=48000, seconds=0.32):
    with Renderer(lib, solo(patch), rate) as r:
        r.note(key, velocity)
        return r.render(round(rate * seconds))


def power(x):
    return sum(v * v for v in x) / max(len(x), 1)


def kit_checks(lib):
    patch = {"instrument": "alloy"}
    for rate in [8000, 44100, 48000, 96000, 192000]:
        for key in [35, 36, 37, 38, 39, 40, 41, 42, 44, 46, 49, 51, 54, 56, 63, 70, 75, 81]:
            x = hit(lib, patch, key, rate=rate, seconds=0.12)
            assert 1e-6 < power(x) < 0.8 and max(map(abs, x)) < 1, (key, rate)
    for key in [36, 38, 39, 42, 46, 51]:
        energies = [power(hit(lib, patch, key, v)) for v in [0.25, 0.6, 1.0]]
        assert energies[0] * 2 < energies[1] < energies[2] * 0.6, (key, energies)
    assert not any(hit(lib, {**patch, "params": {"kick_db": -60}}, 36))
    for hz in [42, 72]:
        test = {**patch, "motion": 0, "params": {"kick_hz": hz, "kick_ms": 1600, "room": 0, "knock": 0}}
        tail = hit(lib, test, 36, seconds=0.6)[9600::2]
        crossings = sum(x < 0 <= y for x, y in zip(tail, tail[1:]))
        assert abs(crossings - hz * 0.5) <= 1
    short = hit(lib, {**patch, "params": {"kick_ms": 220}}, 36)
    long = hit(lib, {**patch, "params": {"kick_ms": 1250}}, 36)
    assert power(long[-9600:]) > 100 * power(short[-9600:])
    clap = hit(lib, {**patch, "motion": 0, "params": {
        "tail": 0.35, "snare_ms": 85, "room": 0, "clap_ms": 60,
    }}, 39)
    assert power(clap[5760:6720]) > 0.001
    for a, b in [(69, 70), (70, 82), (51, 53), (49, 52)]:
        x = hit(lib, patch, a, 0.8)
        y = hit(lib, patch, b, 0.8)
        assert power([v - w for v, w in zip(x, y)]) > 0.1 * power(x)
    with Renderer(lib, solo(patch), 48000) as r:
        r.note(46, 1)
        r.render(4800)
        assert r.track_peak() > 1e-4
        r.note(44, 1e-7)
        r.render(200)
        assert r.track_peak() < 1e-6
    print("Alloy: rates, articulations, dynamics, mute, pedal choke")


def chop_checks(lib):
    pcm = array("f", [0]) * 9600
    pcm[1200] = pcm[1201] = 1
    sample = {"name": "Impulse", "sample_rate": 48000,
              "pcm_f32le": base64.b64encode(pcm).decode()}
    patch = {"instrument": "chop", "tone": 1, "sample": sample}
    params = {"map": 1, "root": 36, "slices": 2}
    sliced = {**patch, "params": params}
    for key in [35, 37, 38]:
        assert not any(hit(lib, sliced, key))
    for reverse, frame in [(0, 600), (1, 1799)]:
        x = hit(lib, {**patch, "params": {**params, "reverse": reverse}}, 36)
        peak = max(range(len(x)), key=lambda i: abs(x[i])) // 2
        assert frame <= peak < frame + 8, (reverse, peak)
    layered = {**patch, "params": {**params, "map": 2}}
    assert any(hit(lib, layered, 36, 0.4)) and not any(hit(lib, layered, 36, 0.9))
    cuts = {**params, "cut_1": 64, "cut_2": 10, "cut_3": 10, "cut_4": 100}
    marked = {**patch, "params": cuts}
    assert not any(hit(lib, marked, 36))
    assert not any(hit(lib, marked, 38))
    x = hit(lib, marked, 37)
    assert 120 <= max(range(len(x)), key=lambda i: abs(x[i])) // 2 < 128
    marked["params"] = {**cuts, "map": 2}
    assert not any(hit(lib, marked, 60, 0.2)) and any(hit(lib, marked, 60, 0.5))
    assert not any(hit(lib, {"instrument": "chop"}, 60))
    for shot in [0, 1]:
        gated = {**patch, "release": 0.008, "params": {"shot": shot}}
        with Renderer(lib, solo(gated), 48000) as r:
            r.note(60, 1)
            r.render(50)
            r.note(60, 0)
            assert any(r.render(800)) == bool(shot)
    print("Chop: boundaries, reverse, velocity layers, unlinked silence")


def performances(lib):
    project = json.loads((CATALOG / "assets/switchyard.cadence").read_text())
    project["tracks"] = [t for t in project["tracks"] if t["patch"]["instrument"] == "kit"]
    hashes = set()
    for preset in BANK["presets"]:
        if preset["patch"]["instrument"] != "alloy":
            continue
        for t in project["tracks"]:
            t["patch"] = preset["patch"]
        for block in [127, 512]:
            with Renderer(lib, project, 48000) as r:
                lib.cadence_renderer_play(r.r, 1)
                x = r.render(48000 * 6, block)
                digest = hashlib.sha256(x).hexdigest()
                assert 1e-6 < power(x) < 0.8
                if block == 127:
                    assert digest not in hashes
                    hashes.add(digest)
                    first = digest
                else:
                    assert digest == first
        print(preset["name"], digest[:16])
    assert len(hashes) >= 6


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        lib = library(sys.argv[1], tmp)
        kit_checks(lib)
        chop_checks(lib)
        performances(lib)
