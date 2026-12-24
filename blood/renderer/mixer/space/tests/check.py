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
    payload = json.dumps(project).encode()
    n = round(rate * seconds)
    rendered = subprocess.run([probe, str(len(payload)), str(rate), str(n), str(int(not live)), str(int(reset))],
                              input=payload, stdout=subprocess.PIPE, check=True).stdout
    assert len(rendered) == n * 8
    stereo = array("f", rendered)
    return stereo[::2], stereo[1::2]


def power(buf):
    return sum(x * x for x in buf)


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


def test_color(probe):
    rate = 48000
    probe_signal = array("f", (0.29 * math.sin(2 * math.pi * 500 * (i // 2) / rate) for i in range(rate)))
    def harmonic(x, h):
        return abs(sum(v * math.sin(2 * math.pi * 500 * h * i / rate) for i, v in enumerate(x[12000:])))
    clean = run(probe, [], seconds=0.48, pcm=probe_signal)[0]
    driven = run(probe, [{"kind": "oxide", "params": {"drive_db": 20, "bias": 0}}], seconds=0.48, pcm=probe_signal)[0]
    assert harmonic(driven, 3) > harmonic(clean, 1) * 0.01
    assert run(probe, [{"kind": "oxide", "params": {"drive_db": 0}}], seconds=0.48, pcm=probe_signal)[0] == clean
    print("Oxide zero-drive null and third harmonic OK")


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
        test_atrium(runner)
        test_color(runner)
        test_bank(runner)
