"""Window-wire checks in a disposable Linux guest. Use only the original calibration fixture."""

import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import zlib


class Desk:
    def __init__(self, exe, root):
        self.channel, child = socket.socketpair()
        self.channel.settimeout(60)
        self.stream = self.channel.makefile("rb")
        env = dict(HOME=str(root), CADENCE_HOME=str(root), CADENCE_SOCKET=str(root / "studio.sock"),
                   XDG_RUNTIME_DIR=str(root), ALSA_CONFIG_PATH=str(root / "alsa.conf"),
                   CADENCE_CATALOG=os.environ.get("CADENCE_CATALOG", ""))
        self.process = subprocess.Popen([exe, "--blood", "--silent", "--blank"], cwd=root,
                                        env=env, stdin=child, stdout=child)
        child.close()
        self.generation = self.serial = 0
        self.wait(lambda msg: msg["kind"] == "snapshot")

    def wait(self, accept):
        until = time.monotonic() + 90
        while time.monotonic() < until:
            line = self.stream.readline(4194306)
            assert line.endswith(b"\n"), (self.process.poll(), len(line))
            msg = json.loads(line)
            self.generation = max(self.generation, msg.get("generation", 0))
            if msg["kind"] == "notice" and not msg["ok"]:
                print("notice:", msg["text"])
            if accept(msg):
                return msg
        raise TimeoutError("No matching studio reply")

    def call(self, action, ok=True, **fields):
        self.serial += 1
        req = dict(action=action, id=self.serial, generation=self.generation)
        req.update(fields)
        self.channel.sendall(json.dumps(req).encode() + b"\n")
        msg = self.wait(lambda m: m.get("id") == self.serial)
        assert msg["ok"] == ok, str(msg)[:500]
        return msg.get("data") if ok else msg["text"]

    def command(self, op, ok=True, **fields):
        return self.call("command", ok=ok, command=dict(op=op, **fields))

    def close(self):
        self.channel.shutdown(socket.SHUT_WR)
        while self.stream.readline():
            pass
        self.stream.close()
        self.channel.close()
        assert self.process.wait(timeout=15) == 0


def exercise(exe, fixture, root, mode):
    (root / "alsa.conf").write_text("pcm.!default { type null }\n")
    desk = Desk(exe, root)
    found = desk.call("plugin", do="find", installed=False)
    assert not found["files"]
    path = Path(found["folder"]) / "Calibration.clap"
    shutil.copyfile(fixture, path)
    sha = hashlib.sha256(path.read_bytes()).hexdigest()
    assert desk.call("plugin", do="find")["files"] == [str(path)]
    review = desk.call("plugin", do="inspect", path=str(path))
    assert review == dict(path=str(path), sha256=sha, format="clap")
    bundle = path.parent / "Calibration.vst3"
    module = bundle / "Contents/x86_64-linux/Calibration.so"
    module.parent.mkdir(parents=True)
    module.symlink_to(path)
    desk.call("plugin", ok=False, do="inspect", path=str(bundle))
    module.unlink()
    shutil.copyfile(fixture, module)
    assert desk.call("plugin", do="inspect", path=str(bundle)) == dict(path=str(module), sha256=sha, format="vst3")
    desk.command("trust", ok=False, path=str(path), sha256=sha)
    desk.command("plugins", ok=False, id=4)
    desk.command("plugins", ok=False, offset=-1)
    desk.command("plugins", ok=False, limit=257)
    assert not (root / "approved-clap.json").exists()
    desk.call("plugin", ok=False, do="trust", path=str(path), sha256="0"*64)
    assert desk.command("plugins")["total"] == 0
    if mode == "unsupported":
        message = desk.call("plugin", ok=False, do="trust", path=str(path), sha256=sha)
        assert "Landlock" in message and not (root / "approved-clap.json").exists()
    else:
        authorized = desk.call("plugin", do="trust", path=str(path), sha256=sha)
        assert authorized["devices"] == 1
        desk.close()
        desk = Desk(exe, root)
        shelf = desk.command("plugins")
        assert shelf["total"] == 1 and str(path) not in json.dumps(shelf)
        identity = hashlib.sha256((sha + "dev.cadence.test.calibration").encode()).hexdigest()
        assert shelf["devices"][0]["id"] == identity
        partial = desk.command("plugins", id=identity, offset=1, limit=1)
        assert partial["params"][0]["id"] == 8 and partial["total"] == 2
        slot = partial["slot"]
        for param in [dict(id=7, value=4), dict(id=8, value=1.5), dict(id=8, value=1, motion=3), dict(id=99, value=1)]:
            desk.call("edit", ok=False, edits=[dict(op="plugin_rack", track=1, plugins=[dict(slot, params=[param])])])
        print("PASS explicit trust, persistent SHA identity, pagination, range/step/Motion/unknown control rejection")

    edits = [dict(op="clip", clip=2, length=8), dict(op="loop", start=0, end=8),
             dict(op="length", beats=8),
             dict(op="time_map", bpm=110, map=dict(tempos=[dict(beat=6, bpm=167, ramp=True)], meters=[])),
             dict(op="add_notes", clip=2, notes=[dict(start=0, length=1, pitch=62), dict(start=7, length=0.7, pitch=69)]),
             dict(op="add_bus", id=13, tracks=[1], name="Bus"),
             dict(op="add_bus", id=14, tracks=[1], name="Room", return_fx="reverb"),
             dict(op="add_track", id=15, name="Key"),
             dict(op="duck", track=1, sidechain=dict(source=15)),
             dict(op="duck", track=13, sidechain=dict(source=1)),
             dict(op="midi_route", track=1, clip=2, channel=3)]
    desk.call("edit", edits=edits)
    desk.command("print_track", ok=False, track=13)
    if mode != "unsupported":
        slot["params"] = [dict(id=7, value=.5)]
        rack = [dict(op="plugin_rack", track=1, plugins=[slot])]
        path.write_bytes(b"changed since approval")
        desk.call("edit", ok=False, edits=rack)
        desk.command("propose", ok=False, label="Changed", edits=rack)
        shutil.copyfile(fixture, path)
        desk.command("propose", label="Calibration", edits=rack)
        desk.command("keep")
        desk.call("command", ok=False, generation=desk.generation-1, command=dict(op="print_plugins", track=1))
        original = desk.command("project")
        clock = desk.command("conductor", beat=8)
        printed = desk.command("print_plugins", track=1)
        assert printed["tracks"][0]["muted"]
        target = printed["selection"]["track"]
        song = desk.command("project")
        assert song["tracks"][1]["id"] == target
        assert song["tracks"][1]["routing"] == original["tracks"][0]["routing"]
        assert song["tracks"][2]["routing"]["duck"]["source"] == target
        assert song["midi"]["clip"] == 2
        clip = desk.command("clip", clip=printed["selection"]["clip"])
        count = clip["media"]["frame_count"]
        assert count == math.ceil(clock["seconds"] * clip["media"]["sample_rate"])
        desk.command("undo")
        assert desk.command("project") == original
        print("PASS mapped native print", count, "frames, stale refusal, routing + detector transfer, MIDI pin, exact Undo")
        reference = root / "source.wav"
        desk.call("export", path=str(reference), format="wav", sample_rate=48000)
        assert reference.stat().st_size > 44
        for fault in (1, 2, 3):
            failed = dict(slot, params=[dict(id=8, value=fault)])
            desk.call("edit", edits=[dict(op="plugin_rack", track=1, plugins=[failed])])
            before = desk.generation
            error = desk.command("print_plugins", ok=False, track=1)
            assert "worker" in error.lower() and desk.generation == before
            if fault == 3:
                partial = root / "partial.wav"
                desk.call("export", ok=False, path=str(partial), format="wav", sample_rate=48000)
                assert not partial.exists()
            desk.command("undo")
            assert desk.command("project") == original
        print("PASS no commit on worker crash, timeout or NaN")
    original = desk.command("project")
    job = desk.command("print_track", track=1)
    desk.command("cancel_print", ok=False, job=job["job"]+1)
    cancelled = desk.command("cancel_print", job=job["job"])
    assert cancelled["state"] == "cancelled" and desk.command("project") == original
    job = desk.command("print_track", track=1)
    assert job["include_release"] and job["state"] == "rendering"
    progress = desk.wait(lambda m: m.get("task_id") == job["job"])
    assert progress["task"] == "print"
    desk.wait(lambda m: m["kind"] == "snapshot" and m["generation"] > job["revision"])
    song = desk.command("project")
    printed = song["tracks"][1]
    assert printed["print_source"] == 1 and song["tracks"][0]["muted"]
    assert desk.command("clip", clip=printed["clips"][0]["id"])["media"]["frame_count"] == job["frames"]
    desk.command("return_to_source", ok=False, track=printed["id"], source=15)
    if mode != "unsupported":
        result = root / "print.wav"
        desk.call("export", path=str(result), format="wav", sample_rate=48000)
        assert reference.read_bytes() == result.read_bytes()
        print("PASS source and printed WAV identical through release,", result.stat().st_size, "bytes; NaN export left no file")
        path.write_bytes(b"changed since approval")
        desk.command("return_to_source", ok=False, track=printed["id"], source=1)
        assert desk.command("project") == song
        shutil.copyfile(fixture, path)
    desk.command("return_to_source", track=printed["id"], source=1)
    restored = desk.command("project")
    assert not restored["tracks"][0]["muted"] and restored["tracks"][1]["muted"]
    assert restored["tracks"][2]["routing"]["duck"]["source"] == 1
    desk.command("undo")
    assert desk.command("project") == song
    desk.command("undo")
    assert desk.command("project") == original
    print("PASS async print", job["frames"], "frames including release, cancel, return, two exact Undos")
    if mode != "unsupported":
        desk.call("plugin", do="forget", device=identity)
        assert desk.command("plugins")["total"] == 0
        desk.command("print_plugins", ok=False, track=1)
        desk.command("listen", ok=False)
        assert desk.command("project") == original
        desk.call("edit", edits=[dict(op="plugin_rack", track=1, plugins=[])])
        desk.close()
        desk = Desk(exe, root)
        assert desk.command("plugins")["total"] == 0
        print("PASS revocation, settings retained, no unapproved offline print or Listen, clear and restart")
    else:
        desk.call("edit", edits=[dict(op="length", beats=96)])
        start = desk.command("print_track", track=1)
        desk.command("select", track=15)
        desk.wait(lambda m: m.get("kind") == "pulse" and not m.get("task"))
        assert not list((root / "media").iterdir())
        job = desk.command("print_track", track=1)
        assert job["job"] != start["job"] and job["frames"] > 48000 * 30
        desk.wait(lambda m: m["kind"] == "snapshot" and m["generation"] > job["revision"])
        destination = root / "print.cadence"
        desk.call("save_as", path=str(destination))
        doc = json.loads(destination.read_bytes())
        media = doc["media"][0]["sample"]["disk"]
        wave = Path(str(destination) + ".media") / (media["id"] + ".wav")
        data = wave.read_bytes()
        assert data[:4] == b"RIFF" and len(data) == 44+8*job["frames"] and zlib.crc32(data[44:]) == media["crc32"]
        desk.close()
        desk = Desk(exe, root)
        desk.call("open", path=str(destination))
        assert desk.command("project")["tracks"][1]["print_source"] == 1
        print("PASS cancelled disk print cleaned, managed WAV", job["frames"], "frames, CRC, save and reopen")
        missing = root / "missing.cadence"
        slots = [dict(id=str(i)*64, kind="effect", name="Unavailable", params=[dict(value=.5, id=7)]) for i in (1, 2)]
        original["tracks"][0]["plugins"] = slots
        missing.write_text(json.dumps(original, indent=2))
        desk.call("open", path=str(missing))
        assert desk.command("plugins")["tracks"][0]["status"] == "unavailable"
        slots = [dict(s, params=[dict(id=7, value=.5)], bypass=i == 0, wet=1.) for i, s in enumerate(slots)]
        desk.call("edit", ok=False, edits=[dict(op="plugin_rack", track=1, plugins=slots+[slots[1]])])
        desk.call("edit", ok=False, edits=[dict(op="plugin_rack", track=1, plugins=[dict(slots[0], id="3"*64)])])
        desk.call("edit", edits=[dict(op="plugin_rack", track=1, plugins=slots)])
        assert desk.command("project")["tracks"][0]["plugins"] == slots
        desk.command("undo")
        assert desk.command("project") == original
        print("PASS missing devices bypassed one at a time, no duplicate or new unapproved slot, exact Undo")
    desk.close()


if __name__ == "__main__":
    assert os.getuid() != 0 and len(sys.argv) == 4 and sys.argv[3] in ("guest", "unsupported")
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as directory:
        exercise(str(Path(sys.argv[1]).resolve()), Path(sys.argv[2]).resolve(), Path(directory), sys.argv[3])
