#!/usr/bin/env python3
"""Place a virtual microphone take and an import on a prepared vocal strip."""

import base64
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

from punch import Punch, verify_archive


def exercise(desk, root):
    desk.pulse()
    before = desk.command("project")
    lead = next(t for t in before["tracks"] if t["name"] == "Lead vocal")
    assert lead["inserts"] and lead["routing"]["output"]
    desk.send("seek", beat=2)
    desk.wait(lambda m: m["kind"] == "pulse" and abs(m["beat"] - 2) < 0.001)
    revision = desk.generation
    desk.send("take", step="start")
    desk.wait(lambda m: (m.get("take") or {}).get("seconds", 0) >= .12)
    desk.send("take", step="stop")
    for invalid in (0, "1", 987654321):
        desk.send("take", step="keep", track=invalid, ok=False)
        assert desk.pulse()["take"]["phase"] == "review" and desk.generation == revision
    desk.send("take", step="keep", track=lead["id"])
    assert desk.generation == revision + 1
    focus = desk.pulse()
    assert focus["track"] == lead["id"] and focus["clip"] not in [c["id"] for c in lead["clips"]]
    wav, = (root / "library/imports").glob("take-*.wav")
    frames = verify_archive(wav)
    after = desk.command("project")
    sample, = after["media"]
    current = next(t for t in after["tracks"] if t["id"] == lead["id"])
    clip = next(c for c in current["clips"] if c["id"] == focus["clip"])
    assert clip["audio"]["source"] == sample["id"] and abs(clip["start"] - 2) < .001
    assert len(after["tracks"]) == len(before["tracks"])
    assert after["inserts"] == before["inserts"]
    desk.send("undo")
    assert desk.command("project") == before
    desk.send("redo")
    assert desk.command("project") == after
    target = root / "Kept.cadence"
    desk.send("save_as", path=str(target))
    saved = json.loads(target.read_text())
    stored, = saved["media"]
    assert base64.b64decode(stored["sample"]["pcm_f32le"]) == wav.read_bytes()[44:]
    saved_lead = next(t for t in saved["tracks"] if t["id"] == lead["id"])
    saved_lead["clips"].remove(clip)
    assert saved["tracks"] == json.loads((root / "Pop.cadence").read_text())["tracks"]
    desk.send("open", path=str(target))
    assert desk.command("project") == after
    desk.send("import", path=str(wav), track=lead["id"], beat=0)
    imported = desk.command("project")
    assert len(imported["tracks"]) == len(before["tracks"])
    again = next(t for t in imported["tracks"] if t["id"] == lead["id"])
    assert len(again["clips"]) == len(current["clips"]) + 1 and clip in again["clips"]
    desk.send("undo")
    assert desk.command("project") == after
    print(f"Lead vocal: {frames} stereo frames at beat 2, original clip, routing, inserts and master intact")
    print("Bad targets kept review open; Keep and import each undo once; Redo and reopen verified")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source = root / "Pop.cadence"
        shutil.copyfile(Path(os.environ["CADENCE_CATALOG"]) / "starter-pop.cadence", source)
        studio = Punch(Path(sys.argv[1]).resolve(), root, source)
        try:
            exercise(studio, root)
        finally:
            studio.close()
