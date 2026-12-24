#!/usr/bin/env python3
"""Compare whole-song PCM output through the editor wire to precomputed reference hashes."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
import time
import wave

sys.dont_write_bytecode = True
from control import Feed


def main(executable, sessions, catalog, oracle):
    os.umask(0o077)
    references = {}
    for line in Path(oracle).read_text().splitlines():
        match = re.fullmatch(r"PASS (.+)-(\d+) stereo_frames (\d+) pcm24_sha256 ([a-f0-9]{64})", line)
        if match:
            name, rate, frames, digest = match.groups()
            references[name] = int(rate), int(frames), digest
    with tempfile.TemporaryDirectory() as private:
        root = Path(private)
        shutil.copytree(sessions, root / "Sessions")
        shutil.copytree(catalog, root / "Factory")
        songs = json.loads((root / "Factory/songs.json").read_text())
        files = sorted((root / "Sessions").rglob("*.cadence")) + sorted(root / "Factory" / s["file"] for s in songs)
        assert len(files) == len(references) == 21
        desk = Feed(Path(executable).resolve(), root, files[0])
        desk.channel.settimeout(300)
        total = 0
        try:
            desk.pulse()
            for path in files:
                rate, frames, digest = references.pop(path.stem)
                desk.send("open", path=str(path))
                desk.pulse()
                assert desk.snapshot["path"] == str(path)
                target = root / "Export.wav"
                start = time.monotonic()
                desk.send("export", format="wav", sample_rate=rate, path=str(target))
                elapsed = time.monotonic() - start
                with wave.open(str(target), "rb") as wav:
                    assert (wav.getnchannels(), wav.getsampwidth(), wav.getframerate()) == (2, 3, rate)
                    assert wav.getnframes() == frames, (path.stem, wav.getnframes(), frames)
                    actual = hashlib.sha256(wav.readframes(frames)).hexdigest()
                    assert actual == digest, (path.stem, actual, digest)
                print(f"PASS {path.stem}-{rate} stereo_frames {frames} pcm24_sha256 {actual} time {elapsed:.3f}s", flush=True)
                total += frames
                target.unlink()
        finally:
            desk.close()
        assert not references
        print(f"{len(files)} complete WAV exports, {total:,} matching stereo PCM24 frames")


if __name__ == "__main__":
    main(*sys.argv[1:])
