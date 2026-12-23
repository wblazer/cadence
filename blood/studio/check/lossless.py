#!/usr/bin/env python3
"""Compare a file picker FLAC and a managed FLAC to the corresponding PCM24 WAV."""

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import wave

from control import Feed


def decode(path):
    return subprocess.check_output(["ffmpeg", "-loglevel", "error", "-i", path, "-f", "s24le", "-"])


def check(desk, root):
    desk.pulse()
    opts = dict(range="custom", start=1.25, end=5.5, sample_rate=44100, tail="release")
    plan = desk.command("export", preview=True, format="flac", **opts)["bounce"]
    assert plan["format"] == "flac" and plan["tail_frames"] and not list(root.rglob("*.flac"))
    flac = root / "mix.flac"
    wav = root / "mix.wav"
    desk.send("export", path=str(flac), format="wav", ok=False, **opts)
    desk.send("export", path=str(flac), **opts)
    desk.send("export", path=str(wav), **opts)
    with wave.open(str(wav), "rb") as f:
        assert (f.getnchannels(), f.getsampwidth(), f.getframerate(), f.getnframes()) == (2, 3, 44100, plan["frames"])
        pcm = f.readframes(f.getnframes())
    assert decode(flac) == pcm
    cmd = dict(op="export", name="Mix.flac", format="flac", **opts)
    desk.send("command", command=dict(cmd, name="../escape"), ok=False)
    desk.send("command", command=dict(cmd, if_side="b"), ok=False)
    entry = desk.send("command", command=cmd)["data"]
    managed = Path(entry["path"])
    assert managed == root / "library/exports/Mix.flac"
    assert managed.stat().st_size == entry["bytes"] and decode(managed) == pcm
    desk.send("command", command=cmd, ok=False)
    desk.send("export", path=str(flac), ok=False, **opts)
    link = root / "link.flac"
    link.symlink_to(flac)
    desk.send("export", path=str(link), overwrite=True, ok=False, **opts)
    assert link.is_symlink() and decode(flac) == pcm
    desk.send("export", path=str(flac), overwrite=True, **opts)
    assert decode(flac) == pcm
    print("Managed and chosen FLAC = WAV, 44100 Hz stereo PCM24 frames", plan["frames"],
          hashlib.sha256(pcm).hexdigest(), "side pin, no-clobber, symlink and overwrite OK")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        path = root / "song.cadence"
        shutil.copyfile(sys.argv[2], path)
        desk = Feed(str(Path(sys.argv[1]).resolve()), root, path)
        try:
            check(desk, root)
        finally:
            desk.close()
