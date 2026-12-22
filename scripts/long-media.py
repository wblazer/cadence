#!/usr/bin/env python3
import argparse
import filecmp
import math
import os
import runpy
import struct
import tempfile
import time
import wave
from contextlib import ExitStack
from pathlib import Path

Desktop = runpy.run_path(str(Path(__file__).with_name("native-test.py")))["Desktop"]


def fixture(path, seconds=210):
    rate = 48000
    phrase = bytearray()
    for i in range(rate * 4):
        time = i / rate
        beat = int(time * 2)
        hz = [220, 330, 370, 440, 185, 247, 330, 370][beat]
        env = math.sin(math.pi * ((time * 2) % 1)) ** 2
        env *= [1, 0.4, 0.7, 0.35, 0.8, 0.62, 0.55, 0.32][beat]
        phrase += struct.pack("<h", int(math.sin(math.tau * hz * time) * env * 19800))
    with wave.open(str(path), "wb") as wav:
        wav.setparams((1, 2, rate, 0, "NONE", "not compressed"))
        for i in range(seconds):
            start = i % 4 * rate * 2
            wav.writeframesraw(phrase[start:start+rate*2])


def exercise(d):
    home = Path(d.env["CADENCE_HOME"])
    assert d.folder in home.parents and Path(d.env["CADENCE_SOCKET"]).parent == d.folder
    imports = home / "imports"
    imports.mkdir(mode=0o700, parents=True)
    original = imports / "Copper dusk.wav"
    fixture(original)
    d.launch("--blank")
    state = d.query("import", d.revision, name=original.name)
    clip = state["selection"]["clip"]
    info = d.query("clip", clip=clip)["media"]
    assert info["frame_count"] == 10_080_000 and info["disk"]["online"]
    d.query("edit", d.revision, edits=[
        dict(op="rename", name="Copper dusk"),
        dict(op="split", clip=clip, beat=224),
        dict(op="clip", clip=clip, audio=dict(reverse=True, fade_in=.12)),
    ])
    p = d.query("project")
    assert len(p["media"]) == 1 and len(p["tracks"][-1]["clips"]) == 2
    late = 202 * p["bpm"] / 60
    d.query("view", start=0, beats=400)
    d.query("seek", beat=late)
    d.query("play")
    d.wait(lambda s: s["transport"]["beat"] > late + .4)
    d.shot("long-audio")
    d.query("pause")
    t = d.status()["transport"]
    assert max(t["master_peak"]) > .01
    assert t["media_late_frames"] == 0 and t["media_read_errors"] == 0
    heard = d.query("listen", start=late, beats=2, audio=True)
    assert not heard["analysis"]["silent"] and heard["wav_base64"]
    d.resize(740, 550)
    d.key("ctrl+shift+s")
    d.shot("save-with-media")
    d.key("Escape")
    saved = d.query("save", name="Copper dusk")
    path, folder = Path(saved["path"]), Path(saved["media_folder"])
    assert path.stat().st_size < 12000 and len(list(folder.iterdir())) == 1
    archive = folder / info["disk"]["file"]
    assert archive.stat().st_size == 44 + 8 * info["frame_count"]
    print("Live 10,080,000 frames:", path.stat().st_size, "JSON bytes,", archive.stat().st_size,
          "WAV bytes. Seek at 202s:", heard["analysis"]["peak_dbfs"], "dBFS, no late frames or read errors.")
    original.rename(imports / "Moved take.wav")
    next_path = path.with_name("Renamed.cadence")
    path.rename(next_path)
    folder = folder.rename(Path(str(next_path) + ".media"))
    d.query("new", d.revision)
    d.query("open", d.revision, name=next_path.name)
    reopened = d.query("project")
    assert reopened == p
    folder.rename(home / "Separated")
    offline = d.query("open", d.revision, name=next_path.name)
    assert len(offline["missing_media"]) == 1
    d.query("select", track=p["tracks"][-1]["id"], clip=clip, panel="notes")
    d.resize(540, 420)
    d.shot("missing-audio")
    d.click(375, 350)
    d.shot("relink")
    d.click(151, 337)
    d.wait(lambda s: "missing_media" not in s)
    assert d.query("project") == p
    d.query("undo", d.revision)
    assert len(d.status()["missing_media"]) == 1
    d.query("redo", d.revision)
    assert "missing_media" not in d.status()
    d.query("undo", d.revision)
    found = d.query("import", d.revision, name="Moved take.wav")
    assert "missing_media" not in found and d.query("project") == p
    fixed = d.query("save", name="Recovered")
    assert Path(fixed["media_folder"]).is_dir()
    print("Split, reverse, move and rename, missing source, relink, Undo, Redo and fresh collect: OK")


def take(d):
    imports = Path(d.env["CADENCE_HOME"]) / "imports"
    imports.mkdir(mode=0o700, parents=True)
    original = imports / "Practice.wav"
    fixture(original, 34)
    d.launch("--blank", "--input-fixture", original.name)
    d.query("seek", beat=4)
    d.key("ctrl+i")
    d.click(734, 498)
    d.shot("take-ready")
    assert d.status()["transport"]["audio_take"] is None and list(imports.iterdir()) == [original]
    d.click(801, 507)
    d.wait(lambda s: (s["transport"]["audio_take"] or {}).get("seconds", 0) > .25)
    time.sleep(30)
    d.shot("take-recording")
    take = d.status()["transport"]["audio_take"]
    assert take["seconds"] > 30
    if take["phase"] == "recording":
        d.key("space")
    state = d.wait(lambda s: (s["transport"]["audio_take"] or {}).get("phase") == "review")
    d.shot("take-review")
    status = state["transport"]["audio_take"]
    assert not status["interrupted"] and status["dropped_frames"] == 0
    archive, = set(imports.glob("*.wav")) - {original}
    frames = round(status["seconds"] * 48000)
    assert frames > 30 * 48000 and archive.stat().st_size == 44 + 8 * frames
    d.key("space")
    d.wait(lambda s: s["transport"]["playing"] and max(s["transport"]["master_peak"]) > .005)
    d.key("space")
    d.wait(lambda s: not s["transport"]["playing"])
    d.click(803, 495)
    state = d.wait(lambda s: len(s["tracks"]) == 2)
    assert state["tracks"][1]["clips"][0]["start"] == 4
    audio = d.query("clip", clip=state["selection"]["clip"])["media"]
    assert audio["frame_count"] == frames and audio["disk"]["online"]
    saved = d.query("save", name="Field recording")
    collected = Path(saved["media_folder"]) / audio["disk"]["file"]
    assert filecmp.cmp(archive, collected, shallow=False)
    d.query("new", d.revision)
    reopened = d.query("open", d.revision, name=Path(saved["path"]).name)
    assert "missing_media" not in reopened and len(reopened["tracks"]) == 2
    d.shot("take-reopened")
    print(f"Fixture through Start, review, audition and reopen: {frames} frames, archive = collected WAV")
    d.query("new", d.revision)
    d.key("ctrl+i")
    d.click(734, 498)
    time.sleep(.2)
    d.click(801, 507)
    d.wait(lambda s: (s["transport"]["audio_take"] or {}).get("seconds", 0) > .5)
    d.click(450, 495)
    state = d.wait(lambda s: s["transport"]["audio_take"] is None)
    assert len(state["tracks"]) == 1
    d.key("Escape")
    kept, = set(imports.glob("*.wav")) - {original, archive}
    assert kept.name in d.query("files")["imports"]
    recovered = d.query("import", d.revision, name=kept.name)
    check = d.query("clip", clip=recovered["selection"]["clip"])["media"]
    assert check["frame_count"] > 24000 and kept.stat().st_size == 44 + 8 * check["frame_count"]
    print("Set aside during recording left an intact, importable second take")


def main():
    parser = argparse.ArgumentParser(description="Synthetic long-take test in private Xvfb")
    parser.add_argument("binary", type=Path, nargs="?", default=Path("target/debug/cadence"))
    parser.add_argument("--output", type=Path, default=Path("target/long-media"))
    parser.add_argument("--take", action="store_true", help="Record a 30+ second synthetic take instead")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="cad-media-") as tmp, ExitStack() as stack:
        assert os.stat(tmp).st_mode & 0o077 == 0
        (take if args.take else exercise)(Desktop(args.binary, Path(tmp), args.output, stack))


if __name__ == "__main__":
    main()
