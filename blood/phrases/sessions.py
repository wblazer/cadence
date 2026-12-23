#!/usr/bin/env python3
"""Read full session copies, propose a shared pitch, Keep, save and Undo."""

import hashlib
import json
import os
from pathlib import Path
import sys

from check import session


def try_link(desk, original):
    clips = [c for t in original["tracks"] for c in t["clips"] if c.get("notes")]
    for beats in (None, 4, 2, 1):
        for clip in clips:
            if beats and beats*2 > clip["length"]:
                continue
            if beats and min(n["start"] for n in clip["notes"]) >= beats:
                continue
            args = {"clip": clip["id"]}
            if beats:
                args["beats"] = beats
            found = desk.command("phrases", **args)["found"]
            if found["repeats"] > 1:
                row = desk.command("phrase", action=dict(kind="link", **args))["phrases"][0]
                assert len(row["repeats"]) == found["repeats"]
                assert row["note_count"] == found["notes"]
                return row
    raise AssertionError("No repeat in this session")


def check_project(exe, source):
    with session(exe, source) as (root, desk):
        baseline = root / "before.cadence"
        desk.send("save_as", path=str(baseline))
        original = json.loads(baseline.read_bytes())
        link = try_link(desk, original)
        repeats = link["repeats"]
        before = desk.command("phrases", phrase=link["phrase"])
        notes = {n["id"]: n for t in original["tracks"] for c in t["clips"] for n in c.get("notes", [])}
        ids = [ident for r in repeats for ident in r["notes"] if ident]
        assert len(ids) == len(set(ids))
        assert all(ident in notes for ident in ids)
        slot = max(range(link["note_count"]), key=lambda k: sum(
            notes.get(r["notes"][k], {}).get("pitch") == link["shared"][k]["pitch"] for r in repeats))
        family = [r["notes"][slot] for r in repeats if r["notes"][slot]]
        old = link["shared"][slot]["pitch"]
        occupied = {n["pitch"] for n in notes.values()}
        pitch = min((p for p in range(128) if p not in occupied), key=lambda p: abs(old-p))
        receipt = desk.command("phrase", action=dict(kind="pitch", phrase=link["phrase"], note=family[0], pitch=pitch))
        affected = [ident for ident in family if notes[ident]["pitch"] == old]
        assert receipt["staged"] and receipt["repeats"] == len(affected)
        for ident in affected:
            notes[ident]["pitch"] = pitch
        desk.send("keep")
        kept = root / "kept.cadence"
        desk.send("save_as", path=str(kept))
        assert json.loads(kept.read_bytes()) == original
        desk.send("undo")
        assert desk.command("phrases", phrase=link["phrase"]) == before
        restored = root / "restored.cadence"
        desk.send("save_as", path=str(restored))
        assert restored.read_bytes() == baseline.read_bytes()
        print(f"{source.stem}: {len(affected)}/{len(repeats)} changed, {len(receipt['kept'])} protected, "
              f"restored {baseline.stat().st_size} bytes SHA256 {hashlib.sha256(baseline.read_bytes()).hexdigest()}", flush=True)


if __name__ == "__main__":
    os.umask(0o077)
    studio = Path(sys.argv[1]).resolve()
    projects = sorted(Path(sys.argv[2]).resolve().rglob("*.cadence"))
    assert projects
    for project in projects:
        check_project(studio, project)
    print(f"{len(projects)} sessions: full native files verified after Keep and Undo; links restored")
