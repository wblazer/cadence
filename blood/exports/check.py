#!/usr/bin/env python3
"""Exercise exports through the studio wire on a private copy of Low Tide."""
import json
import os
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import zipfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "studio/check"))
from control import Feed


def reject(desk, command):
    return desk.send("command", command=command, ok=False)


def check(desk, root, song):
    desk.pulse()
    clips = [t["clips"][0] for t in song["tracks"][:2]]
    ids = [c["id"] for c in clips]
    desk.command("select_clips", clips=ids, anchor=ids[1])
    for fmt, ext in [("flac", "flac"), ("stems", "zip"), ("midi", "mid")]:
        command = dict(op="export", name="Bounded", format=fmt, range="selection")
        chosen = root / f"export.{ext}"
        managed = root / f"library/exports/Bounded.{ext}"
        preview = desk.command(**command, preview=True)["bounce"]
        assert not chosen.exists() and not managed.exists()
        assert preview["start"] == min(c["start"] for c in clips)
        assert preview["end"] == max(c["start"] + c["length"] for c in clips)
        assert preview["selection_clips"] == 2 and preview["tail"] == "exact"
        reject(desk, dict(command, name="../escaped"))
        reject(desk, dict(command, preview=True, path=str(chosen)))
        assert desk.command(**command, preview=True, overwrite=True)["bounce"] == preview
        assert not chosen.exists() and not managed.exists()
        reject(desk, dict(command, preview=True, max_zip_bytes=1))
        reject(desk, dict(command, if_side="b"))
        if fmt == "stems":
            limit = preview["zip_upper_bytes"]
            reject(desk, dict(command, max_zip_bytes=limit-1))
            assert not managed.exists()
            command["max_zip_bytes"] = limit
        if fmt == "midi":
            reject(desk, dict(command, tail="release"))
        if fmt != "stems":
            reject(desk, dict(command, max_zip_bytes=1))
        receipt = desk.command(**command)
        assert receipt["bounce"] == preview and Path(receipt["path"]) == managed
        assert receipt["bytes"] == managed.stat().st_size
        before = managed.read_bytes()
        assert "already exists" in reject(desk, command)["text"]
        chosen.symlink_to(managed)
        desk.send("export", ok=False, path=str(chosen), overwrite=True)
        assert chosen.is_symlink() and managed.read_bytes() == before
        if fmt == "stems":
            assert len(before) <= limit
            with zipfile.ZipFile(managed) as z:
                assert z.testzip() is None
                data = json.loads(z.read("manifest.json"))
                assert data == receipt["manifest"] and data["frames"] == preview["frames"]
                assert any(t["reason"] == "routed_to_bus" for t in data["omitted"])
                assert data["tracks"] and data["returns"] and "Import.txt" in z.namelist()
                for member in [*data["tracks"], *data["returns"], data["reference"]]:
                    wave = z.read(member["file"])
                    stride = 6 if member["file"] == "Reference.wav" else 8
                    assert len(wave) == 68 + data["frames"] * stride
                    assert wave[:4] == b"RIFF" and wave[60:64] == b"data"
        elif fmt == "midi":
            assert preview["has_notes"] and preview["ppq"] == 960
            assert before[:4] == b"MThd" and struct.unpack_from(">H", before, 12)[0] == 960
            assert b"}CadenceTime:1:" in before
        else:
            assert before[:4] == b"fLaC"
            assert int.from_bytes(before[18:26], "big") & ((1 << 36)-1) == preview["frames"]
        print(fmt, "selection, receipt, path confinement, retired side guard and no-clobber: OK")
    before = desk.command("export", format="midi", range="loop", preview=True)["bounce"]
    desk.command("edit", label="Tempo test", edits=[dict(op="tempo", bpm=81)])
    plan = desk.command("export", format="midi", range="loop", preview=True)["bounce"]
    assert "side" not in plan and "variation" not in plan
    assert before["duration_seconds"] != plan["duration_seconds"]
    desk.send("undo")
    assert before == desk.command("export", format="midi", range="loop", preview=True)["bounce"]
    print("Loop conductor preview follows direct change and Undo: OK")
    for t in song["tracks"]:
        t["muted"] = True
    silent = root / "silent.cadence"
    silent.write_text(json.dumps(song))
    desk.send("open", path=str(silent))
    target = root / "previous.zip"
    target.write_bytes(b"original")
    desk.send("export", ok=False, path=str(target), overwrite=True, range="custom", start=0, end=1)
    assert target.read_bytes() == b"original" and not list(root.glob(".cadence-*"))
    print("All-silent archive rejected after render, original preserved: OK")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        path = folder / "song.cadence"
        shutil.copyfile(sys.argv[2], path)
        feed = Feed(str(Path(sys.argv[1]).resolve()), folder, path)
        try:
            check(feed, folder, json.loads(path.read_text()))
        finally:
            feed.close()
