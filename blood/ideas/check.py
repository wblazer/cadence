"""Exercise Ideas through the live studio window protocol in a temporary profile."""

import array
import json
import math
import os
from pathlib import Path
import shutil
import sys
import tempfile
import wave

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "studio/check"))
from control import Feed


def reject(desk, op, **args):
    revision = desk.generation
    msg = desk.send("command", ok=False, command=dict(op=op, **args))
    assert revision == desk.generation, msg


def history(desk, original, receipt):
    assert receipt["summary"] and receipt["beats"] > 0
    changed = desk.command("project")
    assert changed != original
    desk.command("undo")
    assert desk.command("project") == original
    desk.command("redo")
    assert desk.command("project") == changed
    desk.command("undo")
    assert desk.command("project") == original
    return changed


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
        song = history(desk, original, take)
        assert song["tracks"][:-1] == original["tracks"]
        clip = song["tracks"][-1]["clips"][0]
        assert clip["length"] == 16 and clip["name"] == "F#m D A E"
        assert all(48 <= n["pitch"] <= 70 for n in clip["notes"])
        print(take["summary"], "Undo and Redo OK")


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
    assert take["length"] == 62
    assert not desk.command("listen", start=46, beats=2)["analysis"]["silent"]
    song = history(desk, original, take)
    assert [t["id"] for t in song["tracks"] if t["clips"] and t["clips"][0]["muted"]] == auto["suggested"][0]["mute"]
    assert song["conductor"] != original["conductor"]
    assert song["loop_end"] == 62 and not song["looping"]
    assert song["tracks"][0]["clips"][0]["performance"]
    print(take["summary"], "mixed meters, late Listen, expression, mutes and Undo OK")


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
        desk.command("undo")
        assert desk.command("project") == original
        repeat = desk.command("idea", clip=2, **args)
        heard = desk.command("listen", start=0, beats=4)
        assert not heard["analysis"]["silent"]
        song = history(desk, original, repeat)
        assert song["tracks"][:-1] == original["tracks"]
        notes = lambda t: [(n["pitch"], n["start"], n["length"], n["velocity"]) for n in t["clips"][0]["notes"]]
        assert notes(answer) == notes(song["tracks"][-1])
        take = desk.command("idea", kind="next", clip=2, style=style, seed=2**64-1)
        assert take["start"] == 16 and take["beats"] == 16
        assert not take["created"]["tracks"]
        song = history(desk, original, take)
        for old, new in zip(original["tracks"], song["tracks"], strict=True):
            assert old["clips"] == new["clips"][:len(old["clips"])]
        print(repeat["summary"], "and", take["summary"], "OK")
    desk.send("new")
    blank = desk.command("project")
    for style, bpm in [("pocket", 98), ("drive", 126), ("drift", 84)]:
        assert desk.command("listen", beats=4)["analysis"]["silent"]
        take = desk.command("idea", kind="start", style=style, seed=33)
        assert len(take["created"]["tracks"]) == 3 and len(take["created"]["clips"]) == 3
        assert not desk.command("listen", beats=4)["analysis"]["silent"]
        song = history(desk, blank, take)
        assert song["bpm"] == bpm and song["length"] == 16
        assert len(song["tracks"]) == 4
        print(take["summary"], "only on empty project, exact Undo OK")


def guide(path, pitches, rate=24000):
    samples = array.array("h")
    for note in pitches:
        hz = 440 * 2 ** ((note - 69) / 12)
        for i in range(round(0.37 * rate)):
            t = i / rate
            phase = math.tau * hz * t
            envelope = max(0, min(1, (t - 0.025) * 40, (0.315 - t) * 25))
            samples.append(round(16000 * envelope * (math.sin(phase) + 0.16 * math.sin(2 * phase))) if note else 0)
    with wave.open(str(path), "wb") as f:
        f.setparams((1, 2, rate, 0, "NONE", ""))
        f.writeframes(samples.tobytes())


def melody(desk, root):
    reject(desk, "melody")
    guide(root / "Quiet.wav", [0])
    desk.send("import", path=str(root / "Quiet.wav"))
    reject(desk, "melody")
    pitches = [57, 60, 64, 67, 65, 62]
    guide(root / "Guide.wav", pitches)
    desk.send("import", path=str(root / "Guide.wav"), beat=4.125)
    clip = desk.pulse()["clip"]
    desk.command("edit", edits=[dict(op="duplicate_clip", clip=clip, start=12.125)])
    original = desk.command("project")
    before = desk.generation
    take = desk.command("melody", clip=clip)
    assert desk.generation == before + 1
    analysis = take["analysis"]
    assert analysis["source_clip"] == clip and analysis["pitches"] == pitches
    assert analysis["preset"] == "Sugar Reed" and not analysis["snap"]
    assert analysis["before_track_fx"] and analysis["confidence"] > 0.5
    assert 1 < analysis["voiced_seconds"] <= analysis["seconds"]
    song = desk.command("project")
    assert song["tracks"][-2]["clips"][0]["muted"]
    assert song["tracks"][-2]["clips"][1] == original["tracks"][-1]["clips"][1]
    notes = song["tracks"][-1]["clips"][0]["notes"]
    assert [n["id"] for n in notes] == take["created"]["notes"]
    span = dict(start=take["start"], beats=take["beats"])
    heard = desk.command("listen", **span)["analysis"]
    desk.command("undo")
    assert desk.command("project") == original
    levels = [desk.command("listen", **span)["analysis"], heard]
    assert all(not a["silent"] for a in levels) and levels[0]["rms_dbfs"] != levels[1]["rms_dbfs"]
    desk.command("select", clip=clip)
    light = desk.command("melody", snap=True)
    assert light["analysis"]["snap"] and light["analysis"]["pitches"] == pitches
    snapped = history(desk, original, light)["tracks"][-1]["clips"][0]["notes"]
    deltas = [abs(a["start"] - b["start"]) * 60 / original["bpm"] for a, b in zip(notes, snapped, strict=True)]
    assert 0 < max(deltas) <= 0.025001
    print("Melody:", pitches, "confidence", analysis["confidence"], "max snap seconds", max(deltas),
          "before/after RMS dBFS", [a["rms_dbfs"] for a in levels], "scoped mute, Undo and Redo OK")
    for action in [dict(action="select", clip=original["tracks"][-1]["clips"][1]["id"]),
                   dict(action="command", command=dict(op="edit", edits=[dict(op="tempo", bpm=113)]))]:
        desk.command("select", clip=clip)
        revision = desk.generation
        desk.id += 4
        packets = [dict(action="command", command=dict(op="melody")),
                   dict(action="pause"), dict(action="command", command=dict(op="melody")), action]
        ids = range(desk.id-3, desk.id+1)
        desk.channel.sendall("".join(json.dumps(dict(pkt, generation=revision, id=i)) + "\n"
                                     for i, pkt in zip(ids, packets, strict=True)).encode())
        replies = [desk.wait(lambda m: m.get("id") in ids) for _ in ids]
        assert [m["id"] for m in replies] == [ids[1], ids[2], ids[3], ids[0]], replies
        assert [m["ok"] for m in replies] == [True, False, True, False], replies
        assert "already running" in replies[1]["text"] and "changed" in replies[-1]["text"]
        if action["action"] == "command":
            assert desk.generation == revision+1
            desk.command("undo")
        else:
            assert desk.generation == revision
        assert desk.command("project") == original
    print("Melody: Pause before result, single job, changed selection and stale revision rejected OK")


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
            melody(desk, root)
        finally:
            desk.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
