#!/usr/bin/env python3
"""Test descriptor-only local ingest with silence and both public input paths."""

import base64
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import wave

sys.dont_write_bytecode = True
from check import Studio


def fixture(root, rate, frames, channels):
    path = root / "test.wav"
    with wave.open(str(path), "wb") as dest:
        dest.setparams((channels, 2, rate, 0, "NONE", ""))
        dest.writeframes(bytes(frames * channels * 2))
    return path


def convert(src, dst, codec):
    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", src, "-map", "0:a:0",
                    "-c:a", codec, dst], check=True, timeout=15)


def test(desk):
    root = desk.root
    rate = 48000
    source = fixture(root, rate, 24000, 1)
    for codec, name in [("aac", "demo.MP4"), ("alac", "private.m4a"), ("pcm_s16le", "track.mov")]:
        path = desk.imports / name
        convert(source, path, codec)
        assert name in desk.agent("files")["imports"]
        before = desk.generation
        desk.send("import", path=str(path))
        assert desk.generation == before + 1
        sample = desk.saved()[1]["media"][-1]["sample"]
        assert sample["sample_rate"] == rate
        assert base64.b64decode(sample["pcm_f32le"]) == bytes(24000 * 8)
        desk.send("undo")
        desk.agent("import", name=name, sampler=True)
        track = desk.saved()[1]["tracks"][-1]
        assert track["patch"]["sample"] == sample
        assert not track["clips"][0]["notes"] and "audio" not in track["clips"][0]
        desk.send("undo")
        print(codec, "mono → paired silence, exact 24000 frames, editor and managed sampler")
    desk.agent("import", name="private.m4a", beat=4)
    before = desk.saved()[1]
    track = before["tracks"][-1]
    key = track["id"]
    original = track["clips"][0]["audio"]["source"]
    desk.agent("edit", label="Slice", edits=[dict(op="patch", track=key, patch=dict(instrument="chop"))])
    desk.agent("import", name="track.mov", beat=0, track=key)
    current = desk.saved()[1]["tracks"][-1]
    assert current["sample_source"] == original != current["clips"][0]["audio"]["source"]
    print("Earlier region keeps Chop pinned to its original source")
    (desk.imports / "linked.mov").symlink_to(path)
    (desk.imports / "broken.mp4").write_bytes(path.read_bytes()[:96])
    shutil.copyfile(source, desk.imports / "mismatch.m4a")
    convert(fixture(root, rate, 4800, 6), desk.imports / "surround.mov", "pcm_s16le")
    before = desk.generation
    for name in ("linked.mov", "broken.mp4", "mismatch.m4a", "surround.mov", "../track.mov",
                 "file:track.mov", "https://example.invalid/track.mp4"):
        desk.agent("import", False, name=name)
    long = desk.imports / "long.mov"
    convert(fixture(root, rate, rate * 3, 2), long, "pcm_s16le")
    existing = set(desk.media.iterdir())
    desk.agent("import", False, name=long.name, alongside=["broken.mp4"])
    assert set(desk.media.iterdir()) == existing and desk.agent("status")
    assert desk.generation == before
    desk.agent("import", name=long.name, sampler=True)
    saved, doc = desk.saved()
    slot = doc["tracks"][-1]["patch"]["sample"]["disk"]
    assert slot["frames"] == rate * 3
    linked = Path(str(saved) + ".media") / (slot["id"] + ".wav")
    assert linked.read_bytes()[44:] == bytes(8 * 3 * rate)
    print("Rejected links, paths, protocols, damaged/mismatched input and surround; stack cleanup and collected stereo OK")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        desk = Studio(Path(sys.argv[1]).resolve(), Path(tmp))
        try:
            test(desk)
        finally:
            desk.close()
