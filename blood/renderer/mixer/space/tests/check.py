"""Run after blood/renderer/build OUTPUT with python3 .../tests/check.py OUTPUT."""

from array import array
from base64 import b64encode
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
BANK = json.loads((HERE.parents[3] / "catalog/production/space.json").read_text())


def build(output, scratch):
    probe = scratch / "probe"
    subprocess.run([os.environ.get("CC", "cc"), "-O2", "-std=c11", "-Wall", "-Wextra", "-Werror",
                    "-I", output, HERE / "probe.c", output / "libcadence_renderer.a",
                    "-lm", "-lpthread", "-ldl", "-o", probe], check=True)
    return probe


def impulse(rate=48000, value=0.25):
    buf = array("f", [0]) * (2 * round(rate * 0.04))
    buf[rate // 100 * 2] = buf[rate // 100 * 2 + 1] = value
    return buf


def run(probe, effects, rate=48000, seconds=1, pcm=None, reset=False, live=False, bpm=120, conductor=None):
    data = impulse(rate) if pcm is None else pcm
    source = {"id": 1, "sample": {"sample_rate": rate, "pcm_f32le": b64encode(data).decode()}}
    clip = {"id": 1, "start": 0, "length": len(data) / (2 * rate) * bpm / 60, "audio": {"source": 1}}
    track = {"id": 1, "gain": 1, "reverb": 0, "inserts": effects, "clips": [clip]}
    project = {"length": 256, "bpm": bpm, "media": [source], "tracks": [track]}
    if conductor:
        project["conductor"] = conductor
        clip["length"] *= 0.75
    payload = json.dumps(project).encode()
    n = round(rate * seconds)
    rendered = subprocess.run([probe, str(len(payload)), str(rate), str(n), str(int(not live)), str(int(reset))],
                              input=payload, stdout=subprocess.PIPE, check=True).stdout
    assert len(rendered) == n * 8
    stereo = array("f", rendered)
    return stereo[::2], stereo[1::2]


def power(buf):
    return sum(x * x for x in buf)


def test_signal(hz, rate=48000, duration=0.5):
    return array("f", (0.29 * math.sin(2 * math.pi * hz * (i // 2) / rate)
                       for i in range(round(duration * rate) * 2)))


def test_devices(probe):
    for device in BANK["devices"]:
        kind = device["kind"]
        defaults = {p["key"]: p["default"] for p in device["params"]}
        full = [{"kind": kind, "mix": 1, "params": defaults}]
        assert run(probe, full, pcm=impulse(value=0)) == run(probe, [], pcm=impulse(value=0))
        wet = run(probe, full, reset=True)
        assert wet == run(probe, [{"kind": kind}], live=True)
        assert wet != run(probe, [])
        assert run(probe, [dict(full[0], bypass=True)]) == run(probe, [])
        assert run(probe, [dict(full[0], mix=0)]) == run(probe, [])
        for extreme in ("min", "max"):
            patch = {p["key"]: p[extreme] for p in device["params"]}
            for rate in (8000, 192000):
                output = run(probe, [{"kind": kind, "params": patch}], rate, 0.32)
                assert max(map(abs, output[0] + output[1])) < 4
        print(kind, "defaults, silence, seek, live/export, bypass, mix=0 and limits OK")


def test_relay(probe):
    params = {"left": 5, "right": 4, "duck": 0, "drive_db": 0, "feedback": 0.53}
    for sr in (8000, 44100, 48000, 96000):
        for mode in (0, 1):
            out = run(probe, [{"kind": "relay", "params": dict(params, mode=mode)}], sr)
            for ch, delay in enumerate((0.375, 0.625 if mode else 0.25)):
                onset = next(i for i, x in enumerate(out[ch]) if abs(x) > 1e-7)
                assert abs(onset - sr * (delay + 0.01)) <= 1, (sr, mode, ch, onset)
        print("Relay", sr, "dual & ping pong within one sample")
    params.update(mode=0, clock=1, left_ms=5, right_ms=7, feedback=0.9, high_cut_hz=20000)
    x, y = run(probe, [{"kind": "relay", "params": params}], seconds=2)
    assert max(map(abs, x[-4800:] + y[-4800:])) < 1e-9
    params.update(left_ms=70, right_ms=70, feedback=0, low_cut_hz=300, high_cut_hz=3800)
    for hz, target in ((64, -26.88), (300, -3.01), (1000, -0.054), (3800, -3.01), (10000, -19.26)):
        pcm = test_signal(hz)
        out = run(probe, [{"kind": "relay", "params": params}], seconds=0.46, pcm=pcm)[0]
        ratio = 10 * math.log10(power(out[9600:19200]) / power(pcm[19200:38400:2]))
        assert abs(ratio - target) < 0.15, (hz, ratio)
    clean = run(probe, [{"kind": "relay", "params": params}], pcm=pcm)[0]
    params.update(duck=1, release_ms=30)
    ducked = run(probe, [{"kind": "relay", "params": params}], pcm=pcm)[0]
    assert power(ducked[12000:19200]) < power(clean[12000:19200]) * 0.1
    assert power(ducked[26400:27000]) > power(clean[26400:27000]) * 0.65
    print("Relay high feedback decay, filter response, duck and recovery OK")


def test_clock(probe):
    params = {"mode": 0, "left": 5, "duck": 0, "drive_db": 0, "feedback": 0}
    for rate in (44100, 48000, 96000):
        for bpm, end, span in [(100, 160, 4), (180, 90, 3)]:
            slope = (end - bpm) / span
            arrival = math.expm1(slope * 0.01 / 60) * bpm / slope + 0.75
            expected = 60 * math.log1p(arrival * slope / bpm) / slope * rate
            conductor = {"tempos": [{"beat": span, "bpm": end, "ramp": True}]}
            x = run(probe, [{"kind": "relay", "params": params}], rate, bpm=bpm, conductor=conductor)[0]
            i = next(i for i, v in enumerate(x) if abs(v) > 1e-5)
            assert abs(i - expected) <= 1, (rate, bpm, end, i, expected)
    fx = {"kind": "relay", "params": params}
    throw = [dict(beat=0, value=0), dict(beat=0.5, value=0), dict(beat=0.55, value=1)]
    wet = run(probe, [fx])
    auto = run(probe, [dict(fx, mix=0, mix_curve=throw)], reset=True)
    assert auto[0][480] == 0.25 and auto[0][18000:] == wet[0][18000:]
    assert run(probe, [dict(fx, bypass=True, mix_curve=throw)]) == run(probe, [])
    print("Relay ramp timing, throw from mix=0 and bypass priority OK")


def test_atrium(probe):
    for mode in range(4):
        fx = {"kind": "atrium", "params": {"mode": mode, "predelay_ms": 50, "decay_s": 1.2}}
        x, y = run(probe, [fx], seconds=2.5)
        assert not any(x[:2880] + y[:2880])
        assert power(x[2880:7680]) > 1e-4
        assert power(x[9600:19200]) > 1e-6
        assert power(x[-9600:]) < power(x) * 1e-8
        fold = sum((a + b) ** 2 for a, b in zip(x, y)) / (2 * (power(x) + power(y)))
        assert 0.25 < fold < 0.8
        print("Atrium", mode, "pre-delay, early, late and tail OK; mono energy fraction", round(fold, 3))
    def response(**p):
        return run(probe, [{"kind": "atrium", "params": p}], seconds=1.2)[0]
    gated = response(gate_ms=130)
    assert power(gated[3200:6400]) > 1e-5 and power(gated[14400:]) < 1e-10
    assert not any(response(gate_ms=130, gate_db=-10))
    bloom = response(mode=3, early=0, predelay_ms=0)
    assert power(bloom[9600:14400]) > power(bloom[:4800]) * 3
    small = response(bass_time=0.4, low_cut_hz=40)
    long = response(bass_time=1.5, low_cut_hz=40)
    assert power(long[-9600:]) > power(small[-9600:]) * 3
    print("Atrium threshold, gate close, Bloom swell and low-band decay OK")


def test_color(probe):
    rate = 48000
    probe_signal = test_signal(500)
    def harmonic(x, h):
        return abs(sum(v * math.sin(2 * math.pi * 500 * h * i / rate) for i, v in enumerate(x[12000:])))
    clean = run(probe, [], seconds=0.48, pcm=probe_signal)[0]
    driven = run(probe, [{"kind": "oxide", "params": {"drive_db": 20, "bias": 0}}], seconds=0.48, pcm=probe_signal)[0]
    assert harmonic(driven, 3) > harmonic(clean, 1) * 0.01
    assert run(probe, [{"kind": "oxide", "params": {"drive_db": 0}}], seconds=0.48, pcm=probe_signal)[0] == clean
    print("Oxide zero-drive null and third harmonic OK")
    still = run(probe, [{"kind": "silk", "params": {"depth_ms": 0}}], pcm=probe_signal)
    moving = run(probe, [{"kind": "silk"}], pcm=probe_signal)
    assert still[0] == still[1] and moving[0] != moving[1]
    assert power(moving[0]) > 0.25 * power(clean)
    assert not any(moving[0][28800:])
    print("Silk motion, stereo spread and bounded tail OK")


def test_bank(probe):
    for chain in BANK["chains"]:
        wet = run(probe, chain["effects"], seconds=0.8)
        assert 1e-10 < sum(map(power, wet)) < 1
    print(len(BANK["chains"]), "factory chains active")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        runner = build(Path(sys.argv[1]), Path(tmp))
        test_devices(runner)
        test_relay(runner)
        test_clock(runner)
        test_atrium(runner)
        test_color(runner)
        test_bank(runner)
