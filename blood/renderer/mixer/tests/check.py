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
        ("reductions", [pointer, size], size),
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
        ("dynamic_eq", {"freq_hz": 1000, "threshold_db": -36, "range_db": 6, "mode": 2}, -6),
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
            assert lib.cadence_renderer_reductions(r, None, 0) == 1
            target = (24 + 20 * math.log10(0.5)) * 0.75 if pre else 0
            a = run(lib, r, rate // 4)[1][0]
            assert abs(a - 0.5 * gain(-target)) < 1e-6, (pre, a)
            measured = (c.c_float * 1)()
            lib.cadence_renderer_reductions(r, measured, 1)
            assert abs(measured[0] - gain(-target)) < 1e-6


def meters(lib, rate):
    peak = {"kind": "peak_limit", "mix": 0.25, "params": {"input_db": 6, "ceiling_db": -12, "release_ms": 10}}
    guard = {"kind": "peak_limit", "params": {"ceiling_db": -12}}
    track = [peak, {"kind": "precision_eq"}, dict(peak, bypass=True), dict(peak, mix=0),
             dict(peak, mix_curve=[{"beat": 0, "value": 0}]), {"kind": "bus_comp", "params": {"listen": 1, "key_hz": 0}}]
    index = rate // 32
    data = [0.0] * rate
    data[2 * index] = 0.75
    dry = [-1.0] * 6
    for extra in ([], [guard], [{"kind": "soft_clip", "params": {"ceiling_db": 0, "softness": 0}}, guard]):
        song = project(rate, data, track, [{"kind": "bus_comp", "params": {"ratio": 1}}] + extra)
        song["tracks"].append({"id": 2, "muted": True, "inserts": [peak]})
        count = 8 + len(extra)
        with renderer(lib, rate, song) as r:
            def take(n=count):
                gains = (c.c_float * n)() if n else None
                assert lib.cadence_renderer_reductions(r, gains, n) == count
                return list(gains) if n else []

            take(0)
            run(lib, r, index - 1)
            take(0)
            run(lib, r, 1)
            before = take()
            assert before[:8] == [1] + dry + [1], before
            out, tap, driven = run(lib, r, 1)
            now = take()
            expected = (0.75 + 0.25 * gain(-12) / 0.75) / (0.75 + 0.25 * gain(6))
            assert abs(now[0] - expected) < 1e-6 and now[1:8] == dry + [1], now
            assert abs(tap[0] / 0.75 / (0.75 + 0.25 * gain(6)) - now[0]) < 1e-6
            if extra:
                assert 0 < now[-1] < 1 and abs(out[0] / driven - now[-1]) < 1e-6
                assert now[8:-1] == [-1] * (len(extra) - 1)
            assert take() == [-1] * count
            lib.cadence_renderer_seek(r, 0)
            run(lib, r, 1)
            assert take()[0] == 1
            run(lib, r, index)
            run(lib, r, rate // 8)
            assert take(1) == now[:1]
            assert take() == [-1] * count
            run(lib, r, 1)
            assert take()[0] > 0.999

    source = [0.5 * math.cos(2 * math.pi * 1000 * (i // 2) / rate) for i in range(rate)]
    eq = {"kind": "dynamic_eq", "mix": 0.5, "params": {"freq_hz": 1000, "threshold_db": -48, "range_db": 6}}
    comp = {"kind": "bus_comp", "mix": 0.5, "params": {"threshold_db": -48, "range_db": 4, "attack_ms": 1, "makeup_db": 6}}
    with renderer(lib, rate, project(rate, source, [eq], [comp, guard])) as r:
        assert lib.cadence_renderer_reductions(r, None, 0) == 3
        run(lib, r, rate // 8)
        gains = (c.c_float * 3)()
        lib.cadence_renderer_reductions(r, gains, 3)
        assert abs(gains[0] - 0.5 * (1 + gain(-6))) < 1e-6
        assert abs(gains[1] - (1 + gain(2)) / (1 + gain(6))) < 1e-6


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
            meters(lib, rate)
            print(rate, "Hz: EQ, aligned insert GR, key taps, wet automation, seek, lookahead, peak, bypass, tail OK")
