#!/usr/bin/env python3
"""Exercise the studio over its private transport with a copy of Low Tide."""

import array
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time


class Feed:
    def __init__(self, exe, root, path):
        self.channel, child = socket.socketpair()
        self.channel.settimeout(10)
        self.feed = self.channel.makefile("rb")
        config = root / "alsa.conf"
        config.write_text('pcm.!default { type file slave.pcm { type null } file "stream.raw" format "raw" }\n')
        self.process = subprocess.Popen(
            [exe, "--blood"], cwd=root, stdin=child, stdout=child,
            env={**os.environ, "HOME": str(root), "CADENCE_HOME": str(root / "library"),
                 "CADENCE_SOCKET": str(root / "studio.sock"), "XDG_RUNTIME_DIR": str(root),
                 "CADENCE_BLOOD_SILENT": "0", "CADENCE_BLOOD_PROJECT": str(path or ""),
                 "ALSA_CONFIG_PATH": str(config)})
        child.close()
        self.id = 0
        self.generation = 0
        self.snapshot = None

    def wait(self, matches):
        end = time.monotonic() + 15
        while time.monotonic() < end:
            frame = self.feed.readline(4194306)
            assert frame and frame.endswith(b"\n") and len(frame) <= 4194305, len(frame)
            msg = json.loads(frame)
            if msg["kind"] == "snapshot":
                self.snapshot = msg
            if msg["kind"] == "notice" and not msg["id"] and not msg["ok"]:
                print("notice:", msg["text"])
            self.generation = max(self.generation, msg.get("generation", 0))
            if matches(msg):
                return msg
        raise TimeoutError("Missing expected studio message")

    def send(self, action, ok=True, **kwargs):
        self.id += 1
        line = json.dumps(dict({"action": action, "id": self.id, "generation": self.generation}, **kwargs))
        self.channel.sendall(line[:9].encode())
        self.channel.sendall(line[9:].encode() + b"\n")
        msg = self.wait(lambda msg: msg.get("id") == self.id)
        assert msg["ok"] == ok, msg
        return msg

    def command(self, op, **fields):
        return self.send("command", command={"op": op, **fields})["data"]

    def pulse(self):
        return self.wait(lambda m: m["kind"] == "pulse" and m["generation"] == self.generation)

    def close(self):
        self.channel.shutdown(socket.SHUT_WR)
        try:
            while self.feed.readline():
                pass
            assert self.process.wait(timeout=5) == 0
        finally:
            self.feed.close()
            self.channel.close()
            if self.process.poll() is None:
                self.process.kill()
                self.process.wait()


def proposal(desk, original):
    a, b = original["tracks"][:2]
    clips = [t["clips"][0]["id"] for t in (a, b)]
    group = desk.command("select_clips", clips=clips, anchor=clips[1])
    assert group["clips"] == clips[::-1]
    assert not desk.command("view", start=8, beats=8)["follow"]
    assert desk.command("view", follow=True)["start"] == 0
    desk.send("select", track=a["id"])
    lift = desk.command("propose", label="Lift", edits=[dict(op="tempo_point", beat=11, bpm=147.5)])
    assert lift["cue"]["start"] == 7.5 and lift["cue"]["beats"] == 8.5, lift
    desk.command("cue", enabled=True)
    assert desk.pulse()["view"]["start"] == 7.5
    desk.send("discard")
    assert desk.pulse()["view"]["follow"]
    late = desk.command("propose", label="Late answer", edits=[dict(op="duplicate_clip", clip=clips[0], start=16)])
    assert late["cue"]["timeline_beats"] >= 32
    desk.send("seek", beat=24)
    assert desk.command("compare", side="a")["beat"] == 24
    desk.send("seek", beat=23)
    assert abs(desk.pulse()["beat"] - 23) < 0.01
    desk.send("discard")
    assert desk.pulse()["beat"] <= original["length"]
    desk.send("seek", beat=3)
    assert abs(desk.pulse()["beat"] - 3) < 0.01
    for commit in (False, True):
        take = desk.command("propose", label="Shift pan", edits=[dict(op="track", track=b["id"], pan=0.43)])
        assert take["side"] == "b" and take["cue"]["beats"] > 0
        desk.send("select", track=b["id"])
        cue = desk.command("cue", enabled=True)
        assert cue["comparison"]["active"] and cue["playing"]
        desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > cue["beat"])
        assert desk.command("compare", side="a")["side"] == "a"
        assert desk.pulse()["track"] == a["id"]
        desk.send("hear", side="b")
        assert desk.pulse()["track"] == b["id"]
        desk.send("hear", side="a")
        if commit:
            assert desk.command("keep")["kept"] == "Shift pan"
            assert desk.pulse()["track"] == b["id"]
            desk.send("undo")
        else:
            ended = desk.command("cue", enabled=False)
            assert not ended["playing"] and abs(ended["beat"] - 3) < 0.01
            assert desk.command("discard")["discarded"]
            assert desk.pulse()["track"] == a["id"]
        after = desk.pulse()
        assert not after["playing"] and abs(after["beat"] - 3) < 0.01
    desk.send("stop")
    desk.send("select", track=a["id"])
    print("Anchor and follow, conductor cue, late A/B clock, independent focus, Discard, Keep on A and paused restore: OK")


def check(desk, root, original):
    pulse = desk.pulse()
    assert desk.snapshot["generation"] == pulse["generation"]
    assert desk.snapshot["name"] == original["name"]
    assert [t["id"] for t in desk.snapshot["tracks"]] == [t["id"] for t in original["tracks"]]
    assert not pulse["silent"] and pulse["output"] == "streaming", pulse
    assert len(pulse["stereo"]) == len(original["tracks"]) * 2
    desk.send("play")
    live = desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > 0.1 and m["left"] > 0.001)
    print("Playback", live["beat"], "stereo peak", live["left"], live["right"], "channels", len(live["stereo"]))
    desk.send("pause", generation=1)
    desk.send("seek", beat=2)
    desk.wait(lambda m: m["kind"] == "pulse" and not m["playing"] and abs(m["beat"] - 2) < 0.01)
    desk.send("stop")
    desk.send("seek", ok=False, beat=-1)
    desk.send("select", track=999999, ok=False)
    proposal(desk, original)
    row = original["tracks"][0]
    rack = dict(op="plugin_rack", track=row["id"])
    desk.send("edit", edits=[dict(rack, plugins=[])])
    for value in (None, [{"id": "unknown"}]):
        desk.send("edit", ok=False, edits=[dict(rack, plugins=value)])
        desk.send("command", ok=False, command=dict(op="propose", label="Invalid", edits=[dict(rack, plugins=value)]))
    part = row["clips"][0]
    note = part["notes"][0]
    desk.send("select", track=row["id"], clip=part["id"], notes=[note["id"]])
    desk.wait(lambda m: m["kind"] == "pulse" and m["notes"] == [note["id"]])
    desk.send("preview", edits=[dict(op="track", track=row["id"], gain=0.2)])
    desk.wait(lambda m: m["kind"] == "pulse" and m["preview"])
    desk.send("preview_end")
    desk.wait(lambda m: m["kind"] == "pulse" and not m["preview"])
    generation = desk.generation
    edit = dict(op="note", clip=part["id"], note=note["id"], pitch=note["pitch"] + 1)
    desk.send("edit", label="Lift", edits=[edit])
    assert desk.generation == generation + 1
    late = desk.send("edit", generation=generation, edits=[edit], ok=False)
    assert late["stale"]
    desk.send("edit", edits=[dict(op="tempo", bpm=99), dict(op="track", track=999999, gain=0.1)], ok=False)
    assert desk.generation == generation + 1
    filename = root / "Edited.cadence"
    desk.send("save_as", path=str(filename))
    edited = json.loads(filename.read_bytes())
    assert edited["tracks"][0]["clips"][0]["notes"][0]["pitch"] == note["pitch"] + 1
    assert edited["bpm"] == original["bpm"]
    desk.send("undo")
    history = desk.send("command", command={"op": "history"})["data"]
    assert history["redo"]["label"] == "Lift"
    desk.send("save")
    assert json.loads(filename.read_bytes()) == original
    desk.send("redo")
    desk.send("save")
    assert json.loads(filename.read_bytes()) == edited
    desk.send("new")
    desk.send("open", path=str(filename))
    again = root / "Reopened.cadence"
    desk.send("save_as", path=str(again))
    assert again.read_bytes() == filename.read_bytes()
    print("Preview, selection, stale guard, atomic failure, edit, undo/redo, save, reopen", again.stat().st_size)
    desk.send("record", enabled=True)
    desk.send("audition", track=row["id"], pitch=69, velocity=0.6)
    time.sleep(0.14)
    desk.send("audition", track=row["id"], pitch=69, velocity=0)
    desk.send("record", enabled=False)
    desk.send("stop")
    desk.send("save")
    recorded = json.loads(again.read_bytes())
    notes = recorded["tracks"][0]["clips"][0]["notes"]
    assert len(notes) == len(part["notes"]) + 1
    assert any(n["pitch"] == 69 and n["length"] > 0 for n in notes)
    print("Recorded and saved", len(notes), "notes; generations advanced", desk.generation - generation)


def main(executable, source):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as private:
        root = Path(private)
        path = root / "Low Tide.cadence"
        shutil.copyfile(source, path)
        desk = Feed(Path(executable).resolve(), root, path)
        try:
            check(desk, root, json.loads(path.read_bytes()))
        finally:
            desk.close()
        samples = array.array("f", (root / "stream.raw").read_bytes())
        assert max(samples[::2]) > 0.001 and max(samples[1::2]) > 0.001
        assert not (root / "studio.sock").exists()
        print("Virtual ALSA:", len(samples) // 2, "stereo float frames; clean shutdown")


if __name__ == "__main__":
    main(*sys.argv[1:])
