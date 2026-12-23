#!/usr/bin/env python3
"""Reopen disk-backed alternatives without borrowing media from another session."""

import os
from pathlib import Path
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "imports"))
from check import Studio, mono
from check_stretch import wait
from control import Feed


def capture(desk, root, name, clip):
    assert not desk.command("status").get("missing_media")
    peaks = desk.send("wave", clip=clip, bins=128)["data"]["peaks"]
    assert max(peaks) > .1
    path = root / f"{name}.wav"
    desk.send("export", path=str(path))
    return path.read_bytes(), peaks


def main(exe):
    os.umask(0o077)
    exe = Path(exe).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        s = Studio(str(exe), root)
        try:
            source = s.imports / "Reed.wav"
            mono(source, 33)
            s.agent("import", name=source.name)
            source.unlink()
            clip = s.command("status")["selection"]["clip"]
            saved, data = s.saved()
            base = s.command("versions")["current"]
            assert data["media"][0]["sample"]["disk"]
            s.command("checkpoint", name="Dry")
            first = wait(s, s.agent("stretch", seconds=34, semitones=3)["job"])["version"]
            up = capture(s, root, "Up", clip)
            s.send("save")
            s.command("undo")
            before = set(s.media.iterdir())
            second = wait(s, s.command("stretch", seconds=34, semitones=-3)["job"])["version"]
            down = capture(s, root, "Down", clip)
            assert up != down
            cache, = set(s.media.iterdir()) - before
            assert cache.is_file()
            s.send("undo")
            fork = s.command("edit", label="Title", edits=[dict(op="rename", name="Reed")])["version"]
            s.send("save")
            assert not (Path(str(saved) + ".media") / cache.name).exists()
        finally:
            s.close()
        for missing in (False, True):
            if missing:
                cache.unlink()
            d = Feed(exe, root, saved)
            try:
                d.pulse()
                tree = d.command("versions")
                assert tree["current"] == tree["saved"] == fork
                nodes = {v["version"]: v for v in tree["versions"]}
                assert nodes[base]["checkpoint"] == "Dry"
                assert set(nodes[base]["children"]) == {first, second, fork}
                assert nodes[first]["author"] == "agent" and nodes[second]["author"] == "you"
                d.command("restore", version=first)
                assert d.command("status")["selection"]["clip"] == clip
                assert capture(d, root, f"Restored-{missing}", clip) == up
                d.command("restore", version=second)
                if missing:
                    assert d.command("status")["missing_media"]
                    d.send("wave", clip=clip, bins=128, ok=False)
                    d.send("save", ok=False)
                    d.send("export", path=str(root / "Missing.wav"), ok=False)
                else:
                    assert capture(d, root, "From cache", clip) == down
                assert d.command("versions")["return_version"] == first
                d.command("restore", version=fork)
                assert not d.command("status").get("missing_media")
            finally:
                d.close()
        print("Disk import, Save, two 34-second stretch siblings and title fork: exact WAVs and peaks after restart; missing cache blocks save and export")


if __name__ == "__main__":
    main(*sys.argv[1:])
