"""Exercise the window and MCP paths of one real, silent studio in a private profile."""

import hashlib
import json
import os
from pathlib import Path
import queue
import socket
import subprocess
import sys
import tempfile
import threading


SOURCE = """@api 1
@id local.lantern
@version 1.0.0
@name Lantern
@about Answer just the selected notes.
@target notes
@knob up -12 12 1 5 | Interval | st

for i in count {
    let t = time(i) + .25;
    if t + tick <= length {
        add(t,min(beats(i),length-t),clamp(pitch(i)+up,0,127),velocity(i)*.5);
    }
}
"""


class Studio:
    def __init__(self, exe, root, catalog):
        profile = root / "library"
        env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root), XDG_DATA_HOME=str(root),
                   CADENCE_HOME=str(profile), CADENCE_SOCKET=str(root / "studio.sock"),
                   CADENCE_CATALOG=str(catalog), CADENCE_BLOOD_PROJECT="", CADENCE_BLOOD_SILENT="1")
        self.window, child = socket.socketpair()
        self.host = subprocess.Popen([exe, "--blood", "--silent"], env=env, cwd=root, stdin=child, stdout=child)
        child.close()
        self.frames = queue.Queue()
        self.reader = threading.Thread(target=self.receive, daemon=True)
        self.reader.start()
        self.rev = self.frames.get(timeout=15)["generation"]
        self.number = 0
        self.mcp = subprocess.Popen([exe, "mcp"], env=env, cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.rpc("initialize", {"protocolVersion": "2025-06-18"})
        self.rpc("notifications/initialized", {}, True)

    def receive(self):
        with self.window.makefile("rb") as feed:
            first = True
            for line in feed:
                reply = json.loads(line)
                if reply.get("id") or (first and reply["kind"] == "snapshot"):
                    self.frames.put(reply)
                    first = False

    def send(self, action, ok=True, **fields):
        self.number += 1
        packet = {"action": action, "id": self.number, "generation": self.rev, **fields}
        self.window.sendall(json.dumps(packet).encode() + b"\n")
        reply = self.frames.get(timeout=15)
        self.rev = reply["generation"]
        assert reply["id"] == self.number and reply["ok"] == ok, str(reply)[:600]
        return reply.get("data") if ok else reply["text"]

    def command(self, op, ok=True, **args):
        return self.send("command", ok, command=dict(op=op, **args))

    def rpc(self, method, params, notify=False):
        self.number += 1
        packet = dict(jsonrpc="2.0", method=method, params=params)
        if not notify:
            packet["id"] = self.number
        self.mcp.stdin.write(json.dumps(packet).encode() + b"\n")
        self.mcp.stdin.flush()
        if not notify:
            return json.loads(self.mcp.stdout.readline())["result"]

    def call(self, op, ok=True, **args):
        response = self.rpc("tools/call", dict(name=f"cadence_{op}", arguments=args))
        reply = json.loads(response["content"][0]["text"])
        assert response["isError"] != ok, str(reply)[:600]
        if "revision" in reply:
            self.rev = reply["revision"]
        return reply["data"] if ok else reply["error"]

    def close(self):
        self.mcp.stdin.close()
        assert self.mcp.wait(timeout=10) == 0
        self.window.shutdown(socket.SHUT_WR)
        self.reader.join(timeout=10)
        self.window.close()
        assert self.host.wait(timeout=10) == 0


def factories(s):
    rows = s.command("extensions")
    assert len(rows["extensions"]) == 6 and rows["issues"] == [], rows
    s.command("select", track=1, clip=2, notes=[])
    original = s.command("clip", clip=2)
    assert len(original["notes"]) == 19
    for row in rows["extensions"]:
        key = row["id"]
        entry = s.command("extension", id=key)
        assert entry["selection"]["clip"] == 2 and entry["builtin"]
        source = entry["source"]
        check = s.command("check_extension", source=source, seed=9)
        assert not check["staged"] and check["writes"] == entry["writes"]
        assert s.command("variation") is None
        args = dict(id=key, generation=entry["generation"], clip=2, notes=[], seed=9)
        staged = s.command("run_extension", **args)
        assert staged["summary"] == check["summary"] and staged["side"] == "b"
        assert s.command("compare", side="a")["side"] == "a"
        assert s.command("clip", clip=2) == original
        s.command("discard")
        print(key, hashlib.sha256(source.encode()).hexdigest(), check["summary"])


def workshop(s, root):
    folder = root / "library/extensions"
    dropped = root / "Tool.cadenza"
    dropped.write_text(SOURCE)
    s.send("tool", False, do="install", source=SOURCE)
    check = s.send("tool", do="review", path=str(dropped))
    assert check["source"] == SOURCE and check["installed"] is None and check["writes"] == ["add_notes"]
    s.send("tool", False, do="install", source=SOURCE + "\n")
    added = s.send("tool", do="install", source=SOURCE)
    key = added["id"]
    file = folder / added["file"]
    assert file.read_text() == SOURCE and file.stat().st_mode & 0o777 == 0o600
    assert s.send("tool", do="review", source=SOURCE)["installed"]["same"]
    draft = s.send("tool", do="review", fork=key, params={"up": 3})
    assert "@knob up -12 12 1 3" in draft["source"] and draft["manifest"]["id"] == "local.lantern-2"
    revised = SOURCE.replace("1.0.0", "1.0.1").replace("+ .25", "+ .5")
    s.send("tool", do="review", source=revised)
    s.send("tool", False, do="install", source=revised)
    s.send("tool", do="review", source=revised)
    file.write_text(SOURCE + "\n")
    s.send("tool", False, do="install", source=revised, replace=True)
    assert file.read_text() == SOURCE + "\n"
    file.write_text(SOURCE)
    s.send("tool", do="review", source=revised)
    s.send("tool", do="install", source=revised, replace=True)
    assert file.read_text() == revised
    previous = s.send("tool", do="review", previous=key)
    assert previous["source"] == SOURCE and previous["installed"]["has_previous"]
    s.send("tool", do="install", source=SOURCE, replace=True)
    assert file.read_text() == SOURCE
    assert s.send("tool", do="review", previous=key)["source"] == revised
    assert s.send("tool", do="review", source=SOURCE.replace(key, "cadence.orbit"))["blocked"] == "builtin"
    bad = SOURCE.replace("add(t", "shell(t")
    assert "Line" in s.send("tool", do="review", source=bad)["error"]
    s.send("tool", False, do="install", source=bad)
    print("Window: drop, source, fork with settings, fresh review, replace, prior, restore, invalid revision: OK")
    return file


def agent(s, file):
    key = "local.lantern"
    notes = s.call("clip", clip=2)["notes"]
    one = [notes[0]["id"]]
    s.call("select", track=1, clip=2, notes=one)
    before = s.rev
    result = s.call("check_extension", source=SOURCE)
    assert result["summary"]["added"] == 1 and not result["staged"] and before == s.rev
    entry = s.call("extension", id=key)
    assert entry["source"] == SOURCE and entry["selection"]["notes"] == one
    args = dict(id=key, generation=entry["generation"], clip=2, notes=one)
    assert "if_revision" in s.call("run_extension", False, **args)
    args["if_revision"] = before
    for overrides in [dict(if_revision=before-1), dict(generation=0), dict(notes=[]), dict(clip=3),
                      dict(params={"up": 5.5}), dict(params={"fake": 1}), dict(seed=2**32), dict(source=SOURCE)]:
        s.call("run_extension", False, **{**args, **overrides})
    s.call("extensions", refresh=True)
    assert "catalog changed" in s.call("run_extension", False, **args).lower()
    args["generation"] = s.call("extension", id=key)["generation"]
    assert s.rev == before and s.call("variation") is None
    stage = s.call("run_extension", params={"up": 7}, **args)
    assert stage["side"] == "b" and stage["summary"]["added"] == 1
    after = s.call("clip", clip=2)["notes"]
    assert len(after) == 20 and all(n in after for n in notes)
    new = next(n for n in after if n not in notes)
    assert new["pitch"] == notes[0]["pitch"] + 7 and new["start"] == notes[0]["start"] + .25
    assert s.call("variation")["entry"]["author"] == "agent"
    s.call("run_extension", False, **{**args, "if_revision": s.rev})
    s.call("keep", if_revision=s.rev)
    assert s.call("clip", clip=2)["notes"] == after
    s.call("undo", if_revision=s.rev)
    assert s.call("clip", clip=2)["notes"] == notes
    assert file.read_text() == SOURCE
    print("MCP: dry-run, guards, stage B, author, single Keep and Undo, selected-only notes: OK")


def main():
    exe, catalog = [Path(x).resolve() for x in sys.argv[1:]]
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as path:
        root = Path(path)
        s = Studio(exe, root, catalog)
        try:
            factories(s)
            file = workshop(s, root)
            agent(s, file)
        finally:
            s.close()


if __name__ == "__main__":
    main()
