"""Exercise actual window requests against an isolated native studio with Low Tide."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

blood = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(blood / "studio/check"))
from control import Feed


def check(desk, root, original, presets):
    desk.wait(lambda m: m["kind"] == "pulse")
    track = original["tracks"][0]
    clip = track["clips"][0]
    note = clip["notes"][0]
    desk.send("select", track=track["id"], clip=clip["id"], notes=[note["id"]])
    mask = "1" + "0" * (len(clip["notes"]) - 1)
    desk.send("shift_notes", label="Move notes", clip=clip["id"], mask=mask, start=0, length=0, pitch=1)
    output = root / "Edited.cadence"
    desk.send("save_as", path=str(output))
    shifted = json.loads(output.read_bytes())
    notes = shifted["tracks"][0]["clips"][0]["notes"]
    moved = next(n for n in notes if n["id"] == note["id"])
    assert moved == dict(note, pitch=note["pitch"] + 1)
    assert [n for n in notes if n["id"] != note["id"]] == clip["notes"][1:]
    desk.send("undo")
    desk.send("save")
    assert json.loads(output.read_bytes()) == original
    print("Piano roll: shifted exactly one note and undid the move")

    sketch_edit = desk.send("command", command=dict(op="sketch", cells="C4 . G4:2", repeats=2, start=0))
    assert sketch_edit["data"]["committed"] and sketch_edit["data"]["undo"]["author"] == "you"
    desk.send("save")
    after = json.loads(output.read_bytes())
    sketch = after["tracks"][-1]
    assert sketch["name"] == "Sketch" and len(sketch["clips"][0]["notes"]) == 4
    assert sketch["patch"] == next(p["patch"] for p in presets if p["name"] == "Linen Tines")
    assert after["tracks"][:-1] == original["tracks"]
    desk.send("undo")
    desk.send("save")
    assert json.loads(output.read_bytes()) == original
    desk.send("redo")
    desk.send("save")
    assert json.loads(output.read_bytes()) == after
    desk.send("undo")
    print("Sketch: applied the actual preset with four notes; one Undo / Redo")

    bus = dict(op="add_bus", return_fx="reverb", tracks=[track["id"]])
    desk.send("edit", label="Make return", edits=[bus])
    desk.send("save")
    mixer = json.loads(output.read_bytes())
    send = mixer["tracks"][-1]
    assert send["inserts"][0]["kind"] == "reverb"
    assert send["id"] > max(n["id"] for n in sketch["clips"][0]["notes"])
    feedback = dict(op="output", track=send["id"], target=track["id"])
    generation = desk.generation
    desk.send("edit", edits=[dict(op="tempo", bpm=111), feedback], ok=False)
    assert desk.generation == generation
    desk.send("save")
    assert json.loads(output.read_bytes()) == mixer
    print("Mixer: new Reverb return, high-water ID, atomic feedback rejection")


def main(executable, source):
    os.umask(0o077)
    assets = blood / "catalog/assets"
    os.environ["CADENCE_CATALOG"] = str(assets)
    presets = json.loads((assets / "presets.json").read_bytes())
    with tempfile.TemporaryDirectory() as private:
        root = Path(private)
        path = root / "Low Tide.cadence"
        shutil.copyfile(source, path)
        desk = Feed(Path(executable).resolve(), root, path)
        try:
            check(desk, root, json.loads(path.read_bytes()), presets)
        finally:
            desk.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
