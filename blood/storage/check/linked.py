"""Exercise real storage through the Blood studio protocol, with virtual audio only."""

import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

blood = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(blood / "studio/check"))
from control import Feed


def linked(desk, root, score):
    original = score.read_bytes()
    desk.wait(lambda m: m["kind"] == "pulse")
    desk.send("play")
    live = desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["left"] > 0.0001)
    print("Example.score sounding", live["beat"], live["left"])
    desk.send("pause")
    path = root / "first.cadence"
    desk.send("save_as", path=str(path))
    data = json.loads(path.read_bytes())
    notes = data["tracks"][0]["clips"][0]["notes"]
    note = next(n for n in notes if n["start"] == 21)
    assert len(notes) == 40 and note["pitch"] == 76
    edit = dict(op="note", clip=2, note=note["id"], pitch=73)
    desk.send("edit", label="Change pitch", edits=[edit])
    desk.wait(lambda _: b"D5 C#5!" in score.read_bytes())
    desk.send("undo")
    desk.wait(lambda _: score.read_bytes() == original)
    before = desk.generation
    score.write_bytes(original.replace(b"D5 E5!", b"D5 C5!"))
    desk.wait(lambda _: desk.generation > before)
    desk.send("save")
    note["pitch"] = 72
    assert data == json.loads(path.read_bytes())
    print("Studio -> score, Undo exact, score -> studio, saved project exact except pitch")
    with score.open("r+b") as previous:
        desk.send("edit", label="Delayed writer", edits=[edit])
        desk.wait(lambda _: b"D5 C#5!" in score.read_bytes())
        late = original.replace(b"D5 E5!", b"D5 A4!")
        previous.write(late)
        previous.truncate()
        previous.flush()
    desk.wait(lambda _: any(root.glob("Example.score.other-*.score")))
    assert next(root.glob("Example.score.other-*.score")).read_bytes() == late
    assert b"D5 C#5!" in score.read_bytes()
    print("Delayed competing write retained exactly beside the current score")
    desk.send("unlink_score")
    desk.send("new")
    ask = dict(op="sketch", cells="C4:1/2 G4:1/2 D5+B5!0.7 . G4<0.02", repeats=2, start=0)
    reply = desk.send("command", command=ask)
    assert reply["data"]["committed"] and reply["data"]["undo"]["notes_delta"] == 10
    target = root / "sketch.cadence"
    desk.send("save_as", path=str(target))
    notes = json.loads(target.read_bytes())["tracks"][-1]["clips"][0]["notes"]
    assert len(notes) == 10 and notes[-1]["start"] == 6.98
    print("Sketch committed: 10 notes including chord, repeat and nudge")
    target.write_bytes(b"outside change")
    desk.send("save", ok=False)
    assert target.read_bytes() == b"outside change"
    print("Competing native file preserved")


def catalog(desk, root, assets):
    for item in json.loads((assets / "songs.json").read_bytes()):
        desk.send("command", command={"op": "song", "name": item["name"]})
        out = root / item["file"]
        desk.send("save_as", path=str(out))
        assert json.loads(out.read_bytes()) == json.loads((assets / item["file"]).read_bytes())
        print("Factory exact", item["name"])


def project(desk, root, source):
    desk.send("open", path=str(source.resolve()))
    out = root / ("copy-" + source.name)
    desk.send("save_as", path=str(out))
    desk.send("open", path=str(out))
    assert source.read_bytes() == out.read_bytes()
    score = root / (source.stem + ".score")
    desk.send("link_score", path=str(score))
    desk.send("unlink_score")
    desk.send("open", path=str(score))
    reopened = root / ("reopened-" + source.name)
    desk.send("save_as", path=str(reopened))
    assert json.loads(source.read_bytes()) == json.loads(reopened.read_bytes())
    print("Native byte exact and linked project decoded exact", source.name)
    if source.stem in {"Copper Hour", "Kite String", "Returning Tide"}:
        expected = json.loads(source.read_bytes())
        before = desk.generation
        text = score.read_text()
        title = "song " + json.dumps(expected["name"], ensure_ascii=False)
        assert title in text
        expected["name"] = "Linked revision"
        score.write_text(text.replace(title, 'song "Linked revision"', 1))
        desk.wait(lambda _: desk.generation > before)
        desk.send("save")
        assert json.loads(reopened.read_bytes()) == expected
        print("Outside title edit preserved all other project fields", source.name)


def main():
    os.umask(0o077)
    assets = blood / "catalog/assets"
    os.environ["CADENCE_CATALOG"] = str(assets)
    with tempfile.TemporaryDirectory(prefix="linked-") as folder:
        root = Path(folder)
        score = root / "Example.score"
        shutil.copyfile(blood / "score/Example.score", score)
        desk = Feed(str(Path(sys.argv[1]).resolve()), root, score)
        try:
            linked(desk, root, score)
            catalog(desk, root, assets)
            for filename in sys.argv[2:]:
                project(desk, root, Path(filename))
        finally:
            desk.close()


if __name__ == "__main__":
    main()
