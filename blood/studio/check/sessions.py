#!/usr/bin/env python3
"""Open the real catalog and Studio Sessions through a private editor connection."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from control import Feed


def play(desk):
    desk.send("play")
    live = desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > 0.1)
    desk.send("stop")
    return max(live["left"], live["right"])


def check(desk, root, sessions):
    desk.pulse()
    assert desk.snapshot["name"] == "Apricot Radio" and not desk.snapshot["dirty"]
    library = desk.command("library")
    counts = {key: len(values) for key, values in library.items()}
    assert counts == dict(songs=6, presets=64, graphs=7, fx_graphs=4), counts
    print("Default Apricot Radio, catalog:", counts)
    for song in library["songs"]:
        desk.command("song", name=song["name"])
        desk.pulse()
        assert desk.snapshot["name"] == song["name"]
        assert desk.snapshot["track_count"] == song["tracks"]
        print("Factory:", song["name"], "startup peak", play(desk))
    documents = sorted(sessions.rglob("*.cadence"))
    assert len(documents) == 15, len(documents)
    waves = 0
    for i, path in enumerate(documents):
        original = json.loads(path.read_bytes())
        start = time.monotonic()
        desk.send("open", path=str(path))
        desk.pulse()
        elapsed = time.monotonic() - start
        frame = desk.snapshot
        assert frame["name"] == original["name"] and not frame["dirty"], path
        assert frame["track_count"] == len(original["tracks"]), path
        assert frame["path"] == str(path) and frame["generation"] == desk.generation, path
        peak = play(desk)
        for source in original.get("media", []):
            wave = desk.send("wave", source=source["id"], bins=67)["data"]
            assert len(wave["peaks"]) == 67 and wave["seconds"] > 0
            waves += 1
        copy = root / f"Session-{i}.cadence"
        desk.send("save_as", path=str(copy))
        assert copy.read_bytes() == path.read_bytes(), path
        print(f"{path.stem}: {len(original['tracks'])} tracks, open {elapsed:.3f}s, "
              f"startup peak {peak:.6f}, byte-identical save {copy.stat().st_size}")
    print("Standalone: 15 documents, 6 factory songs,", waves, "media waveform queries")


def main(executable, source):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as private:
        root = Path(private)
        sessions = root / "Sessions"
        shutil.copytree(source, sessions)
        desk = Feed(Path(executable).resolve(), root, None)
        desk.channel.settimeout(60)
        try:
            check(desk, root, sessions)
        finally:
            desk.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
