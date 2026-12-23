#!/usr/bin/env python3
"""Exercise the production editor connection on a private copy of Salt Glass."""

import hashlib
import base64
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "studio/check"))
from control import Feed


class Desk(Feed):
    sheet = None

    def wait(self, matches):
        def observe(frame):
            if frame["kind"] == "comp":
                self.sheet = frame
            return matches(frame)

        return super().wait(observe)

    def comp(self, do, **fields):
        self.send("comp", do=do, **fields)
        return self.sheet

    def hear(self, **fields):
        self.comp("hear", **fields)
        peak = self.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["left"] > 0.001)
        print("audition", self.sheet["listening"], "beat", peak["beat"], "peak", peak["left"])
        self.comp("quiet")


def exercise(d, root):
    d.pulse()
    before = d.generation
    stack = d.command("takes", clip=153)
    assert stack["lane_count"] == 2 and stack["phrase_count"] == 4
    assert d.command("takes", clip=153, offset=1, limit=1)["next_offset"] == 2
    d.send("command", command=dict(op="takes", clip=153, limit=257), ok=False)
    opened = d.comp("open", clip=153)
    assert opened["bounds"] == [0, 24] and len(opened["regions"]) == 6
    for lane in [opened["lead"], *opened["lanes"]]:
        assert lane["online"] and len(lane["peaks"]) == 256 and max(lane["peaks"]) > 0.001
    print("opened", opened["name"], "lane peaks", [round(max(l["peaks"]), 4) for l in opened["lanes"]])
    d.comp("set", range=[5, 7], solo=True)
    d.hear(lane=0)
    d.hear(lane=2)
    d.hear()
    d.send("comp", do="set", range=[24, 25], ok=False)
    d.send("comp", do="revise", edit=dict(kind="add", take=153), ok=False)
    d.comp("revise", edit=dict(kind="pick", start=7, end=5, lane=2))
    d.comp("revise", edit=dict(kind="blend", ms=19))
    moved = d.comp("revise", edit=dict(kind="nudge", lane=2, ms=10))
    assert moved["changed"] and moved["can_undo"] and moved["lanes"][1]["start"] > 4
    undo = d.comp("undo")
    assert abs(undo["lanes"][1]["start"] - 4) < 1e-7
    assert d.command("takes", clip=153) == stack and d.generation == before
    d.send("comp", do="close", ok=False)
    added = d.comp("revise", edit=dict(kind="add", take=156, at=5, mute=True))
    assert added["lane_count"] == 3 and added["selected"] == 3
    assert not d.comp("keep")["open"]
    kept = d.command("takes", clip=153)
    assert d.generation == before + 1 and kept["blend_ms"] == 19
    assert kept["lanes"][2]["audio"]["source"] == 157
    assert abs(kept["lanes"][2]["visible"][0] - 5) < 1e-7
    d.send("undo")
    assert d.command("takes", clip=153) == stack
    d.send("redo")
    assert d.command("takes", clip=153) == kept
    dst = str(root / "Kept.cadence")
    d.send("save_as", path=dst)
    d.send("open", path=dst)
    assert d.command("takes", clip=153) == kept
    source = json.loads((root / "Salt Glass.cadence").read_text())
    doc = json.loads(Path(dst).read_text())
    assert doc["media"] == source["media"] and doc["conductor"] == source["conductor"]
    print("kept", kept["lane_count"], "lanes", kept["phrase_count"], "phrases · undo/redo/save/reopen intact")
    d.comp("open", clip=153)
    assert not d.comp("print")["open"]
    printed = root / "Print.cadence"
    d.send("save_as", path=str(printed))
    project = json.loads(printed.read_text())
    track = next(t for t in project["tracks"] if t["id"] == 152)
    lead, clip = track["clips"]
    assert lead["id"] == 153 and lead["muted"] and "takes" in lead
    assert not clip["muted"] and clip["name"] == "Glass flute · Print"
    source = next(m for m in project["media"] if m["id"] == clip["audio"]["source"])
    pcm = base64.b64decode(source["sample"]["pcm_f32le"])
    assert len(pcm) > 48000 * 8 * 8 and any(pcm)
    print("dry print", len(pcm) // 8, "frames", hashlib.sha256(pcm).hexdigest())
    d.send("undo")
    assert d.command("takes", clip=153) == kept
    print("virtual ALSA", hashlib.sha256((root / "stream.raw").read_bytes()).hexdigest())


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path = root / "Salt Glass.cadence"
        shutil.copyfile(sys.argv[2], path)
        desk = Desk(Path(sys.argv[1]).resolve(), root, path)
        try:
            exercise(desk, root)
        finally:
            desk.close()
