"""Exercise Ideas through the live studio window protocol in a temporary profile."""

import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "studio/check"))
from control import Feed


def reject(desk, op, **args):
    revision = desk.generation
    msg = desk.send("command", ok=False, command=dict(op=op, **args))
    assert revision == desk.generation, msg


def compare(desk, original, receipt):
    assert receipt["side"] == "b" and receipt["summary"] and receipt["beats"] > 0
    assert receipt["cue"]["beats"] > 0 and receipt["review"]["changed"]
    alternative = desk.command("project")
    assert alternative != original
    reject(desk, "chords", degrees=[1])
    desk.command("compare", side="a")
    assert desk.command("project") == original
    desk.command("compare", side="b")
    assert desk.command("project") == alternative
    desk.command("keep")
    assert desk.command("project") == alternative
    desk.command("undo")
    assert desk.command("project") == original
    return alternative


def chords(desk, original):
    revision = desk.generation
    palette = desk.command("chord_palette", key="F♯ minor", clip=2)
    assert palette["key"] == "F#m" and palette["suggested_key"] == "Dm"
    assert palette["chords"][0]["notes"] == ["F#", "A", "C#"]
    assert palette["suggested"] == [6, 6, 3, 6] and palette["basis"] == "clip"
    assert desk.command("chord_palette", key="Bb")["chords"][0]["notes"] == ["Bb", "D", "F"]
    reject(desk, "chord_palette", key="X#")
    reject(desk, "chords", degrees=[8])
    reject(desk, "chords", degrees=[], clip=2)
    assert desk.generation == revision and desk.command("project") == original
    for feel, expected in [("hold", 12), ("pulse", 36), ("ripple", 32)]:
        take = desk.command("chords", clip=2, key="F#m", degrees=[1, 6, 3, 7], feel=feel)
        assert len(take["created"]["notes"]) == expected
        song = compare(desk, original, take)
        assert song["tracks"][:-1] == original["tracks"]
        clip = song["tracks"][-1]["clips"][0]
        assert clip["length"] == 16 and clip["name"] == "F#m D A E"
        assert all(48 <= n["pitch"] <= 70 for n in clip["notes"])
        print(take["summary"], "A/B, Keep and Undo OK")


def form(desk, original):
    before = desk.generation
    auto = desk.command("form_chart")
    bars = desk.command("form_chart", bars=1)
    assert auto["shape"] == "Song arc" and len(auto["suggested"]) == 7
    assert auto["roles"] == ["Intro", "Groove", "Band", "Break", "Lift", "Return", "Coda"]
    assert [b["beats"] for b in bars["original"]] == [4, 3.5, 3.5, 3, 2]
    assert [s["notes"] for s in bars["sections"]] == [26, 25, 25, 23, 14]
    reject(desk, "form_chart", bars=0)
    for order in [[], bars["original"], [{"start": 0, "beats": 17}],
                  [{"start": 0, "beats": 4, "mute": [1, 1]}],
                  [{"start": 0, "beats": 4, "mute": bars["sections"][0]["layers"]}]]:
        reject(desk, "form", order=order)
    assert desk.generation == before
    take = desk.command("form", order=auto["suggested"])
    assert take["length"] == take["cue"]["timeline_beats"] == 62
    assert not desk.command("listen", side="b", start=46, beats=2)["analysis"]["silent"]
    song = compare(desk, original, take)
    assert [t["id"] for t in song["tracks"] if t["clips"] and t["clips"][0]["muted"]] == auto["suggested"][0]["mute"]
    assert song["conductor"] != original["conductor"]
    assert song["loop_end"] == 62 and not song["looping"]
    assert song["tracks"][0]["clips"][0]["performance"]
    print(take["summary"], "mixed meters, B-only late Listen, expression, mutes and Undo OK")


def ideas(desk, original):
    reject(desk, "idea", kind="start")
    reject(desk, "idea", kind="answer", clip=99999999)
    reject(desk, "idea", kind="next", seed=-1)
    reject(desk, "idea", kind="answer", style="unknown")
    for style in ["pocket", "drive", "drift"]:
        desk.command("select", clip=2)
        args = dict(kind="answer", style=style, seed=17)
        take = desk.command("idea", **args)
        assert len(take["created"]["tracks"]) == 1
        answer = desk.command("project")["tracks"][-1]
        assert answer["clips"][0]["name"] == "Reply"
        desk.command("discard")
        assert desk.command("project") == original
        repeat = desk.command("idea", clip=2, **args)
        heard = desk.command("listen", side="b", start=0, beats=4)
        assert not heard["analysis"]["silent"]
        song = compare(desk, original, repeat)
        assert song["tracks"][:-1] == original["tracks"]
        notes = lambda t: [(n["pitch"], n["start"], n["length"], n["velocity"]) for n in t["clips"][0]["notes"]]
        assert notes(answer) == notes(song["tracks"][-1])
        take = desk.command("idea", kind="next", clip=2, style=style, seed=2**64-1)
        assert take["start"] == 16 and take["beats"] == 16
        assert not take["created"]["tracks"]
        song = compare(desk, original, take)
        for old, new in zip(original["tracks"], song["tracks"], strict=True):
            assert old["clips"] == new["clips"][:len(old["clips"])]
        print(repeat["summary"], "and", take["summary"], "OK")
    desk.send("new")
    blank = desk.command("project")
    for style, bpm in [("pocket", 98), ("drive", 126), ("drift", 84)]:
        take = desk.command("idea", kind="start", style=style, seed=33)
        assert len(take["created"]["tracks"]) == 3 and len(take["created"]["clips"]) == 3
        assert not desk.command("listen", side="b", beats=4)["analysis"]["silent"]
        assert desk.command("listen", side="a", beats=4)["analysis"]["silent"]
        song = compare(desk, blank, take)
        assert song["bpm"] == bpm and song["length"] == 16
        assert len(song["tracks"]) == 4
        print(take["summary"], "only on empty project, exact Undo OK")


def main(exe, sessions):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        song = root / "Low Tide.cadence"
        shutil.copyfile(Path(sessions) / "Low Tide" / song.name, song)
        desk = Feed(Path(exe).resolve(), root, song)
        try:
            desk.pulse()
            original = desk.command("project")
            chords(desk, original)
            form(desk, original)
            ideas(desk, original)
        finally:
            desk.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
