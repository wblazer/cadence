#!/usr/bin/env python3
"""Transport regression check for long calls, lost replies and request limits.

python3 -B blood/agent/check_transport.py /absolute/path/to/cadence-studio [--long]

Uses a scripted socket peer and a silent private studio. --long also waits out
the ordinary 185 s reply window on a delayed export reply.
"""

import json
import os
from pathlib import Path
import socket
import subprocess as sp
import sys
import tempfile
import threading
import time

EXE = str(Path(sys.argv[1]).resolve())
LONG = sys.argv[2:] == ["--long"]


def run(env, *args, stdin=None, timeout=30):
    return sp.run([EXE, "ctl", *args], env=env, capture_output=True, input=stdin, timeout=timeout)


class Peer:
    """A stand-in studio that reads one request, then follows a script."""

    def __init__(self, path, script, rcvbuf=0):
        self.path, self.script, self.request = path, script, b""
        self.server = socket.socket(socket.AF_UNIX)
        if rcvbuf:
            self.server.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, rcvbuf)
        self.server.bind(str(path))
        self.server.listen(1)
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self):
        conn, _ = self.server.accept()
        with conn:
            if self.script[0] == "stall":
                time.sleep(self.script[1])
                return
            while not self.request.endswith(b"\n"):
                chunk = conn.recv(65536)
                if not chunk:
                    return
                self.request += chunk
            if self.script[0] == "reply":
                time.sleep(self.script[1])
                try:
                    conn.sendall(json.dumps({"Ok": {"ok": True, "revision": 7, "data": {"late": True}, "error": None}}).encode() + b"\n")
                except BrokenPipeError:
                    pass

    def close(self):
        self.thread.join(timeout=5)
        self.server.close()
        self.path.unlink(missing_ok=True)


def scripted(root):
    path = Path(root, "peer", "studio.sock")
    path.parent.mkdir(mode=0o700)
    env = dict(os.environ, HOME=root, CADENCE_SOCKET=str(path))
    cases = [
        (["export", "name=On Purpose", "--if-revision", "7"], "Export reply lost. Check files → exports for On Purpose.wav before printing again"),
        (["export", "format=stems", "name=Mix", "--if-revision", "7"], "Check files → exports for Mix.zip"),
        (["export", "--if-revision", "7"], "for the song name + .wav"),
        (["listen", "master_only=true"], "Listen reply lost. Listen changes nothing"),
        (["edit", "--if-revision", "7", "tempo", "bpm=120"], "Studio reply lost; check the live revision before retrying any edit"),
        (["export", "preview=true", "--if-revision", "7"], "Studio reply lost; check the live revision"),
    ]
    for args, expected in cases:
        peer = Peer(path, ("drop",))
        result = run(env, *args)
        peer.close()
        assert peer.request.endswith(b"\n"), args
        assert result.returncode == 1 and expected in result.stderr.decode(), (args, result.stderr)
        print(f"Dropped {args[0]} reply: {result.stderr.decode().strip()}")
    peer = Peer(path, ("drop",))
    mcp = sp.Popen([EXE, "mcp"], env=env, stdin=sp.PIPE, stdout=sp.PIPE)
    for msg in [dict(id=1, method="initialize", params=dict(protocolVersion="2025-11-25")),
                dict(id=2, method="tools/call", params=dict(name="cadence_export", arguments=dict(name="Radio", format="mp3", if_revision=7)))]:
        mcp.stdin.write(json.dumps(dict(jsonrpc="2.0", **msg)).encode() + b"\n")
    mcp.stdin.flush()
    json.loads(mcp.stdout.readline())
    reply = json.loads(mcp.stdout.readline())
    mcp.stdin.close()
    assert mcp.wait(timeout=5) == 0
    peer.close()
    text = json.loads(reply["result"]["content"][0]["text"])
    assert reply["id"] == 2 and reply["result"]["isError"] and "exports for Radio.mp3" in text["error"], reply
    print(f"MCP dropped export reply keeps id 2: {text['error']}")
    rows = [{"id": 10 + i, "start": i * 0.25, "pitch": 60, "length": 0.25, "velocity": 0.8} for i in range(11000)]
    big = json.dumps([{"op": "add_clip", "track": 1, "id": 9, "name": "Big", "start": 0, "length": 2750, "notes": rows}])
    peer = Peer(path, ("stall", 30), rcvbuf=4096)
    started = time.time()
    result = run(env, "edit", "--if-revision", "7", "--label", "Big", "-", stdin=big.encode())
    elapsed = time.time() - started
    peer.close()
    assert result.returncode == 1 and b"request not sent, nothing changed" in result.stderr, result.stderr
    assert 4.5 < elapsed < 15, elapsed
    print(f"Unread request gave up after {elapsed:.1f} s: {result.stderr.decode().strip()}")
    if LONG:
        peer = Peer(path, ("reply", 200))
        started = time.time()
        result = run(env, "export", "name=Slow", "--if-revision", "7", timeout=400)
        peer.close()
        assert result.returncode == 0 and json.loads(result.stdout)["data"]["late"], result
        print(f"Export reply after {time.time() - started:.0f} s (past the 185 s window) was delivered")
        peer = Peer(path, ("reply", 200))
        started = time.time()
        result = run(env, "edit", "--if-revision", "7", "tempo", "bpm=120", timeout=400)
        peer.close()
        assert result.returncode == 1 and b"Studio reply lost" in result.stderr, result
        print(f"Ordinary edit still stops waiting after {time.time() - started:.0f} s")


def studio(root):
    address = Path(root, "private", "live.sock")
    address.parent.mkdir(mode=0o700)
    env = dict(os.environ, HOME=root, XDG_RUNTIME_DIR=root, CADENCE_HOME=f"{root}/profile", CADENCE_SOCKET=str(address))
    env.pop("CADENCE_BLOOD_PROJECT", None)

    def call(cmd):
        result = run(env, "-", stdin=json.dumps(cmd).encode(), timeout=600)
        return result.returncode, result.stdout.decode(), result.stderr.decode()

    def revision():
        return json.loads(call({"op": "inspect"})[1])["revision"]

    with sp.Popen([EXE, "--serve", "--silent", "--blank"], env=env) as server:
        try:
            for _ in range(500):
                with socket.socket(socket.AF_UNIX) as probe:
                    if probe.connect_ex(str(address)) == 0:
                        break
                time.sleep(0.01)
            else:
                raise TimeoutError("Studio did not accept connections")
            notes = [{"id": 5000 + i, "start": i, "pitch": 48 + i % 24, "length": 0.9, "velocity": 0.8} for i in range(500)]
            code, out, err = call({"op": "edit", "label": "Long line", "if_revision": revision(), "edits": [
                {"op": "add_track", "id": 900, "name": "Line", "instrument": "felt"},
                {"op": "add_clip", "track": 900, "id": 901, "name": "Line", "start": 0, "length": 500, "notes": notes}]})
            assert code == 0, err
            before = revision()

            def queued(rev):
                stream = socket.socket(socket.AF_UNIX)
                stream.settimeout(120)
                stream.connect(str(address))
                return stream, json.dumps({"if_revision": rev, "command": {"op": "edit", "label": "Queued", "edits": [{"op": "tempo", "bpm": 97}]}}).encode() + b"\n"

            fresh, fresh_frame = queued(before)
            stale, stale_frame = queued(before - 1)
            time.sleep(0.5)
            export = threading.Thread(target=lambda: queued_result.append(call({"op": "export", "name": "Long line", "range": "song", "tail": "exact", "if_revision": before})))
            queued_result = []
            started = time.time()
            export.start()
            time.sleep(1.5)
            fresh.sendall(fresh_frame)
            stale.sendall(stale_frame)
            answers = []
            for stream in (fresh, stale):
                data = b""
                while not data.endswith(b"\n"):
                    chunk = stream.recv(65536)
                    assert chunk, "queued request was dropped without a reply"
                    data += chunk
                stream.close()
                answers.append(json.loads(data)["Ok"])
            export.join()
            elapsed = time.time() - started
            assert queued_result[0][0] == 0, queued_result
            assert elapsed > 6, f"export took {elapsed:.1f} s; lengthen the line to cover the 5 s accept window"
            assert answers[0]["ok"] and answers[0]["data"]["committed"], answers[0]
            assert not answers[1]["ok"] and answers[1]["error"].startswith(f"Stale revision {before - 1}"), answers[1]
            print(f"Requests queued behind a {elapsed:.1f} s export were answered: fresh committed, stale refused")
            before = revision()

            def big_edit(count, first):
                rows = [{"id": first + 1 + i, "start": i * 0.25, "pitch": 60, "length": 0.25, "velocity": 0.8} for i in range(count)]
                return [{"op": "add_clip", "track": 900, "id": first, "name": "Big", "start": 0, "length": count * 0.25, "notes": rows}]

            edits = big_edit(14000, 100000)
            result = run(env, "edit", "--if-revision", str(before), "--label", "Big", "-", stdin=json.dumps(edits).encode())
            assert result.returncode == 1 and b"over the 1 MiB limit; nothing was sent" in result.stderr, result.stderr
            print(f"ctl edit - over 1 MiB: {result.stderr.decode().strip()}")
            code, out, err = call({"op": "edit", "label": "Big", "if_revision": before, "edits": edits})
            assert code == 1 and "over the 1 MiB limit" in err, err
            mcp = sp.Popen([EXE, "mcp"], env=env, stdin=sp.PIPE, stdout=sp.PIPE)

            def rpc(msg):
                mcp.stdin.write(json.dumps(dict(jsonrpc="2.0", **msg)).encode() + b"\n")
                mcp.stdin.flush()
                return json.loads(mcp.stdout.readline())

            rpc(dict(id=1, method="initialize", params=dict(protocolVersion="2025-11-25")))
            reply = rpc(dict(id="big", method="tools/call", params=dict(name="cadence_edit", arguments=dict(label="Big", if_revision=before, edits=edits))))
            assert reply["id"] == "big" and reply["error"]["code"] == -32600 and "over the 1 MiB limit" in reply["error"]["message"], reply
            print(f"MCP edit over 1 MiB answers its own id: {reply['error']['message']}")
            huge = rpc(dict(id="huge", method="tools/call", params=dict(name="cadence_edit", arguments=dict(label="Huge", if_revision=before, edits=big_edit(120000, 300000)))))
            assert huge["id"] is None and "over the 1 MiB limit" in huge["error"]["message"], huge
            fits = rpc(dict(id=3, method="tools/call", params=dict(name="cadence_edit", arguments=dict(label="Fits", if_revision=before, edits=big_edit(12000, 200000)))))
            text = json.loads(fits["result"]["content"][0]["text"])
            assert fits["id"] == 3 and text["ok"] and text["data"]["committed"], fits
            mcp.stdin.close()
            assert mcp.wait(timeout=5) == 0
            print("MCP edit just under 1 MiB still commits as one undo step")
            assert revision() != before
        finally:
            server.terminate()


with tempfile.TemporaryDirectory(prefix="cadence-transport-") as root:
    scripted(root)
    studio(root)
print("Transport check: OK")
