#!/usr/bin/env python3
"""Integration test. Runs the supplied Blood studio in an isolated, silent profile."""

import base64
import hashlib
import io
import json
import os
from pathlib import Path
import socket
import stat
import subprocess as sp
import sys
import tempfile
import time
import wave

EXE = str(Path(sys.argv[1]).resolve())


def ctl(*args, ok=True, stdin=None):
    run = sp.run([EXE, "ctl", *args], env=env, capture_output=True, input=stdin, timeout=10)
    assert (run.returncode == 0) == ok, (args, run.returncode, run.stderr[:400], run.stdout[:400])
    if ok:
        return json.loads(run.stdout)


class Mcp:
    def __init__(self):
        self.proc = sp.Popen([EXE, "mcp"], env=env, stdin=sp.PIPE, stdout=sp.PIPE)
        self.seq = 0

    def send(self, method, params=None, notify=False):
        msg = {"jsonrpc": "2.0", "method": method, "params": params or {}}
        if not notify:
            self.seq += 1
            msg["id"] = self.seq
        self.proc.stdin.write(json.dumps(msg).encode() + b"\n")
        self.proc.stdin.flush()

    def rpc(self, method, params=None, error=0):
        self.send(method, params)
        reply = json.loads(self.proc.stdout.readline())
        assert reply.get("id") == self.seq, reply
        if error:
            assert reply["error"]["code"] == error, reply
            return reply["error"]
        return reply["result"]

    def call(self, op, ok=True, **args):
        result = self.rpc("tools/call", {"name": f"cadence_{op}", "arguments": args})
        reply = json.loads(result["content"][0]["text"])
        assert result["isError"] != ok, (op, reply)
        if op != "describe":
            assert reply["ok"] == ok
        return reply

    def close(self):
        self.proc.stdin.close()
        assert self.proc.wait(timeout=5) == 0


def discovery(mcp):
    mcp.rpc("tools/list", error=-32600)
    key = "io.modelcontextprotocol/protocolVersion"
    modern = {"_meta": {key: "2026-07-28"}}
    assert mcp.rpc("server/discover", modern)["resultType"] == "complete"
    mcp.rpc("ping", {"_meta": {key: "bad"}}, error=-32022)
    assert mcp.rpc("initialize", {"protocolVersion": "2025-06-18"})["protocolVersion"] == "2025-06-18"
    mcp.send("notifications/initialized", notify=True)
    tools = {t["name"]: t for t in mcp.rpc("tools/list")["tools"]}
    assert tools["cadence_inspect"]["annotations"]["readOnlyHint"]
    assert not tools["cadence_keep"]["annotations"]["readOnlyHint"]
    assert "if_revision" in tools["cadence_propose"]["inputSchema"]["required"]
    mcp.rpc("tools/call", {"name": "cadence_approve_plugin"}, error=-32602)
    assert mcp.call("describe") == ctl("describe")
    assert mcp.call("describe", operation="track")["kind"] == "edit"
    assert mcp.call("describe", operation="cadence_track")["kind"] == "command"
    assert "Launch Cadence" in mcp.call("inspect", False)["error"]
    assert "if_revision" in mcp.call("keep", False)["error"]
    mcp.proc.stdin.write(b"x" * 1048577 + b"\n{\n")
    mcp.proc.stdin.flush()
    for code in [-32600, -32700]:
        assert json.loads(mcp.proc.stdout.readline())["error"]["code"] == code
    assert mcp.rpc("ping") == {}
    print("Offline discovery, versions, schema, disconnected client, size and syntax guards: OK")


def live(mcp):
    info = mcp.call("inspect")
    revision = info["revision"]
    assert info["data"]["selection"]["clip"] == 2
    assert not info["data"]["dirty"]
    mcp.call("inspect", False, op_override="keep")
    mcp.call("inspect", False, command={"op": "keep"})
    mcp.call("inspect", False, track=1, clip=2)
    mcp.call("inspect", False, clip=2, limit=0)
    mcp.call("open", False, name="../escape", if_revision=revision)
    mcp.call("edit", False, edits=[{"op": "tempo", "bpm": 123}, {"op": "master", "gain": 5}], if_revision=revision)
    assert mcp.call("inspect") == info
    assert ctl("conductor", "bar=5")["data"]["beat"] == 16
    notes = [{"pitch": p, "start": i, "length": 0.5} for i, p in enumerate([64, 67, 71, 76])]
    add = ctl("edit", "--label", "Phrase", "--if-revision", str(revision), "-",
              stdin=json.dumps([{"op": "add_notes", "clip": 2, "notes": notes}], indent=2).encode())
    first, second = add["data"]["created"]["notes"][:2]
    page = mcp.call("inspect", clip=2, offset=1, limit=2)["data"]
    assert page["total"] == 4 and page["next_offset"] == 3
    assert page["notes"][0][0] == second
    original = mcp.call("project")["data"]
    changes = [{"op": "transpose", "clip": 2, "notes": [first, second], "semitones": -12},
               {"op": "track", "track": 1, "pan": 0.25}]
    take = mcp.call("propose", label="Lower", edits=changes, if_revision=add["revision"])
    rev = take["revision"]
    assert take["data"]["review"]["title"] == "2 notes changed, plus mix", take
    b = mcp.call("variation", if_revision=rev)["data"]
    assert b["review"]["changed"] == ["notes", "mix"]
    assert b["review"]["settings"][0]["changes"] == ["pan center → R25"]
    assert [row["text"] for row in b["review"]["clips"][0]["rows"]] == ["E4 → E3", "G4 → G3"]
    assert mcp.call("inspect", clip=2)["data"]["notes"][0][3] == 52
    assert mcp.call("variation", clip=2, offset=1, limit=1)["data"]["review"]["clips"][0]["rows"][0]["note"] == second
    mcp.call("variation", False, clip=9999)
    mcp.call("propose", False, label="Overwrite", edits=changes, if_revision=rev)
    mcp.call("keep", False, if_revision=revision)
    assert ctl("compare", "side=a")["revision"] == rev
    assert mcp.call("variation")["data"]["review"] == b["review"]
    assert mcp.call("project")["data"] == original
    mcp.call("edit", False, edits=changes, if_revision=rev)
    kept = mcp.call("keep", if_revision=rev)
    entry = mcp.call("history")["data"]["edits"][0]
    assert entry["author"] == "agent" and entry["label"] == "Lower"
    assert mcp.call("inspect", clip=2)["data"]["notes"][0][3] == 52
    assert mcp.call("variation")["data"] is None
    assert "stale" in mcp.call("undo", False, if_revision=rev)["error"].lower()
    undone = mcp.call("undo", if_revision=kept["revision"])
    assert mcp.call("project")["data"] == original
    tempo = ctl("propose", "--label", "Slower", "--if-revision", str(undone["revision"]), "tempo", "bpm=90")
    assert tempo["data"]["review"]["lines"][0] == "Opening tempo 112 → 90 BPM"
    dropped = mcp.call("discard", if_revision=tempo["revision"])
    assert mcp.call("project")["data"] == original
    redo = mcp.call("redo", if_revision=dropped["revision"])
    assert mcp.call("inspect", clip=2)["data"]["notes"][0][3] == 52
    mcp.call("undo", if_revision=redo["revision"])
    assert mcp.call("project")["data"] == original
    print("MCP and CLI: atomic failure, paging, proposal, review, stale conflict, compare, Keep on A, Discard, Undo and Redo: OK")


def listen(mcp):
    info = mcp.call("inspect")
    mcp.call("listen", False, side="b")
    mcp.call("listen", False, start=-1)
    proposal = mcp.call("propose", label="Mute", if_revision=info["revision"],
                        edits=[{"op": "track", "track": 1, "muted": True}])
    revision = proposal["revision"]
    ask = dict(start=0, beats=4, if_revision=revision)
    a = mcp.call("listen", side="a", **ask)
    b = mcp.call("listen", side="b", **ask)
    for side, reply in [("a", a), ("b", b)]:
        assert reply["data"]["revision"] == reply["revision"] == revision
        assert reply["data"]["variation"] == {"side": side, "label": "Mute"}
        analysis = reply["data"]["analysis"]
        assert analysis["silent"] == (side == "b")
        assert analysis["frames"] == round(48000 * 60 * 4 / 112)
        assert analysis["clipped_samples"] == 0 and analysis["preview"] is None
        assert len(analysis["tracks"]) == 1
    assert a["data"]["analysis"]["tracks"][0]["rms_dbfs"] > -100
    assert mcp.call("inspect")["data"]["variation"]["side"] == "b"
    args = dict(name="cadence_listen", arguments=dict(**ask, side="a", audio=True))
    result = mcp.rpc("tools/call", args)
    text, audio = result["content"]
    assert text["type"] == "text" and "wav_base64" not in text["text"]
    assert audio["mimeType"] == "audio/wav" and audio["type"] == "audio"
    wav = base64.b64decode(audio["data"], validate=True)
    assert wav == sp.check_output([EXE, "ctl", "listen", "start=0", "beats=4", "side=a", "--wav"], env=env)
    with wave.open(io.BytesIO(wav)) as reader:
        assert reader.getframerate() == 24000 and reader.getnchannels() == 1 and reader.getsampwidth() == 2
        assert reader.getnframes() == (analysis["frames"] + 1) // 2
        assert any(reader.readframes(reader.getnframes()))
    mcp.rpc("initialize", {"protocolVersion": "2024-11-05"})
    assert mcp.rpc("tools/call", args)["isError"]
    mcp.rpc("initialize", {"protocolVersion": "2025-11-25"})
    mcp.call("discard", if_revision=revision)
    print(f"Offline A/B: {analysis['frames']} frames, side A audible, B silent; WAV {len(wav)} bytes, MCP and ctl sha256 {hashlib.sha256(wav).hexdigest()}")


with tempfile.TemporaryDirectory(prefix="cadence-agent-") as root:
    address = Path(root, "private", "live.sock")
    address.parent.mkdir(mode=0o700)
    env = dict(os.environ, HOME=root, XDG_RUNTIME_DIR=root, CADENCE_HOME=f"{root}/profile", CADENCE_SOCKET=str(address))
    ctl("inspect", ok=False)
    mcp = Mcp()
    try:
        discovery(mcp)
        with sp.Popen([EXE, "--serve", "--silent", "--blank"], env=env) as server:
            try:
                for _ in range(500):
                    if address.exists():
                        break
                    assert server.poll() is None
                    time.sleep(0.01)
                assert stat.S_IMODE(address.stat().st_mode) == 0o600
                with socket.socket(socket.AF_UNIX) as stream:
                    stream.settimeout(5)
                    stream.connect(str(address))
                    stream.sendall(b'{"command":{"op":"keep","op":"status"}}\n')
                    assert "Err" in json.loads(stream.recv(4096))
                live(mcp)
                listen(mcp)
            finally:
                server.terminate()
    finally:
        mcp.close()
