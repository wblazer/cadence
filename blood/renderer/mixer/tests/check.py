"""Run against an integrated renderer with python3 blood/renderer/mixer/tests/check.py OUTPUT."""

from array import array
import base64
from contextlib import contextmanager
import ctypes as c
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def library(build, scratch):
    file = Path(scratch) / "mixer.so"
    subprocess.run([os.getenv("CC", "cc"), "-shared", "-Wl,--whole-archive",
                    Path(build) / "libcadence_renderer.a", "-Wl,--no-whole-archive",
                    "-lm", "-ldl", "-lpthread", "-o", file], check=True)
    lib = c.CDLL(str(file))
    pointer, string, size = c.c_void_p, c.c_char_p, c.c_size_t
    lib.cadence_renderer_new.argtypes = [string, size, string, c.c_uint32, c.c_int, string, size]
    lib.cadence_renderer_new.restype = pointer
    for name, args, result in (
        ("play", [c.c_int], None), ("seek", [c.c_double], None),
        ("render", [pointer, size], None), ("last", [pointer, pointer, size], c.c_float),
        ("frames", [], c.c_uint64), ("beat", [], c.c_double),
        ("failed", [], c.c_int), ("free", [], None),
    ):
        fn = getattr(lib, "cadence_renderer_" + name)
        fn.argtypes = [pointer] + args
        fn.restype = result
    return lib


@contextmanager
def renderer(lib, rate, song, live=False):
    data = json.dumps(song, separators=(",", ":")).encode()
    error = c.create_string_buffer(512)
    handle = lib.cadence_renderer_new(data, len(data), None, rate, int(not live), error, len(error))
    assert handle, error.value
    try:
        lib.cadence_renderer_play(handle, 1)
        yield handle
        assert not lib.cadence_renderer_failed(handle)
    finally:
        lib.cadence_renderer_free(handle)


def run(lib, r, frames):
    buf = (c.c_float * (2 * frames))()
    lib.cadence_renderer_render(r, buf, frames)
    last = (c.c_float * 2)()
    peak = lib.cadence_renderer_last(r, last, None, 1)
    return buf, tuple(last), peak


def project(rate, values, inserts=(), master=()):
    samples = array("f", values)
    audio = {"sample_rate": rate, "pcm_f32le": base64.b64encode(samples).decode()}
    clip = {"id": 1, "start": 0, "length": len(samples) / rate, "audio": {"source": 1}}
    track = {"id": 1, "gain": 1, "reverb": 0, "clips": [clip], "inserts": inserts}
    return {"length": 4, "master": 1, "bpm": 120, "media": [{"id": 1, "sample": audio}],
            "tracks": [track], "inserts": master}


def gain(db):
    return 10 ** (db / 20)


def transfer(lib, rate):
    source = [0.25] * rate
    eq = {"kind": "precision_eq", "params": {"trim_db": -12}, "mix": 0,
          "mix_curve": [{"beat": 0, "value": 0}, {"beat": 0.5, "value": 1}]}
    song = project(rate, source, [eq])
    with renderer(lib, rate, song) as r:
        n = rate // 8
        a = run(lib, r, n + 1)[1][0]
        assert abs(a - 0.25 * (1 + (gain(-12) - 1) * n * 4 / rate)) < 1e-6
        b = run(lib, r, n * 2)[1][0]
        assert abs(b - 0.25 * gain(-12)) < 1e-6
        lib.cadence_renderer_seek(r, 0)
        assert a == run(lib, r, n + 1)[1][0]
    eq["bypass"] = True
    with renderer(lib, rate, song) as r:
        assert run(lib, r, rate // 3)[1][0] == 0.25
    tone = [0.25 * math.cos(2 * math.pi * 1000 * (i // 2) / rate) for i in range(rate)]
    for kind, params, expected in (
        ("precision_eq", {"bell2_hz": 1000, "bell2_q": 18, "bell2_db": -9}, -9),
        ("dynamic_eq", {"freq_hz": 1000, "threshold_db": -36, "range_db": 6}, -6),
    ):
        song = project(rate, tone, [{"kind": kind, "params": params}])
        with renderer(lib, rate, song) as r:
            value = run(lib, r, rate // 5 + 1)[1][0]
            assert abs(value - 0.25 * gain(expected)) < 2e-5, (kind, value)


def key(lib, rate):
    params = {"threshold_db": -24, "ratio": 4, "knee_db": 0, "key_hz": 0,
              "attack_ms": 5, "release_ms": 50, "external": 1}
    song = project(rate, [0.5] * rate, [{"kind": "bus_comp", "params": params}])
    destination = song["tracks"][0]
    destination["solo"] = True
    source = {"id": 2, "gain": 0, "reverb": 0, "clips": [dict(destination["clips"][0], id=2)]}
    song["tracks"].append(source)
    for pre in (False, True):
        destination["routing"] = {"duck": {"source": 2, "depth_db": 0, "pre": pre}}
        with renderer(lib, rate, song) as r:
            target = (24 + 20 * math.log10(0.5)) * 0.75 if pre else 0
            a = run(lib, r, rate // 4)[1][0]
            assert abs(a - 0.5 * gain(-target)) < 1e-6, (pre, a)


def protection(lib, rate):
    clip = {"kind": "soft_clip", "params": {"input_db": -12}}
    limit = {"kind": "peak_limit", "params": {"ceiling_db": -3}}
    source = [0.8] * 4 + [-0.8] * 4
    song = project(rate, source * (rate // 8), master=[limit])
    for live in (True, False):
        with renderer(lib, rate, song, live) as r:
            y, taps, _ = run(lib, r, rate // 4)
            peak = max(map(abs, y[rate // 4:])) * math.sqrt(2)
            assert gain(-4) < peak <= gain(-3), peak
            assert abs(abs(taps[0]) - 0.8) < 1e-6
    source = [0.0] * rate
    index = rate // 32
    source[index * 2] = 0.5
    for master in ([limit], [clip, limit]):
        song = project(rate, source, master=master)
        level = 0.5 * (gain(-12) if len(master) == 2 else 1)
        for live in (True, False):
            with renderer(lib, rate, song, live) as r:
                out, tap, peak = run(lib, r, index + 1)
                assert tap == (0.5, 0)
                assert abs(peak - level) < 1e-6 and abs(out[-2] - level) < 1e-6
                assert not any(out[:-2])
                assert abs(lib.cadence_renderer_beat(r) - (index + 1) * 2 / rate) < 1e-8
                lib.cadence_renderer_seek(r, 0)
                faded = run(lib, r, index + 1)[0]
                fade_end = math.ceil(rate * 0.003) + 1
                assert 0 < faded[0] < level and faded[2 * fade_end:] == out[2 * fade_end:]
                assert max(map(abs, run(lib, r, 16)[0])) < 1e-12
                lib.cadence_renderer_seek(r, 0)
                assert bytes(run(lib, r, index + 1)[0]) == bytes(out)
    song = project(rate, source)
    with renderer(lib, rate, song) as r:
        dry = bytes(run(lib, r, index + 128)[0])
        length = lib.cadence_renderer_frames(r)
    for item in (dict(limit, bypass=True), dict(limit, mix=0), dict(limit, mix_curve=[{"beat": 0, "value": 0}])):
        song["inserts"] = [item]
        with renderer(lib, rate, song) as r:
            assert dry == bytes(run(lib, r, index + 128)[0])
    song["inserts"] = [{"kind": "relay", "mix": 0}]
    with renderer(lib, rate, song) as r:
        assert lib.cadence_renderer_frames(r) == length + 10 * rate


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as scratch:
        lib = library(sys.argv[1], scratch)
        for rate in (8000, 44100, 48000, 192000):
            transfer(lib, rate)
            key(lib, rate)
            protection(lib, rate)
            print(rate, "Hz: EQ, reduction, key taps, wet automation, seek, lookahead, peak, bypass, tail OK")
