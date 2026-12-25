"""Run python3 -B blood/renderer/mixer/tests/check_motion.py OUTPUT after renderer/build."""

import ctypes as c
import json
import math
from pathlib import Path
import sys
import tempfile

from check import library, project, renderer, run


RADIO = Path(__file__).resolve().parents[3] / "catalog/assets/apricot-radio.cadence"


def points(*pairs):
    return [{"beat": beat, "value": value} for beat, value in pairs]


def moving(kind, key, curve, **params):
    return {"kind": kind, "params": params, "param_curve": {"key": key, "points": curve}}


def validation(lib):
    field = moving("stereo_field", "width_pct", points((0, 0), (4, 200)))
    for item in (
        None, {}, {"key": "width_pct"}, {"points": []},
        {"key": "width_pct", "points": None}, {"key": "feedback", "points": []},
        {"key": "trim_db", "points": points((1, 1))},
    ):
        reject(lib, dict(field, param_curve=item))
    for curve in (
        points((-1, 1)), points((4.01, 1)), points((0, -1)), points((0, 200.001)),
        points((0, 1), (0, 2)), points((1, 1), (0, 2)), points(("0", 1)), points((0, False)),
        [{"beat": i / 1024, "value": 1} for i in range(4097)],
    ):
        reject(lib, moving("stereo_field", "width_pct", curve))
    for key, value, params in (
        ("hp_hz", 80, {}), ("hp_hz", 80, {"lp_slope": 1}), ("hp_hz", 19, {"hp_slope": 1}),
        ("lp_hz", 1000, {"lp_slope": 0}), ("lp_hz", 22001, {"lp_slope": 2}),
    ):
        reject(lib, moving("precision_eq", key, points((0, value)), **params))
    for key, value in (("bell1_db", 18.01), ("bell3_db", -18.01), ("low_db", 15.01), ("high_db", -15.01), ("trim_db", 0)):
        reject(lib, moving("precision_eq", key, points((0, value))))
    reject(lib, moving("relay", "feedback", points((0, 0.9001))))
    reject(lib, moving("drive", "feedback", points((0, 0.2))))


def reject(lib, effect):
    song = project(8000, [], master=[dict(effect, bypass=True)])
    song.pop("media")
    song["tracks"][0]["clips"] = []
    data = json.dumps(song).encode()
    error = c.create_string_buffer(512)
    assert not lib.cadence_renderer_new(data, len(data), None, 8000, 1, error, len(error)), effect


def samples(lib, rate, source, *effects):
    with renderer(lib, rate, project(rate, source, effects)) as r:
        return [run(lib, r, 1)[1] for _ in range(len(source) // 2)]


def filters(lib, rate, source):
    for key, lo, hi in (("hp_hz", 20, 2000), ("lp_hz", 500, 22000)):
        hp = key == "hp_hz"
        for slope in (1, 2):
            effect = moving("precision_eq", key, points((0.025, lo), (0.125, hi)),
                            **{key[:2] + "_slope": slope})
            taps = samples(lib, rate, source, effect)
            stages = [math.sqrt(2)] if slope == 1 else [0.765366865, 1.847759065]
            state = [[0, 0] for _ in stages]
            worst = 0
            for i, (left, _) in enumerate(taps):
                t = min(1, max(0, (2 * i / rate - 0.025) / 0.1))
                hz = lo * (hi / lo) ** t
                g = math.tan(math.pi * min(hz / rate, 0.475))
                x = source[2 * i]
                for j, k in enumerate(stages):
                    prev_bp, prev_lp = state[j]
                    bp = (prev_bp + g * (x - prev_lp)) / (1 + g * (g + k))
                    lp = prev_lp + g * bp
                    state[j] = [2 * bp - prev_bp, 2 * lp - prev_lp]
                    x = x - k * bp - lp if hp else lp
                worst = max(worst, abs(left - x))
            assert worst < 2e-5, (key, slope, worst)
            params = {"hp_slope": 2, "bell1_db": -3, "high_db": 4, "lp_slope": 2}
            fx = moving("precision_eq", key, points((1, hi)), **params)
            static = {"kind": "precision_eq", "params": {**params, key: hi}}
            assert samples(lib, rate, source, fx) == samples(lib, rate, source, static)


GAINS = (("low_db", "low_hz", 120, None, 15), ("bell1_db", "bell1_hz", 250, "bell1_q", 18),
         ("bell2_db", "bell2_hz", 1200, "bell2_q", 18), ("bell3_db", "bell3_hz", 4500, "bell3_q", 18),
         ("high_db", "high_hz", 10000, None, 15))


def gains(lib, rate, source):
    base = {"hp_slope": 1, "bell1_hz": 400, "bell1_q": 2.5, "bell2_db": 2, "bell3_q": 0.7, "high_db": -1.5, "lp_slope": 2}
    for key, freq, center, width, top in GAINS:
        for held in (0, -6, top):
            fx = moving("precision_eq", key, points((0.5, held)), **base)
            static = {"kind": "precision_eq", "params": {**base, key: held}}
            assert samples(lib, rate, source, fx) == samples(lib, rate, source, static), (key, held)
        cleared = moving("precision_eq", key, [], **base)
        assert samples(lib, rate, source, cleared) == samples(lib, rate, source, {"kind": "precision_eq", "params": base})
        off = dict(moving("precision_eq", key, points((0, -top), (0.1, top))), bypass=True)
        assert samples(lib, rate, source, off) == samples(lib, rate, source)
        hz = center if key in ("low_db", "high_db") else 700
        q = 3.0
        params = {freq: hz, key: 4}
        if width:
            params[width] = q
        fx = moving("precision_eq", key, points((0.025, -top), (0.125, top)), **params)
        taps = samples(lib, rate, source, fx)
        g = math.tan(math.pi * min(hz / rate, 0.475))
        bp = lp = 0.0
        worst = 0
        for i, (left, _) in enumerate(taps):
            t = min(1, max(0, (2 * i / rate - 0.025) / 0.1))
            db = -top + 2 * top * t
            a = 2 ** (0.5 * db * 0.1660964047443681)
            x = source[2 * i]
            if key == "low_db":
                w, k, dry, band, low = g / math.sqrt(a), math.sqrt(2), 1, math.sqrt(2) * (a - 1), a * a - 1
            elif key == "high_db":
                w, k, dry, band, low = g * math.sqrt(a), math.sqrt(2), a * a, a * math.sqrt(2) * (1 - a), 1 - a * a
            else:
                k = 1 / (a * q)
                w, dry, band, low = g, 1, k * (a * a - 1), 0
            v1 = (bp + w * (x - lp)) / (1 + w * (w + k))
            v0 = lp + w * v1
            bp, lp = 2 * v1 - bp, 2 * v0 - lp
            worst = max(worst, abs(left - (dry * x + band * v1 + low * v0)))
        assert worst < 5e-5, (key, rate, worst)


def width(lib, rate, source):
    curve = points((0.025, 0), (0.125, 200))
    fx = moving("stereo_field", "width_pct", curve, width_pct=50)
    fx.update(mix=0, mix_curve=points((0, 0), (0.2, 1)))
    taps = samples(lib, rate, source, fx)
    for i, (left, right) in enumerate(taps):
        beat = 2 * i / rate
        a, b = source[2*i:2*i+2]
        side = min(2, max(0, (beat - 0.025) * 20))
        delta = (a - b) * 0.5 * (side - 1) * min(1, beat * 5)
        assert max(abs(left - a - delta), abs(right - b + delta)) < 1e-6
    cleared = dict(fx, param_curve={"key": "width_pct", "points": []})
    static = dict(fx)
    del static["param_curve"]
    assert samples(lib, rate, source, cleared) == samples(lib, rate, source, static)
    assert samples(lib, rate, source, dict(fx, bypass=True)) == samples(lib, rate, source)
    song = project(rate, source)
    song.update(looping=True, loop_start=0.05, loop_end=0.15)
    with renderer(lib, rate, song, True) as dry:
        song["tracks"][0]["inserts"] = [fx]
        with renderer(lib, rate, song, True) as wet:
            for jump in (0.14, 0.07):
                for r in (dry, wet):
                    lib.cadence_renderer_seek(r, jump)
                for duration in (0.0, 0.04, 0.055):
                    frames = round(rate * duration / 2) + 1
                    a, b = run(lib, dry, frames)[1]
                    x, y = run(lib, wet, frames)[1]
                    beat = lib.cadence_renderer_beat(wet) - 2 / rate
                    delta = (a - b) * 0.5 * (min(2, (beat - 0.025) * 20) - 1) * beat * 5
                    assert max(abs(x - a - delta), abs(y - b + delta)) < 1e-6


def relay(lib, rate, source):
    params = dict(left_ms=10, right_ms=10, mode=0, clock=1, drive_db=0, duck=0, feedback=0)
    fx = moving("relay", "feedback", points((0, 0), (0.2, 0.9)), **params)
    taps = samples(lib, rate, source, fx)
    assert any(abs(x) > 1e-4 for x, _ in taps)
    send = list(source)
    for i, (left, right) in enumerate(taps):
        feedback = min(0.9, i * 9 / rate)
        send[2 * i] += feedback * left
        send[2 * i + 1] += feedback * right
    direct = samples(lib, rate, send, {"kind": "relay", "params": params})
    assert max(abs(x - y) for a, b in zip(taps, direct) for x, y in zip(a, b)) < 1e-5


def section(lib, rate):
    song = json.loads(RADIO.read_text())
    song.update(looping=True, loop_start=1, loop_end=3)
    lead = song["tracks"][0]
    lead["inserts"].append(moving("precision_eq", "lp_hz", points((0, 750), (2, 14000)), lp_slope=2))
    lead["routing"] = {"sends": [{"target": 9000, "db": -8}]}
    echo = moving("relay", "feedback", points((0, 0.1), (2, 0.7), (4, 0.3)))
    echo["mix_curve"] = points((0, 0), (1, 0), (1.5, 1), (3.5, 1), (4, 0))
    width = moving("stereo_field", "width_pct", points((1, 25), (3, 150)))
    song["tracks"].append({"id": 9000, "clips": [], "gain": 0.75, "inserts": [echo, width]})
    dense = [{"beat": i / 1024, "value": 20 + i / 10} for i in range(4096)]
    song["inserts"].extend([moving("precision_eq", "hp_hz", dense, hp_slope=1), {"kind": "peak_limit"}])
    with renderer(lib, rate, song, True) as r, renderer(lib, rate, song, True) as split:
        for seek in (None, 2.75, 0.25):
            if seek is not None:
                for h in (r, split):
                    lib.cadence_renderer_seek(h, seek)
            n = rate * 2
            out = run(lib, r, n)[0]
            other = bytearray()
            while n:
                size = min(n, 1 + n % 507)
                other.extend(bytes(run(lib, split, size)[0]))
                n -= size
            assert bytes(out) == other and max(map(abs, out)) > 0.01
            assert all(math.isfinite(x) for x in out)
            assert 1 <= lib.cadence_renderer_beat(r) <= 3
    return song


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as scratch:
        lib = library(sys.argv[1], scratch)
        validation(lib)
        for rate in (8000, 44100, 48000, 192000):
            with renderer(lib, rate, json.loads(RADIO.read_text())) as r:
                source = run(lib, r, rate // 8)[0]
            assert max(map(abs, source)) > 0.01
            filters(lib, rate, source)
            gains(lib, rate, source)
            width(lib, rate, source)
            relay(lib, rate, source)
            section(lib, rate)
            print(rate, "Hz: geometric cuts, band gains, stereo/wet, delay feedback, 4096 points, seek, loop and split OK")
