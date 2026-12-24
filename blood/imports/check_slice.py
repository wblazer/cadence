#!/usr/bin/env python3
"""Exercise Slice in a private silent studio using the local Studio Sessions archive."""

import argparse
import hashlib
import io
import json
import math
import os
from pathlib import Path
import statistics
import struct
import subprocess
import tempfile
import time
import wave
import zipfile

from check_tune import SilentStudio


def f32(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]


def ctl(s, *args, ok=True):
    result = subprocess.run([s.exe, "ctl", *args], env=s.env, cwd=s.root, capture_output=True, timeout=20)
    assert (result.returncode == 0) == ok, (args, result.stderr[:300])
    if ok:
        return result.stdout if "--wav" in args else json.loads(result.stdout)


def load(s, data):
    path = s.root / "excerpt.wav"
    path.write_bytes(data)
    s.send("new")
    s.send("import", path=str(path), beat=1)
    return s.pulse()["clip"]


def trim(s, clip, first, last, rate, **options):
    length = (last-first)*s.pulse()["bpm"]/(60*rate)
    s.send("edit", edits=[dict(op="clip", clip=clip, length=length, audio=dict(offset=first/rate, **options))])


def bounds(data, frames, first=0, last=None):
    last = frames if last is None else last
    assert math.floor(f32(data["sample_start"])*frames) == first
    assert math.ceil(f32(data["sample_end"])*frames) == last
    marks = data["cuts"]
    assert 1 <= len(marks) <= 7 and len(marks)+1 == data["pads"]
    assert all(0 < m < 100 and m == f32(m) for m in marks)
    cuts = [first+round(m*(last-first)/100) for m in marks]
    assert all(a < b for a, b in zip([first]+cuts, cuts+[last]))
    return cuts


def reject(s, clip, reason, **options):
    before = s.command("status")["selection"], s.generation
    result = s.send("command", ok=False, command=dict(op="slice", clip=clip, **options))
    assert reason.lower() in result["text"].lower(), result
    assert before == (s.command("status")["selection"], s.generation)


def reference(s, archive):
    path = s.root / "Pocket Weather.cadence"
    path.write_bytes(archive.read("Cadence Sessions/Pocket Weather/Pocket Weather.cadence"))
    song = json.loads(path.read_bytes())
    s.send("open", path=str(path))
    kit = next(t for t in song["tracks"] if t["name"] == "Kick")
    dry = ctl(s, "listen", "start=0", "beats=10", "exact=true", "stereo=true",
              f"track={kit['id']}", "preview_strip=true", "--wav")

    def times(tracks):
        result = []
        for t in tracks:
            for c in t["clips"]:
                for note in c["notes"]:
                    beat = note["start"]+c["start"]
                    grid = round(beat*4)
                    if grid % 2 and abs(grid-beat*4) < .25:
                        beat += f32(song["swing"])*.15
                    result.append(round(beat*60/song["bpm"]*48000))
        return result

    mix = archive.read("Cadence Sessions/Pocket Weather/Pocket Weather.wav")
    for label, source, starts in [("Kick", dry, times([kit])), ("Mix", mix, times(song["tracks"][:3]))]:
        with wave.open(io.BytesIO(source)) as wav:
            assert (wav.getframerate(), wav.getsampwidth(), wav.getnchannels()) == (48000, 3, 2)
            n = wav.getnframes()
            pcm = wav.readframes(n)
        clip = load(s, source)
        cuts = bounds(s.command("slice", clip=clip), n)
        assert len(cuts) == 7
        leads = [min(starts, key=lambda t: abs(t-i))-i for i in cuts]
        assert all(0 < dt <= 480 for dt in leads), leads
        assert all(b-a >= 3360 for a, b in zip(cuts, cuts[1:]))
        equal = [round(n*i/8) for i in range(1, 8)]
        error = statistics.median(min(abs(t-i) for t in starts) for i in equal)
        assert error > 3*statistics.median(leads)

        def energy(i):
            return sum(int.from_bytes(pcm[k:k+3], "little", signed=True)**2
                       for k in range(6*(i-12), 6*(i+12), 3))

        delta = statistics.median(10*math.log10((1+energy(i))/(1+energy(i+dt+72)))
                                  for i, dt in zip(cuts, leads))
        assert delta < -6, delta
        print(f"{label}: seven leads {min(leads)/48:.2f}…{max(leads)/48:.2f} ms, "
              f"median |error| {statistics.median(leads)/48:.2f} vs equal {error/48:.2f} ms; "
              f"0.5 ms cut energy vs attack +1.5 ms {delta:.1f} dB")
    return dry, mix, times([kit])


def stereo(s, dry):
    with wave.open(io.BytesIO(dry)) as wav:
        left = wav.readframes(wav.getnframes())
    left = [int.from_bytes(left[i:i+3], "little", signed=True) >> 8 for i in range(0, len(left), 6)]
    expected = None
    for pair in ((1, 1), (1, -1), (0, 1), (1, 0)):
        data = io.BytesIO()
        with wave.open(data, "wb") as out:
            out.setparams((2, 2, 48000, 0, "NONE", ""))
            out.writeframes(b"".join(struct.pack("<hh", pair[0]*x, pair[1]*x) for x in left))
        clip = load(s, data.getvalue())
        cuts = bounds(s.command("slice", clip=clip), len(left))
        expected = expected or cuts
        assert cuts == expected, (pair, cuts, expected)
    print("Same seven boundaries with matching, inverted, right-only and left-only copies")


def roundtrip(s, dry):
    clip = load(s, dry)
    first, last = 12991, 249589
    trim(s, clip, first, last, 48000)
    with wave.open(io.BytesIO(dry)) as wav:
        n = wav.getnframes()
    _, original = s.saved()
    listen = ("listen", "start=1", "beats=4", "exact=true", "stereo=true", "--wav")
    before_audio = ctl(s, *listen)
    assert any(before_audio[44:])
    selection = s.command("status")["selection"]
    before = s.generation
    assert s.send("command", ok=False, generation=before-1, command=dict(op="slice", clip=clip))["stale"]
    for bad in [1, 9, 3.5, None, "2", False]:
        reject(s, clip, "pads", pads=bad)
    reject(s, clip, "only", path="not-accepted.wav")
    reject(s, original["tracks"][0]["clips"][0]["id"], "audio clip")
    ctl(s, "slice", f"clip={clip}", ok=False)
    ctl(s, "slice", f"clip={clip}", "--if-revision", str(before-1), ok=False)
    assert s.command("status")["selection"] == selection and s.generation == before
    reply = ctl(s, "slice", f"clip={clip}", "pads=5", "--if-revision", str(before))
    data = reply["data"]
    s.wait(lambda msg: msg.get("generation") == reply["revision"])
    assert data["pads"] == 5 and data["root"] == 60 and data["source_clip"] == clip
    assert data["undo"]["label"] == "Slice to Chop" and not data["created"]["notes"]
    bounds(data, n, first, last)
    after = s.command("status")["selection"]
    assert (after["track"], after["clip"]) == (data["track"], data["clip"])
    path, sliced = s.saved()
    track = sliced["tracks"][-1]
    patch = track["patch"]
    part, = track["clips"]
    assert sliced["tracks"][:-1] == original["tracks"] and sliced["media"] == original["media"]
    assert not part["notes"] and not part.get("performance") and not part.get("audio")
    assert part["start"] == original["tracks"][-1]["clips"][0]["start"]
    assert patch["instrument"] == "chop" and patch["sample"] == original["media"][0]["sample"]
    assert not track.get("sample_source") and patch["sample_start"] == data["sample_start"]
    assert patch["sample_end"] == data["sample_end"]
    params = patch["params"]
    assert (params["map"], params["root"], params["slices"]) == (1, 60, data["pads"])
    assert [params.get(f"cut_{i}", 0) for i in range(1, 8)] == data["cuts"]+[0]*3
    assert ctl(s, *listen) == before_audio
    empty = ctl(s, *listen, f"track={track['id']}", "preview_strip=true")
    assert len(empty) == len(before_audio) and not any(empty[44:])
    s.send("undo")
    assert s.command("status")["selection"] == selection and s.saved()[1] == original
    s.send("redo")
    assert s.command("status")["selection"] == after and s.saved()[1] == sliced
    s.send("new")
    s.send("open", path=str(path))
    assert s.saved()[1] == sliced
    print("Editor + CLI guards; exact trim and focus, dry descriptor, unchanged PCM, silent strip, Undo/Redo, reopen")


def negatives(s, dry, mix, archive):
    clip = load(s, dry)
    trim(s, clip, 0, 49000, 48000)
    limited = s.command("slice", clip=clip)
    assert limited["pads"] == 2, limited
    s.send("undo")
    trim(s, clip, 0, 4800, 48000)
    reject(s, clip, "120 ms")
    trim(s, clip, 0, 48000, 48000, reverse=True)
    reject(s, clip, "forward")
    trim(s, clip, 0, 48000, 48000, reverse=False, speed=1.25)
    reject(s, clip, "speed")
    clip = load(s, mix)
    trim(s, clip, 11*48000, 12*48000, 48000)
    reject(s, clip, "no clear")
    clip = load(s, archive.read("Cadence Sessions/Salt Glass/Takes/Brass.wav"))
    trim(s, clip, 120240, 125520, 24000)
    before = s.saved()[1]
    reject(s, clip, "no clear")
    assert s.saved()[1] == before
    part = before["tracks"][-1]["clips"][0]
    part["takes"] = dict(blend=.01, picks=[], lanes=[
        dict(name="Reference", audio=part["audio"], scale=1, origin=0, seconds=.22)])
    comp = s.root / "takes.cadence"
    comp.write_text(json.dumps(before))
    s.send("open", path=str(comp))
    reject(s, clip, "comp")
    print("Two hits → two pads, no filler; refused too-short, reverse, speed, comp, silence and brass sustain")


def linked(s, archive):
    path = s.root / "Kite String.mp3"
    path.write_bytes(archive.read("Cadence Sessions/Kite String/Kite String.mp3"))
    s.send("new")
    s.send("import", path=str(path))
    path.unlink()
    clip = s.pulse()["clip"]
    reject(s, clip, "120 seconds")
    trim(s, clip, 239999, 5999999, 48000)
    bound, original = s.saved()
    sample = original["media"][0]["sample"]
    disk = sample["disk"]
    name = disk["id"]+".wav"
    cache, media = s.media / name, Path(str(bound)+".media") / name
    moved = s.root / name
    media.rename(moved)
    hidden = cache.with_suffix(".hidden")
    cache.rename(hidden)
    reject(s, clip, "missing")
    hidden.rename(cache)
    moved.rename(media)
    with media.open("r+b") as f:
        f.seek(44)
        byte = f.read(1)
        f.seek(44)
        f.write(bytes([byte[0] ^ 1]))
        f.flush()
        reject(s, clip, "changed")
        f.seek(44)
        f.write(byte)
    start = time.monotonic()
    reply = ctl(s, "slice", f"clip={clip}", "--if-revision", str(s.generation))
    elapsed = time.monotonic()-start
    s.wait(lambda msg: msg.get("generation") == reply["revision"])
    data = reply["data"]
    cuts = bounds(data, disk["frames"], 239999, 5999999)
    saved, result = s.saved()
    assert result["tracks"][:-1] == original["tracks"]
    assert result["tracks"][-1]["patch"]["sample"] == sample
    assert [p.name for p in Path(str(saved)+".media").iterdir()] == [name]
    s.send("undo")
    assert s.saved()[1] == original
    s.send("redo")
    assert s.saved()[1] == result
    s.send("new")
    s.send("open", path=str(saved))
    assert s.saved()[1] == result
    s.send("undo")
    assert s.command("slice", clip=clip)["cuts"] == data["cuts"]
    print(f"Linked 120 s: {len(cuts)+1} pads in {elapsed:.3f} s incl CLI; missing + off-trim CRC "
          "failure with cache present, shared media, identical rescan after reopen")


def ramps(s, archive):
    song = s.root / "Copper Rain.cadence"
    song.write_bytes(archive.read("Cadence Sessions/Copper Rain/Copper Rain.cadence"))
    s.send("open", path=str(song))
    path = s.root / "Copper Rain.wav"
    path.write_bytes(archive.read("Cadence Sessions/Copper Rain/Copper Rain.wav"))
    s.send("import", path=str(path))
    clip = s.pulse()["clip"]
    s.send("edit", edits=[dict(op="clip", clip=clip, start=1, length=20, audio={"offset": .23})])
    clock = json.loads(song.read_bytes())
    elapsed = 0
    beat, bpm = 0, clock["bpm"]
    for point in clock["conductor"]["tempos"]:
        assert point["ramp"]
        slope = (point["bpm"]-bpm)/(point["beat"]-beat)
        a, b = max(1, beat), min(21, point["beat"])
        elapsed += 60*math.log((bpm+(b-beat)*slope)/(bpm+(a-beat)*slope))/slope
        beat, bpm = point["beat"], point["bpm"]
    with wave.open(str(path)) as wav:
        n = wav.getnframes()
    data = s.command("slice", clip=clip)
    bounds(data, n, round(.23*48000), round((.23+elapsed)*48000))
    print("Three tempo ramps: offset and end match independently integrated sample frames")


def rates(s, dry, starts):
    for rate in (8000, 16000, 44100, 96000, 192000):
        path = s.root / f"rate-{rate}.wav"
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", "pipe:0", "-ar", str(rate),
                        "-c:a", "pcm_s16le", str(path)], input=dry, check=True)
        with wave.open(str(path)) as wav:
            n = wav.getnframes()
        clip = load(s, path.read_bytes())
        cuts = bounds(s.command("slice", clip=clip), n)
        leads = [min(starts, key=lambda t: abs(t/48000-i/rate))/48-i*1000/rate for i in cuts]
        assert len(leads) == 7 and all(0 < dt < 10 for dt in leads)
        print(f"{rate} Hz: {min(leads):.2f}…{max(leads):.2f} ms before reference starts")


def movie(s, archive):
    s.send("new")
    path = s.imports / "video.mp4"
    path.write_bytes(archive.read("Cadence Sessions/Switchyard Live/switchyard-live.mp4"))
    reply = ctl(s, "import", f"name={path.name}", "--if-revision", str(s.generation))
    s.wait(lambda msg: msg.get("generation") == reply["revision"])
    path.unlink()
    clip, = reply["data"]["created"]["clips"]
    before = s.saved()[1]
    sample = before["media"][0]["sample"]
    cuts = bounds(s.command("slice", clip=clip), sample["disk"]["frames"])
    sliced = s.saved()[1]
    assert sliced["tracks"][-1]["patch"]["sample"] == sample
    assert sliced["tracks"][:-1] == before["tracks"]
    print(f"Switchyard Live: MP4 removed after managed import, {len(cuts)+1} pads, identical descriptor")


def large(s, archive):
    source = archive.read("Cadence Sessions/Kite String/Kite String.mp3")
    for rate in (192000, 180000):
        path = s.root / f"existing-{rate}.wav"
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", "pipe:0", "-ar", str(rate),
                        "-c:a", "pcm_s16le", str(path)], input=source, check=True)
        with wave.open(str(path)) as f:
            n = f.getnframes()
        s.send("new")
        s.send("import", path=str(path))
        clip = s.pulse()["clip"]
        if rate == 192000:
            assert n > 24000000
            trim(s, clip, 0, rate, rate)
            reject(s, clip, "24 million")
            continue
        trim(s, clip, 0, 12000001, rate)
        reject(s, clip, "12 million")
        representable = {math.floor(f32(i/n)*n) for i in range(n-2*rate-5, n-2*rate+105)}
        bad = next(i for i in range(n-2*rate, n-2*rate+100) if i not in representable)
        trim(s, clip, bad, n, rate)
        reject(s, clip, "exactly")
        trim(s, clip, n-12000000, n, rate)
        start = time.monotonic()
        data = s.command("slice", clip=clip)
        elapsed = time.monotonic()-start
        cuts = bounds(data, n, n-12000000, n)
        print(f"Long: {n:,} verified frames, last 12M sliced in {elapsed:.3f} s; "
              f"{len(cuts)} interior marks; refused unrepresentable start {bad}, over-limit source/trim")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("studio", type=Path)
    parser.add_argument("sessions", type=Path)
    parser.add_argument("--large", action="store_true", help="also exercise movie, rates and caps with local FFmpeg")
    args = parser.parse_args()
    assert hashlib.sha256(args.sessions.read_bytes()).hexdigest() == (
        "3c2b2397f041a43b9c48eb49861eb456935c55e7f17b8258092f04e9709d1edf")
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp, zipfile.ZipFile(args.sessions) as archive:
        s = SilentStudio(args.studio, Path(tmp))
        try:
            dry, mix, starts = reference(s, archive)
            stereo(s, dry)
            roundtrip(s, dry)
            negatives(s, dry, mix, archive)
            ramps(s, archive)
            linked(s, archive)
            if args.large:
                rates(s, dry, starts)
                movie(s, archive)
                large(s, archive)
        finally:
            s.close()


if __name__ == "__main__":
    main()
