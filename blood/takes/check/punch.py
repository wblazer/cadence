#!/usr/bin/env python3
"""Record real device PCM against a private virtual ALSA file source."""

import base64
import json
import os
from pathlib import Path
import shutil
import socket
import struct
import subprocess
import sys
import tempfile

from stack import Desk


def verify_archive(path, rate=48000, frame=struct.pack("<ff", 0.25, -0.75)):
    data = path.read_bytes()
    size = len(data)-44
    assert size > 0 and size % 8 == 0
    assert data[:44] == struct.pack("<4sI8sIHHIIHH4sI", b"RIFF", size+36, b"WAVEfmt ",
                                    16, 3, 2, rate, rate*8, 8, 32, b"data", size)
    assert data[44:] == frame * (size//8)
    assert path.stat().st_mode & 0o777 == 0o600
    return size//8


class Punch(Desk):
    def __init__(self, exe, root, path, extra=None):
        self.channel, child = socket.socketpair()
        self.channel.settimeout(10)
        self.feed = self.channel.makefile("rb")
        config = root / "alsa.conf"
        config.write_text(f'''pcm.!default {{
            type file
            slave.pcm {{ type null }}
            file "/dev/null"
            infile "{root}/input.raw"
            format "raw"
        }}\n''')
        (root / "input.raw").write_bytes(struct.pack("<ff", 0.25, -0.75) * (48000 * 15))
        self.process = subprocess.Popen(
            [exe, "--blood"], cwd=root, stdin=child, stdout=child,
            env={**os.environ, **(extra or {}), "HOME": str(root), "CADENCE_HOME": str(root / "library"),
                 "CADENCE_SOCKET": str(root / "studio.sock"), "XDG_RUNTIME_DIR": str(root),
                 "CADENCE_BLOOD_SILENT": "0", "CADENCE_BLOOD_PROJECT": str(path),
                 "ALSA_CONFIG_PATH": str(config)})
        child.close()
        self.id = self.generation = 0
        self.snapshot = None


def exercise(d, root):
    d.pulse()
    before = d.generation
    d.comp("open", clip=153)
    d.comp("set", range=[1, 1.125], lead_in="off", cycle=False)
    d.send("comp", do="punch", ok=False)
    d.comp("set", range=[1, 1.5], lead_in="count")
    d.comp("punch")
    pulse = d.wait(lambda m: (m.get("comp") or {}).get("count_left", 0) > 0)
    print("count-in", pulse["comp"])
    pulse = d.wait(lambda m: (m.get("comp") or {}).get("seconds", 0) >= 0.1)
    assert pulse["comp"]["level"] == [0.25, 0.75]
    d.send("comp", do="keep", ok=False)
    sheet = d.wait(lambda m: m["kind"] == "comp" and m["lane_count"] == 3)
    assert sheet["changed"] and not sheet["can_undo"]
    print("single", sheet["note"], "peak", max(sheet["lanes"][2]["peaks"]))
    d.comp("set", range=[2, 2.5], lead_in="off", cycle=True)
    d.comp("punch")
    d.wait(lambda m: (m.get("comp") or {}).get("pass", 0) >= 3)
    sheet = d.comp("stop")
    assert sheet["lane_count"] >= 5
    print("cycle", sheet["note"])
    d.comp("set", range=[4, 4.5], lead_in="backing", cycle=False)
    d.comp("punch")
    d.wait(lambda m: (m.get("comp") or {}).get("seconds", 0) > 0.1)
    assert d.comp("aside")["lane_count"] == sheet["lane_count"]
    d.comp("revise", edit=dict(kind="pick", lane=4, start=2, end=2.5))
    assert d.generation == before
    d.comp("keep")
    assert d.generation == before+1
    path = root / "Punch.cadence"
    d.send("save_as", path=str(path))
    doc = json.loads(path.read_text())
    lead = next(c for t in doc["tracks"] for c in t["clips"] if c["id"] == 153)
    single, first, second = lead["takes"]["lanes"][2:5]
    assert single["audio"]["offset"] >= 1.95
    assert first["audio"]["source"] == second["audio"]["source"] != single["audio"]["source"]
    assert abs(second["audio"]["offset"] - first["audio"]["offset"] - 0.25) < 1e-8
    for item in [single, first]:
        media = next(m for m in doc["media"] if m["id"] == item["audio"]["source"])
        pcm = base64.b64decode(media["sample"]["pcm_f32le"])
        left, right = struct.unpack_from("<ff", pcm)
        assert abs(left - 0.25) < 1e-5 and abs(right + 0.75) < 1e-5
    archives = list((root / "library/imports").glob("take-*.wav"))
    assert len(archives) == 3
    for file in archives:
        print("archived float frames", verify_archive(file))
    d.send("undo")
    assert d.command("takes", clip=153)["lane_count"] == 2
    d.send("redo")
    d.send("open", path=str(path))
    assert d.command("takes", clip=153)["lane_count"] == sheet["lane_count"]
    print("one undo restores original · redo and reopen restore captured lanes")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path = root / "Salt Glass.cadence"
        shutil.copyfile(sys.argv[2], path)
        desk = Punch(Path(sys.argv[1]).resolve(), root, path)
        try:
            exercise(desk, root)
        finally:
            desk.close()
