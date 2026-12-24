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
    catalog = Path(os.environ["CADENCE_CATALOG"])
    songs = json.loads((catalog / "songs.json").read_text())
    templates = catalog / "templates.json"
    additional = json.loads(templates.read_text()) if templates.is_file() else []
    variants = catalog / "mixes.json"
    mixes = json.loads(variants.read_text()) if variants.is_file() else []
    presets = json.loads((catalog / "presets.json").read_text())
    production = desk.command("production")
    assert len(songs) == 6 and len(presets) == 64
    assert counts == dict(songs=6 + len(additional) + len(mixes), presets=64 + len(production["presets"]),
                          graphs=7, fx_graphs=4, devices=len(production["devices"]),
                          chains=len(production["chains"])), counts
    assert library["devices"] == production["devices"] and library["chains"] == production["chains"]
    assert [s["name"] for s in library["songs"]] == [s["name"] for s in songs + additional + mixes]
    assert [bool(s.get("template")) for s in library["songs"]] == [False] * 6 + [True] * len(additional) + [False] * len(mixes)
    assert [bool(s.get("mix")) for s in library["songs"]] == [False] * (6 + len(additional)) + [True] * len(mixes)
    for row, mix in zip(library["songs"][6 + len(additional):], mixes, strict=True):
        assert all(row[k] == mix[k] for k in ("origin", "category", "about"))
        assert row["origin"] in [s["name"] for s in songs]
    assert [p["name"] for p in library["presets"]] == [p["name"] for p in presets + production["presets"]]
    print("Default Apricot Radio, catalog:", counts)
    for song in library["songs"]:
        desk.command("song", name=song["name"])
        desk.pulse()
        assert desk.snapshot["name"] == song["name"]
        assert desk.snapshot["track_count"] == song["tracks"]
        assert not desk.snapshot["path"] and not desk.snapshot["dirty"]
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
    print("Standalone: 15 documents, 6 factory songs,", len(additional), "starters,", len(mixes), "mixes,", waves, "media waveform queries")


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
