"""Exercise the window and MCP paths of one real, silent studio in a private profile."""

import fcntl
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
import time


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
        before = s.rev
        check = s.command("check_extension", source=source, seed=9)
        assert check["writes"] == entry["writes"] and check["applied"] is False and s.rev == before
        args = dict(id=key, generation=entry["generation"], clip=2, notes=[], seed=9)
        result = s.command("run_extension", **args)
        assert result["summary"] == check["summary"] and result["committed"] and s.rev == before + 1
        edit = s.command("history")["edits"][0]
        assert edit["author"] == "you" and edit["label"] == "Extension · " + entry["manifest"]["name"]
        s.command("undo")
        assert s.command("clip", clip=2) == original
        s.command("select", track=1, clip=2, notes=[])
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


def author(s, root, key, source):
    schema = {row["name"]: row["inputSchema"] for row in s.rpc("tools/list", {})["tools"]}
    spec = schema["cadence_install_extension"]
    assert set(spec["required"]) == {"source", "if_revision", "generation"}
    assert spec["properties"]["replace"]["type"] == "boolean"
    assert schema["cadence_extension"]["properties"]["previous"]["type"] == "boolean"
    history = s.call("history")
    tree = s.call("versions")
    before = s.rev
    generation = s.call("extensions")["generation"]
    args = dict(generation=generation, source=source)
    assert "if_revision" in s.call("install_extension", False, **args)
    s.call("install_extension", False, source=source, if_revision=before)
    args["if_revision"] = before
    for override in [dict(path="/tmp/file"), dict(replace=True), dict(replace="false"),
                     dict(if_revision=before-1), dict(generation=0), dict(source=source + " " * 65536),
                     dict(source=source.replace(key, "cadence.orbit")), dict(source=source.replace(key, "../outside")),
                     dict(source=source.replace("add(t", "shell(t")), dict(source="not a program")]:
        s.call("install_extension", False, **{**args, **override})
    s.call("extension", False, id=key)
    added = s.call("install_extension", **args)
    file = root / "library/extensions" / added["file"]
    assert file.name == f"{key}.cadenza" and file.read_text() == source
    assert added["id"] == key and added["changed"] and not added["replaced"] and added["writes"] == ["add_notes"]
    assert added["generation"] > generation
    s.call("extension", False, id=key, previous=True)
    s.call("extension", False, id="cadence.orbit", previous=True)
    s.call("install_extension", False, **args)
    args["generation"] = added["generation"]
    same = s.call("install_extension", **args)
    assert not same["changed"] and not same["replaced"]
    revised = source.replace("1.0.0", "1.1.0").replace("+ .25", "+ .75")
    args.update(generation=same["generation"], source=revised)
    s.call("install_extension", False, **args)
    s.call("install_extension", False, replace=False, **args)
    args["replace"] = True
    s.call("install_extension", False, **{**args, "source": revised.replace("add(t", "shell(t")})
    assert file.read_text() == source
    file.write_text(source + "\n")
    assert "disk" in s.call("install_extension", False, **args)
    assert file.read_text() == source + "\n"
    file.write_text(source)
    s.call("extension", False, id=key, previous=True)
    updated = s.call("install_extension", **args)
    assert updated["replaced"] and file.read_text() == revised
    archive = file.parent / ".versions" / key / "1"
    assert archive.read_text() == source
    archive.write_text(source.replace(key, "local.other"))
    s.call("extension", False, id=key, previous=True)
    archive.write_text(source)
    prev = s.call("extension", id=key, previous=True)
    assert prev["previous"] and prev["source"] == source and prev["generation"] == updated["generation"]
    assert s.call("extension", id=key)["source"] == revised
    args.update(source=prev["source"], generation=prev["generation"])
    assert s.call("install_extension", **args)["replaced"] and file.read_text() == source
    assert s.call("extension", id=key, previous=True)["source"] == revised
    assert s.call("history") == history and s.call("versions") == tree and s.rev == before
    print("MCP: managed install, no-clobber, lock-time exact bytes, invalid and stale writes, previous/restore without song history: OK")
    return file


def agent(s, root):
    key = "local.glow"
    source = SOURCE.replace("local.lantern", key)
    notes = s.call("clip", clip=2)["notes"]
    one = [notes[0]["id"]]
    s.call("select", track=1, clip=2, notes=one)
    before = s.rev
    result = s.call("check_extension", source=source)
    assert result["summary"]["added"] == 1 and result["applied"] is False and before == s.rev
    s.call("extension", False, id=key)
    file = author(s, root, key, source)
    entry = s.call("extension", id=key)
    assert entry["source"] == source and entry["selection"]["notes"] == one
    args = dict(id=key, generation=entry["generation"], clip=2, notes=one)
    assert "if_revision" in s.call("run_extension", False, **args)
    args["if_revision"] = before
    for overrides in [dict(if_revision=before-1), dict(generation=0), dict(notes=[]), dict(clip=3),
                      dict(params={"up": 5.5}), dict(params={"fake": 1}), dict(seed=2**32), dict(source=SOURCE)]:
        s.call("run_extension", False, **{**args, **overrides})
    s.call("extensions", refresh=True)
    assert "catalog changed" in s.call("run_extension", False, **args).lower()
    args["generation"] = s.call("extension", id=key)["generation"]
    assert s.rev == before and s.call("clip", clip=2)["notes"] == notes
    base = s.call("versions")
    a = s.call("listen", start=0, beats=4, if_revision=s.rev)["analysis"]
    result = s.call("run_extension", params={"up": 7}, **args)
    assert result["committed"] and result["summary"]["added"] == 1 and s.rev == before + 1
    after = s.call("clip", clip=2)["notes"]
    assert len(after) == 20 and all(n in after for n in notes)
    new = next(n for n in after if n not in notes)
    assert new["pitch"] == notes[0]["pitch"] + 7 and new["start"] == notes[0]["start"] + .25
    edit = s.call("history")["edits"][0]
    assert edit["author"] == "agent" and edit["label"] == "Extension · Lantern"
    tree = s.call("versions")
    assert tree["current"] == result["version"] and tree["total"] == base["total"] + 1
    node = next(n for n in tree["versions"] if n["version"] == tree["current"])
    assert node["parent"] == base["current"] and node["author"] == "agent" and node["label"] == edit["label"]
    s.call("run_extension", False, **args)
    b = s.call("listen", start=0, beats=4, if_revision=s.rev)["analysis"]
    assert a["frames"] == b["frames"] and not a["silent"] and not b["silent"]
    assert a["tracks"][0]["rms_dbfs"] != b["tracks"][0]["rms_dbfs"]
    assert a["tracks"][1:] == b["tracks"][1:]
    print("Listen:", a["frames"], "frames before and after; track 1 RMS dBFS", a["tracks"][0]["rms_dbfs"],
          "→", b["tracks"][0]["rms_dbfs"], "; all remaining track measurements identical")
    assert s.call("clip", clip=2)["notes"] == after
    path = Path(s.call("save", name="Scoped take", if_revision=s.rev)["path"])
    assert key not in path.read_text()
    assert json.loads(path.read_text())["tracks"][0]["clips"][0]["notes"] == after
    s.call("undo", if_revision=s.rev)
    assert s.call("clip", clip=2)["notes"] == notes
    s.call("redo", if_revision=s.rev)
    assert s.call("clip", clip=2)["notes"] == after
    s.call("undo", if_revision=s.rev)
    assert s.call("clip", clip=2)["notes"] == notes
    s.call("select", track=1, clip=2, notes=one)
    args["if_revision"] = s.rev
    alternate = s.call("run_extension", params={"up": 3}, **args)
    assert s.call("clip", clip=2)["notes"] != after
    branch = s.call("versions")
    parent = next(n for n in branch["versions"] if n["version"] == base["current"])
    assert {alternate["version"], result["version"]} <= set(parent["children"])
    s.call("restore", if_revision=s.rev, version=result["version"])
    assert s.call("clip", clip=2)["notes"] == after
    s.call("undo", if_revision=s.rev)
    assert s.call("clip", clip=2)["notes"] == notes
    assert file.read_text() == source
    print("MCP: dry-run, guards, immediate edit, author, one new version, Undo/Redo, sibling restore, selected-only notes: OK")
    return file


def scope(s):
    source = SOURCE.split("for i")[0].replace("local.lantern", "local.test") + """
if 0 && pitch(9999) { drop(1000); }
if (1 || time(9999)) && selected == 2 && count == 2 {
    drop(1);
    set(1,time(1),beats(1),pitch(1)+1,velocity(1));
    drop(0);
    add(time(0),.5,pitch(0)+pick(-1%2,4,7),random());
    mix(gain,.82);
    mix(tone,.21);
    point(pan,0,base(pan));
    point(pan,length,read(pan,length));
}
"""
    s.command("edit", edits=[dict(op="note", note=4, clip=2, velocity=.123456789),
                             dict(op="automate", track=1, param="pan", points=[
                                 dict(beat=0, value=-.25), dict(beat=20, value=.123456789)])])
    original = s.command("clip", clip=2)["notes"]
    s.command("select", track=1, clip=2, notes=[5, 3])
    check = s.send("tool", do="review", source=source)
    assert check["uses_seed"] and len(check["writes"]) == 5
    row = s.send("tool", do="install", source=source)
    velocities = []
    for seed in [7, 7, 8]:
        s.command("select", track=1, clip=2, notes=[5, 3])
        receipt = s.command("run_extension", id=row["id"], generation=row["generation"], clip=2, notes=[3, 5], seed=seed)
        assert receipt["summary"] == dict(added=1, removed=1, changed=1, points=2, lanes=["pan"], mix=["gain", "tone"])
        now = s.command("clip", clip=2)["notes"]
        ids = {n["id"]: n for n in now}
        assert 3 not in ids and ids[5]["pitch"] == original[2]["pitch"] + 1
        assert now[0]["pitch"] == original[0]["pitch"] + 7
        assert [n for n in now if n["id"] in (4, *range(6, 22))] == [original[1], *original[3:]]
        velocities.append(now[0]["velocity"])
        track = s.command("track", track=1)
        assert track["gain"] == .82 and track["patch"]["tone"] == .21
        lane = next(lane for lane in track["automation"] if lane["param"] == "pan")
        assert lane["points"][-1] == dict(beat=20, value=.123456789)
        assert 16 < lane["points"][-2]["beat"] < 16.001
        s.command("undo")
        assert s.command("clip", clip=2)["notes"] == original
    assert velocities[0] == velocities[1] != velocities[2]
    assert abs(velocities[0] - ((7 * 1664525 + 1013904223) % 2**32) / 2**32) < 1e-7
    s.command("undo")
    print("All five write kinds, original ordered reads, selected-only change, short circuit, points, seeded replay and exact exterior preservation: OK")


def guards(s):
    before = s.rev
    initial = s.command("clip", clip=2)
    header = SOURCE.split("for i")[0]
    bad = ["if 0 { fetch(); }", "let a = random(0);", "for x in 1 { x = 2; }",
           "if 1 { let b = 2; } drop(b);", "let b = 1; let b = 2;", "let seed = 1;",
           "let a = time(;", "while 1 {}", "for i in 6 {", "let p = 10", "let a = read(pan);",
           "let x = system(1);", "drop(1,1);", "let k = 1.2.3;", "mix(gain,1/0);", "drop(-1);",
           "drop(1.5);", "set(count,0,1,60,1);", "mix(pan,sqrt(-1));", "drop(pick(1,0));",
           "mix(99,0);", "point(gain,1,3);", "add(0,1,59.5,1);", "add(0,tick/2,60,1);",
           "add(length,1,60,1);", "add(1,1,60,-1);", "mix(pan,clamp(1,3,0));",
           "point(pan,0,1);point(pan,0,-1);", "for i in 1.5 {}", "for i in 70000 {}",
           "for i in 4200 {point(tone,i/500,0.5);}", "mix(pan,pow(2,2000));", "mix(pan,0%0);",
           "mix(tone,read(gain,-1));", "mix(gain,pow(-2,.5));", "let x = " + "!"*50000 + "0;",
           "let x = " + "max("*12000 + "0;", "if 1 {"*8000, "let x = " + "("*50000 + "0;"]
    for body in bad:
        s.command("check_extension", False, source=header+"drop(0);"+body)
    headers = [("@api 1", "@api 2"), ("@api 1", "@api 1\n@api 1"), ("1.0.0", "1.0.65536"),
               ("local.lantern", "../tool"), ("@target notes", "@target shell"), ("-12", "nan"),
               ("1 5 |", "0 5 |"), ("1 5 |", "1 5.5 |"), ("1 5 |", "1 17 |"),
               ("knob up", "knob count"), ("@api 1", "@api 1\n@run_on_load true"), ("Lantern", "a\u202eb")]
    for old, new in headers:
        s.command("check_extension", False, source=SOURCE.replace(old, new))
    s.command("check_extension", False, source=SOURCE+" "*65536)
    s.command("check_extension", False, source=header+"mix(gain,base(gain));")
    start = time.monotonic()
    err = s.command("check_extension", False, source=header+"for i in 65536 {for j in 65536 {}}")
    assert "budget" in err, err
    elapsed = time.monotonic()-start
    assert s.command("clip", clip=2) == initial and s.rev == before
    print(f"Guarded {len(bad)} bad programs and {len(headers)} headers, oversized source and no-op; budget refused in {elapsed:.3f}s; song unchanged")


def disk_guards(s, root, file):
    folder = file.parent
    other = root / "incoming.cadenza"
    other.write_text(SOURCE.replace("local.lantern", "local.outside"))
    (folder / "link.cadenza").symlink_to(other)
    (folder / "hard.cadenza").hardlink_to(other)
    os.mkfifo(folder / "pipe.cadenza")
    (folder / "huge.cadenza").write_bytes(b" "*65537)
    (folder / "invalid.cadenza").write_bytes(b"\xff")
    (folder / "reserved.cadenza").write_text(SOURCE.replace("local.lantern", "cadence.orbit"))
    (folder / "dup.cadenza").write_text(SOURCE)
    (folder / ".hidden.cadenza").write_text(SOURCE)
    (folder / "not.cadence").write_text(SOURCE)
    (folder / "subdir").mkdir()
    (folder / "subdir/test.cadenza").write_text(SOURCE)
    rows = s.call("extensions", refresh=True)
    assert len(rows["extensions"]) == 6 and len(rows["issues"]) == 8, rows
    assert s.send("tool", do="review", source=SOURCE)["blocked"] == "duplicate"
    s.send("tool", False, do="install", source=SOURCE, replace=True)
    s.call("extension", False, id="local.lantern")
    s.call("extension", False, id="cadence.orbit", path=str(other))
    for name in ["link", "hard", "pipe", "huge", "invalid"]:
        s.send("tool", False, do="review", path=str(folder / (name+".cadenza")))
    for name in ["link", "hard", "pipe", "huge", "invalid", "reserved", "dup", ".hidden"]:
        (folder / (name+".cadenza")).unlink()
    revised = SOURCE.replace("1.0.0", "2.0.0")
    backup = folder / ".versions/local.lantern"
    backup.rename(folder / ".old")
    backup.symlink_to(root)
    s.send("tool", do="review", source=revised)
    s.send("tool", False, do="install", source=revised, replace=True)
    assert file.read_text() == SOURCE and not (root/"1").exists()
    backup.unlink()
    (folder / ".old").rename(backup)
    lock = os.open(folder, os.O_DIRECTORY)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        s.send("tool", do="review", source=revised)
        s.send("tool", False, do="install", source=revised, replace=True)
        assert file.read_text() == SOURCE
    finally:
        os.close(lock)
    file.write_text(SOURCE.replace("add(t", "shell(t"))
    broken = s.call("extensions", refresh=True)
    assert len(broken["issues"]) == 1 and "Unknown statement" in broken["issues"][0]["error"]
    s.call("extension", False, id="local.lantern")
    file.write_text(SOURCE)
    assert not s.call("extensions", refresh=True)["issues"]
    print("Discovery: symlink, hardlink, FIFO, size, UTF-8, duplicate, reserved, history link, concurrent lock and broken revisions: OK")


def main():
    exe, catalog = [Path(x).resolve() for x in sys.argv[1:]]
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as path:
        root = Path(path)
        s = Studio(exe, root, catalog)
        try:
            factories(s)
            file = workshop(s, root)
            disk_guards(s, root, file)
            managed = agent(s, root)
            guards(s)
            scope(s)
        finally:
            s.close()
        s = Studio(exe, root, catalog)
        try:
            assert s.command("extension", id="local.lantern")["source"] == SOURCE
            previous = s.send("tool", do="review", previous="local.lantern")
            assert previous["manifest"]["version"] == "1.0.1"
            assert s.call("extension", id="local.glow", previous=True)["manifest"]["version"] == "1.1.0"
            print("Restart: installed source and previous version intact")
            file.unlink()
            managed.unlink()
            s.command("extensions", refresh=True)
            s.command("extension", False, id="local.lantern")
            s.command("extension", False, id="local.glow")
            saved = json.loads((root / "library/projects/Scoped take.cadence").read_text())
            s.command("open", name="Scoped take")
            notes = s.command("clip", clip=2)["notes"]
            assert notes == saved["tracks"][0]["clips"][0]["notes"] and len(notes) == 20
            answer = notes[1]
            s.command("edit", edits=[dict(op="note", clip=2, note=answer["id"], pitch=61)])
            assert s.command("clip", clip=2)["notes"][1]["pitch"] == 61
            s.command("undo")
            assert s.command("clip", clip=2)["notes"] == notes
            print("Native save/reopen and edit/undo after extension removal: OK")
        finally:
            s.close()


if __name__ == "__main__":
    main()
