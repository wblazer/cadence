#!/usr/bin/env python3
"""Work on an existing factory performance with the editor and a separate MCP client."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import wave

sys.dont_write_bytecode = True
from control import Feed


class Client:
    def __init__(self, exe, root):
        env = {**os.environ, "HOME": str(root), "XDG_RUNTIME_DIR": str(root),
               "CADENCE_HOME": str(root / "library"), "CADENCE_SOCKET": str(root / "studio.sock")}
        self.proc = subprocess.Popen([exe, "mcp"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.ident = 0
        self.rpc("initialize", {"protocolVersion": "2025-11-25"})
        self.rpc("notifications/initialized", {}, notify=True)

    def rpc(self, method, params, notify=False):
        msg = dict(jsonrpc="2.0", method=method, params=params)
        if not notify:
            self.ident += 1
            msg["id"] = self.ident
        self.proc.stdin.write(json.dumps(msg).encode() + b"\n")
        self.proc.stdin.flush()
        if not notify:
            reply = json.loads(self.proc.stdout.readline())
            assert reply.get("id") == self.ident and "result" in reply, reply
            return reply["result"]

    def call(self, op, ok=True, **fields):
        r = self.rpc("tools/call", {"name": "cadence_" + op, "arguments": fields})
        body = json.loads(r["content"][0]["text"])
        assert body["ok"] == ok and r["isError"] != ok, body
        return body

    def close(self):
        self.proc.stdin.close()
        assert self.proc.wait(timeout=10) == 0


def render(desk, path):
    desk.send("export", format="wav", sample_rate=48000, path=str(path),
              range="custom", start=0, end=8, tail="exact")
    with wave.open(str(path)) as f:
        pcm = f.readframes(f.getnframes())
        assert f.getnchannels() == 2 and f.getsampwidth() == 3 and any(pcm)
    return hashlib.sha256(pcm).hexdigest()


def exercise(exe, root, path):
    desk = Feed(exe, root, path)
    desk.channel.settimeout(90)
    client = None
    try:
        desk.pulse()
        client = Client(exe, root)
        initial = client.call("project")
        rev = initial["revision"]
        before = render(desk, root / "before.wav")
        catalog = client.call("production")["data"]
        library = desk.command("library")
        assert catalog["devices"] == library["devices"]
        assert catalog["chains"] == library["chains"]
        assert client.call("production", kind="alloy")["data"]["devices"][0]["kind"] == "alloy"
        print("Devices, presets and chains:", *(len(catalog[k]) for k in ("devices", "presets", "chains")))
        original = json.loads(path.read_text())
        drums = next(t["id"] for t in original["tracks"] if t["patch"]["instrument"] == "kit")
        target = next(t["id"] for t in original["tracks"] if t["patch"]["instrument"] == "lead")
        client.call("select", track=drums, panel="sound")
        sound = desk.wait(lambda m: m["kind"] == "pulse" and m["panel"] == "sound")
        client.call("select", track=target)
        track = desk.wait(lambda m: m["kind"] == "pulse" and m["track"] == target)
        assert sound["panel_serial"] > 0 and sound["panel_serial"] == track["panel_serial"]
        client.call("select", panel="grid", grid_fx=True)
        grid = desk.wait(lambda m: m["kind"] == "pulse" and m["panel"] == "grid")
        assert grid["grid_fx"] and grid["panel_serial"] == sound["panel_serial"] + 1
        assert grid["view_serial"] == sound["view_serial"] and grid["generation"] == rev
        client.call("select", panel="mix", track=drums)
        print("Agent panels directed independently of track changes, viewport and edit revision")
        sound = next(p["name"] for p in catalog["presets"] if p["patch"]["instrument"] == "alloy")
        plate = next(c["name"] for c in catalog["chains"] if c["effects"][0]["kind"] == "atrium")
        edits = [dict(op="preset", track=drums, name=sound),
                 dict(op="patch", track=drums, patch={"params": {"kick_hz": 51}}),
                 dict(op="chain", track=target, name=plate),
                 dict(op="insert", track=target, index=0, mix_curve=[dict(beat=0, value=.2), dict(beat=4, value=.5)]),
                 dict(op="insert", track=target, kind="bus_comp", params=dict(external=1)),
                 dict(op="duck", track=target, sidechain=dict(source=drums, depth_db=0)),
                 dict(op="insert", track=target, index=1, move_to=0),
                 dict(op="insert", track=None, kind="peak_limit", params=dict(ceiling_db=-1.2))]
        desk.send("preview", edits=edits)
        assert desk.pulse()["preview"] and desk.generation == rev
        client.call("edit", False, edits=edits, label="Blocked during gesture", if_revision=rev)
        desk.send("preview_end")
        bad = [*edits, dict(op="insert", track=target, index=0, params={"missing": 1})]
        client.call("edit", False, edits=bad, label="Reject all", if_revision=rev)
        assert client.call("project")["data"] == initial["data"]
        started = time.monotonic()
        change = client.call("edit", edits=edits, label="Lift the break", if_revision=rev)
        spent = time.monotonic() - started
        assert change["revision"] == rev + 1 and change["data"]["committed"]
        version = client.call("versions")["data"]["current"]
        desk.wait(lambda m: m["kind"] == "snapshot" and m["generation"] == rev+1)
        track = next(t for t in desk.snapshot["tracks"] if t["id"] == target)
        assert track["inserts"][1]["mix_curve"] == edits[3]["mix_curve"]
        assert track["inserts"][0]["params"]["external"] == 1
        assert desk.snapshot["inserts"][-1]["params"]["ceiling_db"] == -1.2
        client.call("edit", False, edits=edits, label="Stale", if_revision=rev)
        after = render(desk, root / "edited.wav")
        assert after != before
        bounce = desk.command("export", format="wav", preview=True)["bounce"]
        assert bounce["tail_frames"] == 14 * 48000
        desk.send("undo")
        assert client.call("project")["data"] == initial["data"]
        assert render(desk, root / "undo.wav") == before
        desk.send("edit", label="Alternate", edits=[dict(op="master", gain=.79)])
        alternate = desk.command("versions")["current"]
        desk.send("undo")
        desk.command("redo", version=version)
        assert alternate != version and render(desk, root / "redo.wav") == after
        desk.command("save_patch", track=drums, name="Break")
        desk.send("save_as", path=str(root / "edited.cadence"))
        saved = json.loads((root / "edited.cadence").read_bytes())
        assert [t["clips"] for t in saved["tracks"]] == [t["clips"] for t in original["tracks"]]
        desk.send("edit", label="Reset sound", edits=[dict(op="patch", track=drums, patch={"instrument": "kit"})])
        desk.command("recall_patch", track=drums, name="Break")
        assert render(desk, root / "recalled.wav") == after
        print(f"MCP batch {spent:.3f}s; editor preview, stale guard, bad batch rollback, one Undo, two branches, preset recall")
        print("PCM24 original", before, "processed", after)
        return after
    finally:
        if client is not None:
            client.close()
        desk.close()


def main():
    os.umask(0o077)
    exe = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        path = root / "source.cadence"
        shutil.copyfile(Path(os.environ["CADENCE_CATALOG"]) / "switchyard.cadence", path)
        rendered = exercise(exe, root, path)
        profile = root / "clean"
        profile.mkdir()
        desk = Feed(exe, profile, root / "edited.cadence")
        try:
            desk.pulse()
            assert render(desk, root / "reopened.wav") == rendered
            print("Exact stereo PCM after fresh-profile reopen; original clip content preserved")
        finally:
            desk.close()


if __name__ == "__main__":
    main()
