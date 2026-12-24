#!/usr/bin/env python3
"""Exercise Tune using only the existing stock Apricot vowel, not a human voice."""
import argparse
import base64
import hashlib
import json
import math
import os
from pathlib import Path
import socket
import statistics
import struct
import subprocess
import tempfile
import wave
import zipfile

from check import Studio, ROOT
from check_stretch import wait


class SilentStudio(Studio):
    def __init__(self, exe, root):
        self.root, self.exe = root, str(Path(exe).resolve())
        self.channel, child = socket.socketpair()
        self.channel.settimeout(20)
        self.feed = self.channel.makefile("rb")
        self.env = {**os.environ, "HOME": str(root), "CADENCE_HOME": str(root / "library"),
                    "CADENCE_SOCKET": str(root / "studio.sock"), "XDG_RUNTIME_DIR": str(root),
                    "CADENCE_BLOOD_SILENT": "1", "CADENCE_BLOOD_PROJECT": ""}
        self.process = subprocess.Popen([self.exe, "--blood", "--blank", "--silent"], cwd=root,
                                        stdin=child, stdout=child, env=self.env)
        child.close()
        self.id = self.generation = 0
        self.snapshot = None
        self.wait(lambda m: m["kind"] == "pulse")
        self.imports = root / "library/imports"
        self.media = root / "library/media"


def vowel():
    song = json.loads((ROOT / "blood/catalog/assets/apricot-radio.cadence").read_bytes())
    raw = next(t["patch"]["sample"] for t in song["tracks"] if t["name"] == "Vox chops")
    data = base64.b64decode(raw["pcm_f32le"])
    assert raw["sample_rate"] == 16000 and raw["name"] == "Apricot vowel"
    assert hashlib.sha256(data).hexdigest() == "336ec859570cff558b724a9701ede7c0d5e8d815f791ec0eef17befec9bd8c68"
    return list(struct.iter_unpack("<ff", data))


def detune(rate, cents=32, ratio=1, motion=None):
    source = vowel()
    step = ratio * 16000 / rate * 2**(cents / 1200)
    pos, frames = 0, []
    while pos < len(source)-1:
        i = int(pos)
        frames.append(tuple(a+(b-a)*(pos-i) for a, b in zip(source[i], source[i+1])))
        pos += step if motion is None else step * 2**(motion(len(frames)/rate) / 1200)
    return frames


def load(s, frames, rate):
    path = s.root / "vowel.wav"
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, rate, 0, "NONE", ""))
        out.writeframes(b"".join(struct.pack("<hh", round(l*24000), round(r*24000)) for l, r in frames))
    s.send("import", path=str(path))
    return s.saved()[1]


def samples(project):
    sample = project["media"][-1]["sample"]
    return list(struct.iter_unpack("<ff", base64.b64decode(sample["pcm_f32le"])))


def errors(frames, rate, hz, channel=0):
    values = [f[channel] for f in frames]
    stride = max(1, rate//16000)
    n = round(rate*.016)
    lo = int(rate/hz*.92)
    hi = math.ceil(rate/hz*1.08)
    errors = []
    for center in range(round(.06*rate), len(values)-round(.06*rate), rate//100):
        def difference(lag):
            start = center - n - lag//2
            return sum((values[i]-values[i+lag])**2 for i in range(start, start+2*n, stride))
        lag = min(range(lo, hi+1), key=difference)
        a, b, c = map(difference, (lag-1, lag, lag+1))
        period = lag + .5*(a-c)/max(1e-12, a+c-2*b)
        errors.append(1200*math.log2(rate/period/hz))
    return errors


def tune(s, **settings):
    start = s.command("stretch", mode="tune", **settings)
    state = wait(s, start["job"])
    return state, s.saved()[1]


LOCK = dict(amount=1, retune_ms=0, vibrato=0)
REFERENCE = 261.625565


def rms(values):
    return math.sqrt(statistics.mean(v*v for v in values))


def accuracy(s):
    for rate, ratio, offset in [(8000, 1, 32), (16000, .25, 32), (44100, .5, -31),
                                (48000, 1, 32), (48000, 2, -34), (48000, 2**(23/12), -32),
                                (96000, 1, 32), (192000, 1, 32)]:
        original = load(s, detune(rate, offset, ratio), rate)
        settings = dict(LOCK, voice_range="low" if ratio < 1 else "high" if ratio > 1 else "wide")
        state, corrected = tune(s, **settings)
        before, after = samples(original), samples(corrected)
        assert len(before) == len(after) and original["media"][0] == corrected["media"][0]
        assert corrected["media"][-1]["sample"]["sample_rate"] == rate
        assert original["tracks"][-1]["clips"][0]["length"] == corrected["tracks"][-1]["clips"][0]["length"]
        assert state["voiced_seconds"] > len(before)/rate*.70
        assert after[:rate//60] == before[:rate//60] and after[-rate//100:] == before[-rate//100:]
        hz = REFERENCE*ratio
        start, end = (statistics.median(errors(x, rate, hz)) for x in (before, after))
        assert abs(start-offset) < 8 and abs(end) < (7 if hz < 100 else 4), (rate, hz, start, end)
        def stereo(x):
            return rms(l-r for l, r in x)/rms(l+r for l, r in x)
        level = 20*math.log10(rms(l for l, r in after)/rms(l for l, r in before))
        width = 20*math.log10(stereo(after)/stereo(before))
        assert abs(level) < 1.5 and abs(width) < 2, (level, width)
        print(f"{rate} Hz, {len(after)} frames, {hz:.2f} Hz: {start:+.2f} → {end:+.2f} cents; "
              f"level Δ {level:+.2f} dB, S/M Δ {width:+.2f} dB")
        s.send("new")


def controls(s):
    rate = 16000
    original = load(s, detune(rate), rate)
    def test(**settings):
        state, corrected = tune(s, **settings)
        assert all(state[k] == v for k, v in settings.items())
        result = errors(samples(corrected), rate, REFERENCE)
        s.send("undo")
        return result
    dry = errors(samples(original), rate, REFERENCE)
    natural = test()
    hard = test(**LOCK)
    half = test(**dict(LOCK, amount=.5))
    slow = test(**dict(LOCK, retune_ms=200))
    minor = test(**LOCK, scale="minor", root=1)
    major = test(**LOCK, scale="major", root=1)
    assert 5 < statistics.median(natural) < 14 and 11 < statistics.median(half) < 20
    assert statistics.mean(slow[:7]) - statistics.mean(hard[:7]) > 12
    assert abs(statistics.median(minor)-100) < 3 and major == hard
    print("Median cents (dry, default, half, lock, major, minor):",
          [round(statistics.median(x), 2) for x in (dry, natural, half, hard, major, minor)])
    s.send("new")
    original = load(s, detune(rate, -21, motion=lambda t: 25*math.sin(10*math.pi*t)), rate)
    dry = errors(samples(original), rate, REFERENCE)
    flat = test(**LOCK)
    keep = test(**dict(LOCK, vibrato=1))
    span = [statistics.pstdev(x) for x in (dry, keep, flat)]
    assert .75 < span[1]/span[0] < 1.2 and span[2] < 4, span
    assert abs(statistics.median(keep)) < 4 and max(map(abs, flat)) < 10
    print("5 Hz pitch movement SD in cents (dry, keep, lock):", [round(v, 2) for v in span])
    s.send("new")
    load(s, detune(rate, 33, motion=lambda t: 65*math.sin(10*math.pi*t)), rate)
    excursion = max(map(abs, test(**LOCK)))
    assert excursion < 12, excursion
    print(f"Wide vibrato crossing the nearest-note boundary: maximum locked error {excursion:.2f} cents")
    s.send("new")


def bypass(s, archive):
    rate = 16000
    voice = detune(rate)
    silent = [(0, 0)]*rate
    for frames, settings in [(silent, {}), (detune(rate, ratio=.4), {"voice_range":"high"}),
                             (detune(rate, ratio=2), {"voice_range":"low"})]:
        before = load(s, frames, rate)
        revision = s.generation
        job = s.command("stretch", mode="tune", **settings)
        assert wait(s, job["job"], "failed")["error"]
        assert s.generation == revision and s.saved()[1] == before
        s.send("new")
    for count in (16, 160, 320, 1600):
        at = 3207
        gap = voice[:at]+silent[:count]+voice[at+count:]
        raw = samples(load(s, gap, rate))
        changed = samples(tune(s, **LOCK)[1])
        assert changed != raw and raw[at-80:at+count+80] == changed[at-80:at+count+80]
        s.send("new")
    print("Silence and wrong ranges refused; 1, 10, 20 and 100 ms gaps and surrounding 5 ms exact")
    if archive:
        with zipfile.ZipFile(archive) as z:
            project = json.loads(z.read("Cadence Sessions/Switchyard Live/Switchyard Live.cadence"))
        noise = samples(project)
        before = load(s, noise, rate)
        job = s.command("stretch", mode="tune", **LOCK)
        wait(s, job["job"], "failed")
        assert s.saved()[1] == before
        s.send("new")
        splice = voice[:4000]+noise[16000:24000]+voice[4000:]
        raw = samples(load(s, splice, rate))
        changed = samples(tune(s, **LOCK)[1])
        assert raw[:4000] != changed[:4000] and raw[12000:] != changed[12000:]
        assert raw[4000:12000] == changed[4000:12000]
        print("Switchyard Live Doppler: refused alone, all 8000 unvoiced stereo frames unchanged in splice")
        s.send("new")


def history(s, agent):
    raw = [(l, -l) for l,r in detune(44100)]
    before = load(s, raw, 44100)
    clip = before["tracks"][-1]["clips"][0]["id"]
    for invalid in (dict(amount=0), dict(amount=1.1), dict(retune_ms=-1), dict(retune_ms=251),
                    dict(vibrato=1.1), dict(root=12), dict(voice_range="x"), dict(scale="modal"),
                    dict(restore=True), dict(seconds=.5), dict(bars=1), dict(semitones=0), dict(anchors=[])):
        s.command("stretch", mode="tune", ok=False, **invalid)
    s.command("stretch", mode="music", amount=.5, semitones=1, ok=False)
    s.send("edit", edits=[dict(op="clip", clip=clip, audio=dict(speed=.8))])
    s.command("stretch", mode="tune", ok=False)
    s.send("undo")
    if agent:
        args = [s.exe, "ctl", "stretch", f"clip={clip}", "mode=tune", "amount=1", "retune_ms=0",
                "vibrato=0", "--if-revision"]
        stale = subprocess.run([*args, str(s.generation-1)], env=s.env, capture_output=True, timeout=10)
        assert stale.returncode != 0
        start = json.loads(subprocess.check_output([*args, str(s.generation)], env=s.env, timeout=10))
        state = wait(s, start["data"]["job"])
        assert state["author"] == "agent"
    else:
        state = wait(s, s.command("stretch", clip=clip, mode="tune", **LOCK)["job"])
    assert "Tune" in state["undo"]["label"]
    saved, after = s.saved()
    audio = after["tracks"][-1]["clips"][0]["audio"]
    assert audio["original"]["linear_pitch"] is None
    assert all(l == -r for l, r in samples(after))
    s.command("stretch", mode="tune", ok=False)
    s.send("undo")
    assert s.saved()[1] == before
    other, _ = tune(s, amount=.25)
    assert other["version"] != state["version"]
    s.command("restore", version=state["version"])
    assert s.saved()[1] == after
    s.send("new")
    s.send("open", path=str(saved))
    assert s.saved()[1] == after
    job = s.command("stretch", clip=clip, seconds=.7)
    assert job["input_source"] == audio["source"]
    wait(s, job["job"])
    s.send("undo")
    assert s.saved()[1] == after
    s.send("redo")
    s.command("stretch", clip=clip, restore=True)
    assert s.saved()[1] == before
    print("Named Undo, alternate branch, reopen, anti-phase null, stretch of corrected media, Redo and Restore exact")
    s.send("new")
    track_print = s.root / "with-release.cadence"
    c = before["tracks"][-1]["clips"][0]
    c["audio"]["print_end"] = len(raw)-4410
    c["length"] = (len(raw)-4410)*before["bpm"]/(44100*60)
    track_print.write_text(json.dumps(before))
    s.send("open", path=str(track_print))
    s.command("stretch", mode="tune", clip=clip, ok=False)
    s.send("new")


def linked(s):
    rate = 8000
    load(s, detune(rate)+[(0,0)]*(31*rate), rate)
    clip = s.command("status")["selection"]["clip"]
    s.send("edit", edits=[dict(op="clip", clip=clip, length=31.4*112/60,
                               audio=dict(offset=.05, reverse=True, fade_in=.1))])
    _, before = s.saved()
    cache = set(s.media.iterdir())
    for event in ("cancel", "edit", "select"):
        job = s.command("stretch", clip=clip, mode="tune")["job"]
        if event == "cancel":
            s.command("cancel_stretch", job=job+1, ok=False)
            s.command("cancel_stretch", job=job)
        elif event == "edit":
            s.send("edit", edits=[dict(op="rename", name="Changed")])
        else:
            s.send("select", clip=2)
        wait(s, job, "cancelled")
        if event == "edit":
            s.send("undo")
        assert s.saved()[1] == before and set(s.media.iterdir()) == cache
    s.send("select", clip=clip)
    state, corrected = tune(s, **LOCK)
    assert state["voiced_seconds"] > .4
    disk = corrected["media"][-1]["sample"]["disk"]
    assert disk["frames"] == round(31.4*rate)
    data = (s.media/(disk["id"]+".wav")).read_bytes()[44:]
    assert not any(data[:30*rate*8])
    saved, _ = s.saved()
    s.send("new")
    s.send("open", path=str(saved))
    assert s.saved()[1] == corrected
    s.command("stretch", clip=clip, restore=True)
    assert s.saved()[1] == before
    print("Linked 31.4 s reverse trim: cancellation, selection/revision cleanup, silent prefix, reopen and restore")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio")
    parser.add_argument("--agent", action="store_true")
    parser.add_argument("--sessions", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="cadence-tune-") as root:
        studio = SilentStudio(args.studio, Path(root))
        try:
            accuracy(studio)
            controls(studio)
            bypass(studio, args.sessions)
            history(studio, args.agent)
            linked(studio)
        finally:
            studio.close()


if __name__ == "__main__":
    main()
