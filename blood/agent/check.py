#!/usr/bin/env python3
"""Integration test. Runs the supplied Blood studio in an isolated, silent profile."""

import base64
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import socket
import stat
import subprocess as sp
import sys
import tempfile
import time
import wave
import zipfile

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
    assert mcp.rpc("tools/call", dict(modern, name="cadence_describe"))["resultType"] == "complete"
    mcp.rpc("tools/list", error=-32600)
    assert mcp.rpc("initialize", {"protocolVersion": "2024-11-05"})["protocolVersion"] == "2024-11-05"
    assert "Omit audio" in mcp.call("listen", False, audio=True)["error"]
    assert mcp.rpc("initialize", {"protocolVersion": "2099-01-01"})["protocolVersion"] == "2025-11-25"
    assert mcp.rpc("initialize", {"protocolVersion": "2025-06-18"})["protocolVersion"] == "2025-06-18"
    mcp.send("notifications/initialized", notify=True)
    tools = {t["name"]: t for t in mcp.rpc("tools/list")["tools"]}
    assert tools["cadence_inspect"]["annotations"]["readOnlyHint"]
    monitor = tools["cadence_monitor"]
    assert not monitor["annotations"]["readOnlyHint"]
    schema = monitor["inputSchema"]
    assert schema["required"] == ["mode"] and not schema["additionalProperties"]
    assert set(schema["properties"]) == {"mode", "if_revision"}
    assert schema["properties"]["mode"]["enum"] == ["stereo", "mono", "sides", "small"]
    assert not ctl("describe", "monitor")["requires_revision"]
    for invalid in (None, "Mono", "left", 1, True):
        assert "mode" in mcp.call("monitor", False, mode=invalid)["error"]
    assert "mode" in mcp.call("monitor", False)["error"]
    assert "play" in mcp.call("monitor", False, mode="mono", play=True)["error"]
    for name in ("propose", "compare", "variation", "cue", "keep", "discard"):
        assert f"cadence_{name}" not in tools
        assert "removed" in mcp.call(name, False)["error"]
    assert tools["cadence_versions"]["annotations"]["readOnlyHint"]
    for name in ("edit", "checkpoint", "restore", "undo", "redo", "save", "export", "install_extension"):
        tool = tools[f"cadence_{name}"]
        assert not tool["annotations"]["readOnlyHint"] and "if_revision" in tool["inputSchema"]["required"]
    assert "previous" in tools["cadence_extension"]["inputSchema"]["properties"]
    assert "side" not in tools["cadence_listen"]["inputSchema"]["properties"]
    assert "propose" not in tools["cadence_recall_patch"]["inputSchema"]["properties"]
    for op in ("save_chain", "recall_chain"):
        spec = tools[f"cadence_{op}"]
        assert not spec["annotations"]["readOnlyHint"]
        assert set(spec["inputSchema"]["required"]) == {"if_revision", "name"}
        assert set(spec["inputSchema"]["properties"]["track"]["type"]) == {"integer", "null"}
        assert "if_revision" in mcp.call(op, False, name="Air")["error"]
        assert "local file name" in mcp.call(op, False, if_revision=1, name="../Air")["error"]
        assert "Launch Cadence" in mcp.call(op, False, if_revision=1, name="Air", track=None)["error"]
    assert "mix" in tools["cadence_sounds"]["inputSchema"]["properties"]["type"]["enum"]
    imports = tools["cadence_import"]["inputSchema"]
    assert {"if_revision", "name"} <= set(imports["required"])
    assert imports["properties"]["alongside"]["items"]["type"] == "string"
    stretch = tools["cadence_stretch"]["inputSchema"]
    assert "if_revision" in stretch["required"]
    assert set(stretch["properties"]["anchors"]["items"]["required"]) == {"seconds", "beat"}
    tune_schema(mcp, stretch["properties"])
    assert set(tools["cadence_cancel_stretch"]["inputSchema"]["required"]) == {"job", "if_revision"}
    assert tools["cadence_takes"]["annotations"]["readOnlyHint"]
    assert not any(key in name for name in tools for key in ("punch", "microphone", "start_capture"))
    assert tools["cadence_launcher"]["annotations"]["readOnlyHint"]
    assert tools["cadence_phrases"]["annotations"]["readOnlyHint"]
    assert set(tools["cadence_phrase"]["inputSchema"]["required"]) == {"action", "if_revision"}
    actions = mcp.call("describe", operation="phrase")["examples"]
    assert {e["action"]["kind"] for e in actions} == {"link", "unlink", "pitch", "carry", "copy"}
    assert set(tools["cadence_launch"]["inputSchema"]["required"]) == {"generation", "action", "if_revision"}
    assert tools["cadence_plugins"]["annotations"]["readOnlyHint"]
    for op in ["extensions", "extension", "check_extension", "chord_palette", "form_chart"]:
        assert tools[f"cadence_{op}"]["annotations"]["readOnlyHint"]
    required = tools["cadence_run_extension"]["inputSchema"]["required"]
    assert set(required) == {"id", "generation", "clip", "notes", "if_revision"}
    assert set(tools["cadence_chords"]["inputSchema"]["required"]) == {"degrees", "if_revision"}
    assert set(tools["cadence_idea"]["inputSchema"]["required"]) == {"kind", "if_revision"}
    assert set(tools["cadence_form"]["inputSchema"]["required"]) == {"order", "if_revision"}
    assert tools["cadence_melody"]["inputSchema"]["required"] == ["if_revision"]
    assert mcp.call("describe", operation="melody")["requires_revision"]
    assert mcp.call("describe", operation="cadenza") == ctl("describe", "cadenza")
    export = tools["cadence_export"]["inputSchema"]["properties"]
    assert set(export["format"]["enum"]) == {"wav", "flac", "mp3", "midi", "stems"}
    assert export["format"]["default"] == "wav"
    assert mcp.call("describe", operation="export")["examples"][0]["format"] == "mp3"
    assert export["max_zip_bytes"] == {"type": "integer", "minimum": 0}
    tool = tools["cadence_slice"]
    schema = tool["inputSchema"]
    assert not tool["annotations"]["readOnlyHint"] and not schema["additionalProperties"]
    assert set(schema["required"]) == {"if_revision", "clip"}
    assert set(schema["properties"]) == {"if_revision", "clip", "pads"}
    pads = schema["properties"]["pads"]
    assert (pads["type"], pads["minimum"], pads["maximum"], pads["default"]) == ("integer", 2, 8, 8)
    assert schema["properties"]["clip"] == {"type": "integer", "minimum": 1}
    assert ctl("describe", "slice") == mcp.call("describe", operation="cadence_slice")
    assert "if_revision" in mcp.call("slice", False, clip=1)["error"]
    for invalid in (0, 1, 9, -2, 2.5, "6", None, True):
        assert "pads" in mcp.call("slice", False, clip=1, pads=invalid, if_revision=1)["error"]
    for field in ("path", "name", "track", "media", "pcm"):
        assert field in mcp.call("slice", False, clip=1, if_revision=1, **{field: "bad"})["error"]
    assert "Launch Cadence" in mcp.call("slice", False, clip=1, pads=2, if_revision=1)["error"]
    for name in ("print_track", "cancel_print", "return_to_source", "print_plugins"):
        assert "if_revision" in tools[f"cadence_{name}"]["inputSchema"]["required"]
    assert not any(key in name for name in tools if name != "cadence_install_extension" for key in ("trust", "approve", "install", "forget"))
    rack = mcp.call("describe", operation="plugin_rack")["schema"]["properties"]["plugins"]
    assert rack["maxItems"] == 64 and "path" not in rack["items"]["properties"]
    mcp.rpc("tools/call", {"name": "cadence_approve_plugin"}, error=-32602)
    assert mcp.call("describe") == ctl("describe")
    assert mcp.call("describe", operation="track")["kind"] == "edit"
    trim = ctl("describe", "track")["schema"]["properties"]["trim_db"]
    assert (trim["minimum"], trim["maximum"]) == (-90, 12)
    assert "trim_db" not in ctl("describe", "master")["schema"]["properties"]
    for invalid in [-90.001, 12.001, "3", None, True]:
        edit = dict(op="track", track=1, trim_db=invalid)
        assert "trim_db" in mcp.call("edit", False, if_revision=1, edits=[edit])["error"]
    assert mcp.call("describe", operation="cadence_track")["kind"] == "command"
    for alias, name in (("sidechain", "duck"), ("Loudness", "meters"), ("lufs", "meters")):
        assert mcp.call("describe", operation=alias) == ctl("describe", name)
    assert "Did you mean" in mcp.call("describe", False, operation="tempos")["error"]
    index = mcp.call("describe")
    for op in index["edits"]:
        detail = mcp.call("describe", operation=op)
        assert detail["example"]["op"] == op
        assert set(detail["schema"]["required"]) <= detail["example"].keys()
        assert detail["example"].keys() <= detail["schema"]["properties"].keys()
    graph = mcp.call("describe", operation="graph")
    kinds = graph["schema"]["properties"]["nodes"]["items"]["properties"]["unit"]["properties"]["kind"]["enum"]
    assert len(kinds) == 22
    for kind in kinds:
        unit = mcp.call("describe", operation=f"graph.{kind}")["schema"]
        assert unit["properties"]["kind"]["const"] == kind
    effects = mcp.call("describe", operation="effects")["processors"]
    assert len(effects) == 12 and all(len(p["controls"]) == 3 for p in effects)
    print(f"Reference: {len(index['edits'])} edit examples, {len(kinds)} Grid unit schemas, {len(effects)} effect defaults")
    assert "Launch Cadence" in mcp.call("inspect", False)["error"]
    assert "if_revision" in mcp.call("edit", False, edits=[dict(op="tempo", bpm=118)])["error"]
    mcp.proc.stdin.write(b"x" * 1048577 + b"\n{\n")
    mcp.proc.stdin.flush()
    for code in [-32600, -32700]:
        assert json.loads(mcp.proc.stdout.readline())["error"]["code"] == code
    assert mcp.rpc("ping") == {}
    print("Offline discovery, versions, schema, disconnected client, size and syntax guards: OK")


def tune_schema(mcp, fields):
    assert fields["mode"]["enum"] == ["music", "drums", "tune"]
    assert fields["voice_range"]["enum"] == ["wide", "low", "high"]
    assert fields["scale"]["enum"] == ["chromatic", "major", "minor"]
    guide = mcp.call("describe", operation="tune")
    assert guide == ctl("describe", "tune")
    assert guide["examples"] == ctl("describe", "cadence_stretch")["examples"]
    for key, lo, hi in [("amount", .01, 1), ("retune_ms", 0, 250), ("vibrato", 0, 1), ("root", 0, 11)]:
        assert fields[key]["minimum"] == lo and fields[key]["maximum"] == hi
        assert fields[key]["type"] == ("integer" if key == "root" else "number")
        for value in [lo, hi]:
            err = mcp.call("stretch", False, mode="tune", if_revision=0, **{key: value})["error"]
            assert "Launch Cadence" in err, err
        for value in [lo-.01, hi+1, False, None, str(lo)]:
            assert key in mcp.call("stretch", False, mode="tune", if_revision=0, **{key: value})["error"]
    for key, value in dict(scale="dorian", voice_range="auto", root=1.5, bars=1, beats=4,
                           seconds=2, anchors=[], semitones=0, restore=False).items():
        assert key in mcp.call("stretch", False, mode="tune", if_revision=0, **{key: value})["error"]
    for key, value in dict(amount=.5, retune_ms=70, vibrato=1, root=5, scale="major", voice_range="low").items():
        assert key in mcp.call("stretch", False, mode="music", if_revision=0, **{key: value})["error"]
    assert "if_revision" in mcp.call("stretch", False, mode="tune")["error"]
    print("Tune: offline guide, schema, bounds, combinations and revision guard verified.")


def live(mcp):
    info = mcp.call("inspect")
    revision = info["revision"]
    assert info["data"]["selection"]["clip"] == 2
    assert not info["data"]["dirty"]
    assert info["data"]["melody_busy"] is False
    mcp.call("inspect", False, op_override="keep")
    mcp.call("inspect", False, command={"op": "keep"})
    mcp.call("inspect", False, track=1, clip=2)
    mcp.call("inspect", False, clip=2, limit=0)
    mcp.call("open", False, name="../escape", if_revision=revision)
    missing = mcp.call("open", False, name="Not a song here", if_revision=revision)["error"]
    assert "No such file" in missing and "link" not in missing, missing
    assert ctl("sounds", "query=808")["data"] == mcp.call("sounds", query="808")["data"]
    assert ctl("sounds", "query=true")["data"] == mcp.call("sounds", query="true")["data"]
    bad = [dict(op="tempo", bpm=123), dict(op="track", track=999999, gain=0.5)]
    for edits in (bad, [bad[0], dict(op="track", track=1, trim_db=99)]):
        text = mcp.call("edit", False, label="Counting", edits=edits, if_revision=revision)["error"]
        assert text.startswith("edits[1]: "), text
    rack = [dict(kind="precision_eq"), dict(kind="bus_comp", params=dict(external=1))]
    text = mcp.call("edit", False, label="Counting", if_revision=revision,
                    edits=[bad[0], dict(op="inserts", track=1, effects=rack)])["error"]
    assert "insert index 1 (bus_comp)" in text, text
    renamed = ctl("edit", "track", "track=1", "name=808", "--label", "808", "--if-revision", str(revision))
    assert ctl("mix", "track=1")["data"]["tracks"][0]["name"] == "808"
    mcp.call("undo", if_revision=renamed["revision"])
    revision = mcp.call("inspect")["revision"]
    info = mcp.call("inspect")
    mcp.call("edit", False, edits=[{"op": "tempo", "bpm": 123}, {"op": "master", "gain": 5}], if_revision=revision)
    for label in ["  ", "Lower\rreply", "Lift\nlead", "x"*257]:
        mcp.call("edit", False, label=label, edits=[dict(op="tempo", bpm=123)], if_revision=revision)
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
    source = mcp.call("describe", operation="cadenza")["example"]
    checked = mcp.call("check_extension", source=source, params={"shift": 5}, seed=42)
    assert checked["revision"] == add["revision"] and not checked["data"]["applied"]
    assert checked["data"]["summary"]["added"] == 4 and checked["data"]["writes"] == ["add_notes"]
    mcp.call("check_extension", False, source=source, install=True)
    mcp.call("check_extension", False, source=source, seed=2**32)
    mcp.call("check_extension", False, source=source, params={"shift": "5"})
    mcp.call("extension", False, id="jam.reply")
    assert mcp.call("project")["data"] == original
    print("Cadenza guide: live dry run, no implicit install, parameter type and seed bounds, no score or take change: OK")
    changes = [{"op": "transpose", "clip": 2, "notes": [first, second], "semitones": -12},
               {"op": "track", "track": 1, "pan": 0.25}]
    args = dict(label="Lower", edits=changes, if_revision=add["revision"])
    assert "Use edit" in mcp.call("propose", False, **args)["error"]
    for packet in [["propose", "tempo", "bpm=118"], [json.dumps(dict(op="propose", **args))]]:
        rejected = sp.run([EXE, "ctl", *packet], env=env, capture_output=True, timeout=5)
        assert rejected.returncode and b"Use edit" in rejected.stderr
    with socket.socket(socket.AF_UNIX) as wire:
        wire.connect(str(address))
        wire.sendall(json.dumps(dict(command=dict(op="propose", label="Lower", edits=changes), if_revision=add["revision"])).encode() + b"\n")
        assert "Use edit" in json.loads(wire.recv(4096))["Err"]
    mcp.call("recall_patch", False, name="Keys", track=1, propose=True, if_revision=add["revision"])
    assert mcp.call("project") == dict(ok=True, data=original, error=None, revision=add["revision"])
    take = mcp.call("edit", **args)
    rev = take["revision"]
    entry = mcp.call("history")["data"]["edits"][0]
    assert entry["author"] == "agent" and entry["label"] == "Lower"
    assert take["data"]["committed"] and take["data"]["undo"] == entry and take["data"]["label"] == entry["label"]
    assert not {"staged", "side", "pending"}.intersection(take["data"])
    lower = mcp.call("project")["data"]
    assert lower["tracks"][0]["pan"] == .25
    assert mcp.call("inspect", clip=2)["data"]["notes"][0][3] == 52
    assert "stale" in mcp.call("edit", False, **args)["error"].lower()
    point = mcp.call("checkpoint", name="Lower voicing", if_revision=rev)
    old = point["data"]["version"]
    undone = mcp.call("undo", if_revision=point["revision"])
    assert mcp.call("project")["data"] == original
    parent = mcp.call("versions")["data"]["current"]
    tempo = ctl("edit", "--label", "Slower", "--if-revision", str(undone["revision"]), "tempo", "bpm=90")
    assert tempo["data"]["label"] == "Slower" and tempo["data"]["committed"]
    branch = tempo["data"]["version"]
    rev = tempo["revision"]
    pages = []
    offset = 0
    while True:
        page = mcp.call("versions", offset=offset, limit=1, if_revision=rev)["data"]
        assert page["current"] == branch and len(page["versions"]) == 1
        pages.extend(page["versions"])
        offset = page["next_offset"]
        if not offset:
            break
        assert len(pages) < page["total"]
    rows = {row["version"]: row for row in pages}
    assert len(rows) == page["total"]
    assert rows[old]["checkpoint"] == "Lower voicing" and rows[old]["author"] == "agent"
    assert {old, branch} <= set(rows[parent]["children"]) and rows[parent]["preferred"] == branch
    mcp.call("restore", False, version=old, if_revision=undone["revision"])
    moved = ctl("restore", f"version={old}", "--if-revision", str(rev))
    assert mcp.call("project")["data"] == lower
    back = mcp.call("versions")["data"]["return_version"]
    assert back == branch
    moved = mcp.call("restore", version=back, if_revision=moved["revision"])
    assert mcp.call("project")["data"]["bpm"] == 90
    moved = mcp.call("undo", if_revision=moved["revision"])
    mcp.call("redo", False, version=parent, if_revision=moved["revision"])
    redo = mcp.call("redo", version=old, if_revision=moved["revision"])
    assert mcp.call("project")["data"] == lower
    mcp.call("undo", if_revision=redo["revision"])
    assert mcp.call("project")["data"] == original
    print("MCP, wire and CLI: retired previews refused, atomic failure, direct notes + pan, stale guard, checkpoint, sibling branches, return, targeted Redo: OK")


def peak_edges(mcp):
    path = Path(env["CADENCE_HOME"], "imports", "edges.wav")
    pcm = bytearray(48000 * 4)
    pcm[12000*4:12001*4] = b"\0\0\0\xb0"
    pcm[18000*4:18004*4] = b"\0\x50\0\0" * 2 + b"\0\xb0\0\0" * 2
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, 48000, 0, "NONE", ""))
        out.writeframes(pcm)
    saved = mcp.call("save", name="Before edges", if_revision=mcp.call("inspect")["revision"])
    fresh = mcp.call("new", if_revision=saved["revision"])
    loaded = mcp.call("import", name=path.name, beat=0, if_revision=fresh["revision"])
    track, = loaded["data"]["created"]["tracks"]
    step = mcp.call("project")["data"]["bpm"] / (60 * 48000)

    def scan(start, count):
        a = mcp.call("listen", track=track, start=start*step, beats=count*step, exact=True)["data"]["analysis"]
        assert a["frames"] == count and a["start_frame"] == start
        row, = a["tracks"]
        assert row["true_peak_dbtp"] >= row["peak_dbfs"]
        return row

    rev = loaded["revision"]
    for gain, risk in ((1.59985, False), (1.6, False), (1.60015, True)):
        rev = mcp.call("edit", if_revision=rev, label="Test threshold",
                       edits=[dict(op="track", track=track, gain=gain)])["revision"]
        for start, count in ((12000, 1), (11998, 3), (12000, 17)):
            row = scan(start, count)
            assert row["peak_frame"] == 12000 and row["peak_dbfs"] == row["true_peak_dbtp"] == 0
            assert row["over_0_dbtp"] is risk
    mcp.call("edit", if_revision=rev, label="Inter-sample test", edits=[dict(op="track", track=track, gain=1.5)])
    row = scan(18000, 4)
    assert row["peak_dbfs"] < 0 < row["true_peak_dbtp"] and row["over_0_dbtp"]
    print("Peak: 1/3/17-frame edge transients below, at and above unity; four-frame inter-sample overload.")


def listen(mcp):
    info = mcp.call("inspect")
    mcp.call("listen", False, side="b")
    mcp.call("listen", False, start=-1)
    a = mcp.call("listen", start=0, beats=4, if_revision=info["revision"])
    muted = mcp.call("edit", label="Mute", if_revision=info["revision"],
                     edits=[{"op": "track", "track": 1, "muted": True}])
    b = mcp.call("listen", start=0, beats=4, if_revision=muted["revision"])
    for silent, reply, revision in [(False, a, info["revision"]), (True, b, muted["revision"])]:
        assert reply["data"]["revision"] == reply["revision"] == revision
        assert "variation" not in reply["data"]
        analysis = reply["data"]["analysis"]
        assert analysis["silent"] == silent
        assert analysis["frames"] == round(48000 * 60 * 4 / 112)
        assert analysis["clipped_samples"] == 0 and analysis["preview"] is None
        assert len(analysis["tracks"]) == 1
    assert a["data"]["analysis"]["tracks"][0]["rms_dbfs"] > -100
    restored = mcp.call("undo", if_revision=muted["revision"])
    args = dict(name="cadence_listen", arguments=dict(start=0, beats=4, if_revision=restored["revision"], audio=True))
    result = mcp.rpc("tools/call", args)
    text, audio = result["content"]
    assert text["type"] == "text" and "wav_base64" not in text["text"]
    assert audio["mimeType"] == "audio/wav" and audio["type"] == "audio"
    wav = base64.b64decode(audio["data"], validate=True)
    assert wav == sp.check_output([EXE, "ctl", "listen", "start=0", "beats=4", "--wav"], env=env)
    with wave.open(io.BytesIO(wav)) as reader:
        assert reader.getframerate() == 24000 and reader.getnchannels() == 1 and reader.getsampwidth() == 2
        assert reader.getnframes() == (analysis["frames"] + 1) // 2
        assert any(reader.readframes(reader.getnframes()))
    mcp.rpc("initialize", {"protocolVersion": "2024-11-05"})
    assert mcp.rpc("tools/call", args)["isError"]
    mcp.rpc("initialize", {"protocolVersion": "2025-11-25"})
    print(f"Offline: {analysis['frames']} frames, audible, mute silent, Undo audible; WAV {len(wav)} bytes, MCP and ctl sha256 {hashlib.sha256(wav).hexdigest()}")


def studio_tools(mcp):
    initial = mcp.call("project")
    revision = initial["revision"]
    mcp.call("song", False, name="missing", if_revision=revision)
    mcp.call("sketch", False, cells="D4\nE4", start=0, if_revision=revision)
    mcp.call("sketch", False, cells="A4", repeats=9, start=0, if_revision=revision)
    mcp.call("preview", False, track=1, pitch=128)
    mcp.call("preview", False, track=1, pitch=60, seconds=15)
    mcp.call("preview", track=1, pitch=60, seconds=.05)
    mcp.call("panic")
    assert mcp.call("note_on", track=1, pitch=61)["data"]["held"] == 1
    assert mcp.call("note_off", track=1, pitch=61)["data"]["held"] == 0
    mcp.call("record", False, enabled=True)
    assert mcp.call("record", enabled=True, if_revision=revision)["data"]["recording"]
    mcp.call("note_on", track=1, pitch=72)
    time.sleep(.1)
    mcp.call("note_off", track=1, pitch=72)
    recorded = mcp.call("record", enabled=False, if_revision=revision)
    mcp.call("stop")
    assert recorded["revision"] > revision and not recorded["data"]["recording"]
    assert mcp.call("history")["data"]["edits"][0]["author"] == "agent"
    assert any(note[3] == 72 for note in mcp.call("inspect", clip=2)["data"]["notes"])
    rev = mcp.call("undo", if_revision=recorded["revision"])["revision"]
    assert mcp.call("project")["data"] == initial["data"]
    changes = [{"op": "automate", "track": 1, "param": "pan", "points": [{"beat": 1, "value": -.75}]},
               {"op": "tempo_point", "beat": .25, "bpm": 120},
               {"op": "patch", "track": 1, "patch": {"attack": .021}},
               {"op": "add_bus", "name": "Return", "tracks": [1], "return_fx": "tape"}]
    take = mcp.call("edit", label="Space", edits=changes, if_revision=rev)
    rev = take["revision"]
    bus, = take["data"]["created"]["tracks"]
    assert mcp.call("track", track=bus)["data"]["inserts"][0]["kind"] == "tape"
    assert mcp.call("track", track=1)["data"]["routing"]["sends"][0]["target"] == bus
    assert take["data"]["created"]["sends"] == [{"target": bus, "db": -12.0, "pre": False, "track": 1}]
    patch_schema = mcp.call("describe", operation="patch")["schema"]["properties"]["patch"]
    assert {"graph", "mods", "wave_a", "wave_b", "lfo_rate"} <= set(patch_schema["properties"]) and patch_schema["additionalProperties"] is False
    opts = dict(range="custom", start=0, end=.5, sample_rate=24000, if_revision=rev)
    plan = mcp.call("export", preview=True, **opts)["data"]["bounce"]
    assert "side" not in plan and "variation" not in plan and plan["sample_rate"] == 24000
    assert not list(Path(env["CADENCE_HOME"]).rglob("*.wav"))
    mcp.call("export", False, name="../escape", **opts)
    mcp.call("export", False, name="Mix", **dict(opts, if_revision=rev-1))
    mcp.call("export", False, name="Mix", if_side="b", **opts)
    written = mcp.call("export", name="Mix", **opts)["data"]
    target = Path(written["path"])
    assert target.parent == Path(env["CADENCE_HOME"], "exports")
    data = target.read_bytes()
    assert written["rendered_revision"] == rev and written["bytes"] == len(data)
    assert plan == written["bounce"] and plan["pcm_bytes"] == plan["frames"]*6 and plan["fits_wav"]
    assert data[:4] == b"RIFF" and data[8:12] == b"WAVE" and len(data) > 10000
    mcp.call("export", False, name="Mix", **opts)
    mcp.call("export", False, name="Mix", overwrite=True)
    assert target.read_bytes() == data
    plan = mcp.call("export", preview=True, format="flac", **opts)["data"]["bounce"]
    assert "side" not in plan and "variation" not in plan and not list(target.parent.glob("*.flac"))
    result = mcp.call("export", format="flac", name="Mix", **opts)["data"]
    encoded = Path(result["path"])
    assert encoded == target.with_suffix(".flac") and encoded.read_bytes()[:4] == b"fLaC"
    assert result["rendered_revision"] == rev and result["bounce"] == plan
    mcp.call("export", False, format="flac", name="Mix", **opts)
    if shutil.which("ffmpeg"):
        def decode(path):
            return sp.check_output(["ffmpeg", "-v", "error", "-i", path, "-f", "s24le", "-"])
        assert decode(target) == decode(encoded)
        print("MCP FLAC and WAV decoded to identical stereo PCM24:", plan["frames"], "frames")
    midi = dict(format="midi", name="Mix", range="custom", start=0, end=.5, if_revision=rev)
    plan = mcp.call("export", preview=True, **midi)["data"]["bounce"]
    assert plan["ppq"] == 960 and plan["ticks"] == 480 and plan["has_notes"]
    assert "sample_rate" not in plan and not list(target.parent.glob("*.mid"))
    mcp.call("export", False, tail="release", **midi)
    result = mcp.call("export", **midi)["data"]
    assert result["bounce"] == plan and result["rendered_revision"] == rev
    score = Path(result["path"])
    assert score == target.with_suffix(".mid") and score.name in mcp.call("files")["data"]["exports"]
    smf = score.read_bytes()
    assert smf[:10] == b"MThd\x00\x00\x00\x06\x00\x01" and smf[12:14] == b"\x03\xc0"
    assert len(smf) == result["bytes"] and b"CadenceTime" in smf
    assert smf.count(b"\xff\x51\x03") >= 2 and b"\xff\x58\x04" in smf
    mcp.call("export", False, **midi)
    print("MCP MIDI: revision-pinned preview, 960 PPQ type-1 score, conductor, exact path, release and overwrite refused: OK")
    stems = dict(**opts, name="Mix", format="stems")
    plan = mcp.call("export", preview=True, **stems)["data"]["bounce"]
    budget = plan["zip_upper_bytes"]
    assert plan["fits_zip"] and "side" not in plan and "variation" not in plan
    for invalid in [-1, 1.5, "1", budget-1]:
        mcp.call("export", False, max_zip_bytes=invalid, **stems)
    assert not list(target.parent.glob("*.zip"))
    result = mcp.call("export", max_zip_bytes=budget, **stems)["data"]
    assert result["rendered_revision"] == rev and result["bounce"] == plan
    path = Path(result["path"])
    assert path == target.with_suffix(".zip") and path.stat().st_size == result["bytes"] <= budget
    with zipfile.ZipFile(path) as archive:
        assert archive.testzip() is None
        manifest = json.loads(archive.read("manifest.json"))
        assert result["manifest"] == manifest and str(root) not in json.dumps(manifest)
        assert manifest["tracks"] and manifest["stem_encoding"] == "float32"
        assert archive.read("Reference.wav")[-plan["frames"]*6:] == data[-plan["frames"]*6:]
    mcp.call("export", False, max_zip_bytes=budget, **stems)
    print("MCP stems: ZIP budget, revision-pinned preview, receipt, manifest, CRC, reference PCM identical to standalone WAV and no-clobber: OK")
    mcp.call("undo", if_revision=rev)
    assert mcp.call("project")["data"] == initial["data"]
    print("Preview, panic, note on/off, agent recording and Undo, automation, patch, bus, revision-pinned WAV export and no-clobber: OK")


def phrases(mcp, clip, revision):
    original = mcp.call("project")["data"]
    region = dict(clip=clip, start=0, beats=4)
    assert mcp.call("phrases", **region)["data"]["found"]["repeats"] == 2
    link = dict(kind="link", **region)
    mcp.call("phrase", False, action=link)
    mcp.call("phrase", False, action=dict(link, bad=True), if_revision=revision)

    def commit(op, **fields):
        nonlocal revision
        result = mcp.call(op, if_revision=revision, **fields)
        revision = result["revision"]
        return result["data"]

    prior = revision
    linked = commit("phrase", action=link)
    row, = linked["phrases"]
    key = row["phrase"]
    assert row["author"] == "agent" and revision > prior
    unlink = dict(kind="unlink", phrase=key)
    mcp.call("phrase", False, action=unlink, if_revision=prior)
    note, twin = [r["notes"][0] for r in row["repeats"]]
    pitch = dict(kind="pitch", phrase=key, note=note, pitch=66)
    take = commit("phrase", action=pitch)
    assert take["committed"] and take["repeats"] == 2
    pitch_version = take["version"]
    assert "pending" not in mcp.call("phrases", phrase=key)["data"]
    assert mcp.call("phrases", phrase=key)["data"]["phrases"][0]["shared"][0]["pitch"] == 66
    commit("undo")
    assert mcp.call("phrases", phrase=key)["data"] == linked
    assert mcp.call("project")["data"] == original
    commit("edit", edits=[dict(op="note", clip=clip, note=note, pitch=65)])
    take = commit("phrase", action=dict(kind="carry", phrase=key, repeat=1, only=[dict(note=note, field="pitch")]))
    assert take["committed"] and take["repeats"] == 1
    notes = {n["id"]: n for n in mcp.call("clip", clip=clip)["data"]["notes"]}
    assert notes[note]["pitch"] == notes[twin]["pitch"] == 65
    commit("undo")
    commit("undo")
    assert commit("phrase", action=unlink)["unlinked"] == key
    assert not mcp.call("phrases")["data"]["phrases"]
    assert commit("phrase", action=dict(kind="copy", clip=clip, copies=1))["committed"]
    copy_version = mcp.call("versions")["data"]["current"]
    assert len(mcp.call("phrases")["data"]["phrases"][0]["repeats"]) == 2
    commit("undo")
    assert not mcp.call("phrases")["data"]["phrases"]
    assert mcp.call("project")["data"] == original
    commit("restore", version=pitch_version)
    assert not mcp.call("phrases")["data"]["phrases"]
    commit("restore", version=copy_version)
    assert len(mcp.call("phrases")["data"]["phrases"][0]["repeats"]) == 2
    commit("undo")
    print("MCP linked Sketch: link, pitch, carry, unlink on inactive branch, copy, branch restore and exact Undo: OK")
    return revision


def ideas(mcp, revision):
    fresh = mcp.call("new", if_revision=revision)
    original = mcp.call("project")["data"]
    rev = fresh["revision"]
    clip = fresh["data"]["selection"]["clip"]
    palette = mcp.call("chord_palette", key="F#m", clip=clip)
    assert palette["revision"] == rev and palette["data"]["chords"][0]["notes"] == ["F#", "A", "C#"]
    mcp.call("chords", False, degrees=[8], if_revision=rev)
    for op, args, equivalent in [
        ("idea", dict(kind="start", style="pocket", seed=17), ["idea", "start", "style=pocket", "seed=17"]),
        ("chords", dict(key="F#m", degrees=[1, 6, 3, 7], feel="ripple"),
         ["chords", "key=F#m", "degrees=[1,6,3,7]", "feel=ripple"]),
    ]:
        mcp.call(op, False, **args)
        take = mcp.call(op, if_revision=rev, **args)
        assert take["data"]["committed"]
        mcp.call(op, False, if_revision=rev, **args)
        assert not mcp.call("listen", beats=4)["data"]["analysis"]["silent"]
        before = mcp.call("project")["data"]
        rev = mcp.call("undo", if_revision=take["revision"])["revision"]
        assert mcp.call("project")["data"] == original
        assert mcp.call("listen", beats=4)["data"]["analysis"]["silent"]
        replay = ctl(*equivalent, "--if-revision", str(rev))
        after = mcp.call("project")["data"]
        old, new = take["data"]["created"], replay["data"]["created"]
        for field in ["notes", "clips", "tracks"]:
            assert set(old[field]).isdisjoint(new[field])
        for document in [before, after]:
            for track in document["tracks"]:
                track.pop("id")
                for part in track["clips"]:
                    part.pop("id")
                    for note in part["notes"]:
                        note.pop("id")
        assert before == after
        rev = mcp.call("undo", if_revision=replay["revision"])["revision"]
        assert mcp.call("project")["data"] == original
    print("Start and Ripple: same music through MCP/CLI, fresh IDs on each branch, audible, exact Undo to silence: OK")
    return rev


def my_chains(mcp, track, key):
    before = mcp.call("project")
    revision = before["revision"]
    mcp.call("save_chain", name="Print", if_revision=revision)
    curve = [dict(beat=0, value=.2), dict(beat=4, value=.6)]
    edits = [dict(op="duck", track=track, sidechain=dict(source=key, depth_db=0)),
             dict(op="inserts", track=track, effects=[
                 dict(kind="bus_comp", params=dict(external=1), mix=.4, mix_curve=curve),
                 dict(kind="relay", bypass=True, params=dict(feedback=.12),
                      param_curve=dict(key="feedback", points=curve))])]
    setup = mcp.call("edit", label="Keyed rack", edits=edits, if_revision=revision)["revision"]
    mcp.call("save_chain", False, name="Air", track=track, if_revision=revision)
    saved = mcp.call("save_chain", name="Air", track=track, if_revision=setup)
    assert saved["revision"] == setup
    assert {"Air.cadence-chain", "Print.cadence-chain"} <= set(ctl("files")["data"]["chains"])
    mcp.call("save_chain", False, name="Air.cadence-chain", track=track, if_revision=setup)
    mcp.call("recall_chain", False, name="Air", track=None, if_revision=setup)
    mcp.call("recall_chain", False, name="Air", track=key, if_revision=setup)
    target = mcp.call("project")
    assert target["revision"] == setup
    applied = ctl("recall_chain", "name=Air.cadence-chain", f"track={track}", "--if-revision", str(setup))
    assert applied["data"]["committed"] and applied["data"]["undo"]["author"] == "agent"
    strip = mcp.call("mix", track=track)["data"]["tracks"][0]
    comp, echo = strip["inserts"]
    assert comp["mix"] == .4 and not comp.get("mix_curve") and echo["bypass"]
    assert echo["params"]["feedback"] == .12 and not echo.get("param_curve")
    assert strip["routing"]["duck"]["source"] == key
    step = mcp.call("undo", if_revision=applied["revision"])
    assert mcp.call("project")["data"] == target["data"]
    step = mcp.call("undo", if_revision=step["revision"])
    assert mcp.call("project")["data"] == before["data"]
    mcp.call("save_chain", name="Print", track=None, overwrite=True, if_revision=step["revision"])
    print("Chains: guarded save, file list, static recall, wet removal, key refusal, named Undo, explicit overwrite.")


def stock(mcp):
    library = mcp.call("library")["data"]
    bank = mcp.call("production")["data"]
    catalog = Path(__file__).resolve().parents[1] / "catalog" / "production"
    banks = [json.loads(path.read_bytes()) for path in sorted(catalog.glob("*.json"))]
    for key in ("devices", "presets", "chains"):
        assert bank[key] == [row for group in banks for row in group[key]], key
    songs = [row for row in library["songs"] if not row.get("template") and not row.get("mix")]
    presets = {row["name"]: row["patch"]["instrument"] for row in bank["presets"]}
    classic = [row for row in library["presets"] if row["name"] not in presets]
    assert [len(songs), len(classic), len(library["graphs"]), len(library["fx_graphs"])] == [6, 64, 7, 4]
    assert len(library["presets"]) == 64 + len(bank["presets"])
    assert {p["name"]: p["instrument"] for p in library["presets"] if p["name"] in presets} == presets
    assert library["devices"] == bank["devices"] and library["chains"] == bank["chains"]
    templates = [row for row in library["songs"] if row.get("template")]
    assert mcp.call("sounds", type="template")["data"]["total"] == len(templates)
    assert mcp.call("sounds", type="song")["data"]["total"] == 6
    mixes = [row for row in library["songs"] if row.get("mix")]
    assert mcp.call("sounds", type="mix")["data"]["matches"] == [dict(row, type="mix") for row in mixes]
    assert len(songs) + len(templates) + len(mixes) == len(library["songs"])
    for row in mixes:
        assert row["origin"] in {song["name"] for song in songs}
        assert dict(row, type="mix") in mcp.call("sounds", type="mix", query=row["origin"])["data"]["matches"]
    for kind in ("instrument", "effect", "preset", "chain"):
        rows = library[kind + "s"] if kind in ("preset", "chain") else [d for d in bank["devices"] if d["type"] == kind]
        names = []
        while True:
            page = mcp.call("sounds", type=kind, offset=len(names), limit=8)["data"]
            assert page["total"] == len(rows)
            names.extend(r["name"] for r in page["matches"])
            if page["next_offset"] is None:
                break
            assert page["matches"] and page["next_offset"] == len(names) < len(rows)
        assert names == [row["name"] for row in rows]
    for row in bank["devices"]:
        kind = row["kind"]
        detail = mcp.call("production", kind=kind)["data"]
        assert detail["devices"] == [row]
        assert detail["presets"] == [p for p in bank["presets"] if p["patch"]["instrument"] == kind]
        assert detail["chains"] == [c for c in bank["chains"] if any(fx["kind"] == kind for fx in c["effects"])]
        assert mcp.call("sounds", type=row["type"], name=row["name"])["data"]["matches"] == [row]
    assert "pcm_f32le" not in json.dumps(library)
    print("Bank: source, paging, names and per-device visibility:", {k: len(v) for k, v in bank.items()})
    return bank


def monitoring(mcp, revision):
    before = mcp.call("project")
    history = mcp.call("history")
    initial = mcp.call("inspect")["data"]["transport"]
    assert initial["monitor"] == "stereo" and not initial["playing"]
    opts = dict(range="custom", start=0, end=2, if_revision=revision)
    scan = mcp.call("listen", exact=True, **opts)["data"]["analysis"]
    reference = mcp.call("export", name="Monitor Stereo", format="wav", **opts)["data"]["path"]
    assert "Stale" in mcp.call("monitor", False, mode="mono", if_revision=revision-1)["error"]
    assert mcp.call("status")["data"]["transport"]["monitor"] == "stereo"
    for mode in ("mono", "sides", "small"):
        result = mcp.call("monitor", mode=mode)
        assert result["revision"] == revision and result["data"] == {"monitor": mode, "output": initial["output"]}
        live = ctl("inspect")["data"]["transport"]
        assert live["monitor"] == live["audio_io"]["output"]["monitor"] == mode and not live["playing"]
    assert mcp.call("listen", exact=True, **opts)["data"]["analysis"] == scan
    filtered = mcp.call("export", name="Monitor Small", format="wav", **opts)["data"]["path"]
    assert Path(reference).read_bytes() == Path(filtered).read_bytes()
    assert mcp.call("project") == before and mcp.call("history") == history
    reset = ctl("monitor", "mode=stereo", "--if-revision", str(revision))
    assert reset["revision"] == revision and reset["data"]["monitor"] == "stereo"
    print("Monitor: live modes and reset, no playback, revision/history stable; same Listen scan and WAV.")


def motion(mcp, track):
    schema = ctl("describe", "insert")["schema"]["properties"]["param_curve"]
    assert schema == ctl("describe", "inserts")["schema"]["properties"]["effects"]["items"]["properties"]["param_curve"]
    supported = {row["properties"]["key"]["const"] for row in schema["oneOf"]}
    assert supported == {"feedback", "width_pct", "hp_hz", "lp_hz", "low_db", "bell1_db", "bell2_db", "bell3_db", "high_db"}
    snapshot = mcp.call("project")
    rev = snapshot["revision"]
    ride = dict(key="feedback", points=[dict(beat=0, value=.18), dict(beat=2, value=.48), dict(beat=3, value=.18)])
    wet = [dict(beat=0, value=.15), dict(beat=4, value=.2)]
    slot = dict(kind="relay", mix=.1, mix_curve=wet, params=dict(feedback=.12), param_curve=ride)
    action = dict(op="inserts", track=track, effects=[slot, dict(kind="oxide")])
    def edit(index, **values):
        return dict(op="insert", track=track, index=index, **values)

    for bad in [None, dict(key="duck", points=wet), dict(key="feedback", points=wet[::-1]),
                dict(key="feedback", points=[dict(beat=0, value=.901)])]:
        mcp.call("edit", False, label="Invalid ride", if_revision=rev, edits=[action, edit(0, param_curve=bad)])
    assert mcp.call("project") == snapshot
    on = mcp.call("edit", label="Echo throw", if_revision=rev, edits=[action, edit(0, move_to=1)])
    rev = on["revision"]
    def strip():
        return mcp.call("mix", track=track)["data"]["tracks"][0]

    def tap():
        return sp.check_output([EXE, "ctl", "listen", "start=0", "beats=6", f"track={track}", "preview_strip=true",
                                "stereo=true", "exact=true", "--wav"], env=env)

    moved = strip()
    assert moved["inserts"][1]["param_curve"] == ride and moved["inserts"][1]["mix_curve"] == wet
    assert moved["slots"][1]["param_automated"] == "feedback" and moved["slots"][1]["param_static"] == .12
    printed = tap()
    change = mcp.call("edit", label="Set fallback", if_revision=rev, edits=[edit(1, params=dict(feedback=.04))])
    assert strip()["slots"][1]["param_static"] == .04 and tap() == printed
    off = mcp.call("edit", label="Release feedback", if_revision=change["revision"],
                   edits=[edit(1, param_curve=dict(key="feedback", points=[]))])
    result = strip()
    assert "param_automated" not in result["slots"][1] and result["inserts"][1]["mix_curve"] == wet
    assert tap() != printed
    rev = mcp.call("undo", if_revision=off["revision"])["revision"]
    assert tap() == printed
    rev = mcp.call("undo", if_revision=rev)["revision"]
    mcp.call("undo", if_revision=rev)
    assert mcp.call("project")["data"] == snapshot["data"]
    print("Movement: descriptors, atomic refusal, two lanes on move, static fallback, audible release and exact Undo.")


def fader_trim(mcp, track):
    def apply(label, *edits):
        return mcp.call("edit", if_revision=mcp.call("inspect")["revision"], label=label, edits=edits)

    def tap():
        return sp.check_output([EXE, "ctl", "listen", f"track={track}", "start=0", "beats=4",
                                "stereo=true", "preview_strip=true", "--wav"], env=env)

    points = [dict(beat=0, value=.7), dict(beat=4, value=.3)]
    gain = dict(op="automate", track=track, param="gain", points=points)
    wet = dict(op="insert", track=track, index=0, mix_curve=points)
    dry = mcp.call("project")["data"]
    apply("Ride", gain, wet)
    original = tap()
    apply("Change fallbacks", dict(op="track", track=track, gain=0), dict(op="insert", track=track, index=0, mix=0))
    assert tap() == original
    fallbacks = mcp.call("project")["data"]
    result = apply("Lower the ride", dict(op="track", track=track, trim_db=-6))
    assert result["data"]["undo"]["label"] == "Lower the ride"
    focused = mcp.call("mix", track=track)["data"]["tracks"][0]
    for strip in [focused, mcp.call("inspect", track=track)["data"]]:
        assert strip["trim_db"] == -6 and strip["gain_automated"] and strip["gain"] == 0
        assert strip["slots"][0]["wet_source"] == "mix_curve" and strip["slots"][0]["mix"] == 0
        assert strip["inserts"][0]["mix_curve"] == points
    assert gain["points"] == next(a["points"] for a in mcp.call("track", track=track)["data"]["automation"]
                                  if a["param"] == "gain")
    lowered = tap()
    assert lowered != original
    def peak(wav):
        return max(abs(int.from_bytes(wav[i:i+3], "little", signed=True)) for i in range(44, len(wav), 3))
    assert abs(peak(lowered) - peak(original)*10**(-6/20)) < 2
    back = mcp.call("undo", if_revision=result["revision"])
    assert mcp.call("project")["data"] == fallbacks and tap() == original
    back = mcp.call("undo", if_revision=back["revision"])
    mcp.call("undo", if_revision=back["revision"])
    assert mcp.call("project")["data"] == dry
    print("Fader: gain and wet fallbacks inaudible under curves; −6 dB trim measured and reversed in one Undo.")


def slice_to_chop(mcp, kit):
    source = Path(env["CADENCE_HOME"], "imports", "Kit.wav")
    source.write_bytes(sp.check_output([EXE, "ctl", "listen", "start=0", "beats=8", f"track={kit}",
                                        "preview_strip=true", "stereo=true", "exact=true", "--wav"], env=env))
    loaded = mcp.call("import", name=source.name, beat=4, if_revision=mcp.call("inspect")["revision"])
    clip, = loaded["data"]["created"]["clips"]
    revision = loaded["revision"]
    original = mcp.call("clip", clip=clip)["data"]
    selection = mcp.call("inspect")["data"]["selection"]
    before = mcp.call("project")
    assert "Stale" in mcp.call("slice", False, clip=clip, if_revision=revision-1)["error"]
    mcp.call("slice", False, clip=before["data"]["tracks"][0]["clips"][0]["id"], if_revision=revision)
    assert mcp.call("project") == before and mcp.call("inspect")["data"]["selection"] == selection
    sliced = mcp.call("slice", clip=clip, if_revision=revision)
    data = sliced["data"]
    track, part = data["track"], data["clip"]
    assert data["created"] == dict(tracks=[track], clips=[part], notes=[])
    assert data["committed"] and data["undo"]["author"] == "agent" and data["source_clip"] == clip
    assert data["root"] == 60 and 2 <= data["pads"] <= 8 and len(data["cuts"]) == data["pads"]-1
    assert all(a < b for a, b in zip([0]+data["cuts"], data["cuts"]+[100]))
    selected = mcp.call("inspect")["data"]["selection"]
    assert (selected["track"], selected["clip"]) == (track, part)
    empty = mcp.call("clip", clip=part)["data"]
    assert not empty["notes"] and not empty.get("performance") and empty["start"] == original["start"]
    assert mcp.call("clip", clip=clip)["data"] == original
    patch = mcp.call("mix", track=track)["data"]["tracks"][0]["patch"]
    assert patch["instrument"] == "chop" and patch["sample"]["frame_count"] == original["media"]["frame_count"]
    assert patch["sample_start"] == data["sample_start"] and patch["sample_end"] == data["sample_end"]
    params = patch["params"]
    assert (params["map"], params["root"], params["slices"]) == (1, 60, data["pads"])
    assert [params[f"cut_{i}"] for i in range(1, data["pads"])] == data["cuts"]
    assert "pcm_f32le" not in json.dumps([patch, data])
    after = mcp.call("project")["data"]
    assert after["tracks"][:-1] == before["data"]["tracks"]
    undone = mcp.call("undo", if_revision=sliced["revision"])
    assert mcp.call("project")["data"] == before["data"]
    redone = mcp.call("redo", if_revision=undone["revision"])
    assert mcp.call("project")["data"] == after
    saved = mcp.call("save", name="Chop pads", if_revision=redone["revision"])
    fresh = mcp.call("new", if_revision=saved["revision"])
    opened = mcp.call("open", name="Chop pads", if_revision=fresh["revision"])
    assert mcp.call("project")["data"] == after
    limited = ctl("slice", f"clip={clip}", "pads=2", "--if-revision", str(opened["revision"]))
    assert limited["data"]["pads"] == 2
    mcp.call("undo", if_revision=limited["revision"])
    print(f"Chop: {data['pads']} pads from existing kit; empty clip, dry source, Undo/Redo, save/reopen, CLI cap.")


def production(mcp):
    bank = stock(mcp)
    devices = {d["kind"]: d for d in bank["devices"]}
    assert {"chop", "alloy", "bus_comp", "peak_limit", "atrium"} <= devices.keys()
    preset = next(p for p in bank["presets"] if p["patch"]["instrument"] == "alloy")
    chain = next(c for c in bank["chains"] if len(c["effects"]) == 1 and c["effects"][0]["kind"] == "atrium")
    assert mcp.call("sounds", name=chain["name"])["data"]["matches"][0]["effects"] == chain["effects"]
    assert mcp.call("sounds", name=preset["name"])["data"]["matches"][0]["patch"]["instrument"] == "alloy"
    assert mcp.call("sounds", type="preset", query="alloy")["data"]["total"] > 0
    revision = mcp.call("inspect")["revision"]
    rev = mcp.call("song", name="Apricot Radio", if_revision=revision)["revision"]
    before = mcp.call("project")["data"]
    monitoring(mcp, rev)
    tracks = {t["name"]: t["id"] for t in before["tracks"]}
    fader_trim(mcp, tracks["Call sign"])
    rev = mcp.call("inspect")["revision"]
    kit, vox = tracks["Kick & snap"], tracks["Vox chops"]
    my_chains(mcp, vox, kit)
    rev = mcp.call("inspect")["revision"]
    sample = mcp.call("mix", track=vox)["data"]["tracks"][0]["patch"]["sample"]
    assert sample["frame_count"] > 0 and "pcm_f32le" not in sample
    motion(mcp, tracks["Call sign"])
    rev = mcp.call("inspect")["revision"]
    curve = [{"beat": 0, "value": 0.08}, {"beat": 6, "value": 0.24}]
    label = "Dry drums, rising plate"
    edits = [
        dict(op="preset", track=kit, name=preset["name"]),
        dict(op="patch", track=kit, patch=dict(params=dict(kick_hz=54))),
        dict(op="patch", track=vox, patch=dict(instrument="chop", params=dict(map=0, shot=0))),
        dict(op="chain", track=vox, name=chain["name"]),
        dict(op="insert", track=vox, index=0, params=dict(predelay_ms=39), mix_curve=curve),
        dict(op="insert", track=vox, kind="bus_comp", mix=0.5),
        dict(op="insert", track=vox, index=0, move_to=1),
        dict(op="insert", track=vox, index=0, bypass=True),
        dict(op="insert", track=None, kind="peak_limit", params=dict(ceiling_db=-1.5)),
    ]
    bad = dict(op="insert", track=vox, index=1, params=dict(bogus=1))
    mcp.call("edit", False, if_revision=rev, label=label, edits=edits + [bad])
    assert mcp.call("project")["data"] == before
    applied = mcp.call("edit", if_revision=rev, label=label, edits=edits)
    assert applied["data"]["committed"] and applied["data"]["undo"]["label"] == label
    assert "Stale" in mcp.call("edit", False, if_revision=rev, label=label, edits=edits)["error"]
    current = applied["revision"]
    after = mcp.call("project", if_revision=current)["data"]
    assert [t["clips"] for t in after["tracks"]] == [t["clips"] for t in before["tracks"]]
    strip = ctl("mix", f"track={vox}", "--if-revision", str(current))["data"]["tracks"][0]
    assert strip["patch"]["sample"] == sample and strip["patch"]["instrument"] == "chop"
    bypass, plate = strip["inserts"]
    assert bypass["bypass"] and plate["mix_curve"] == curve and plate["params"]["predelay_ms"] == 39
    assert mcp.call("mix", track=kit)["data"]["tracks"][0]["patch"]["params"]["kick_hz"] == 54
    window = dict(start=0, beats=8, exact=True, if_revision=current)
    scan = mcp.call("listen", track=vox, section_beats=4, **window)["data"]["analysis"]
    source, = scan["tracks"]
    assert source["insert_gr"] == [dict(index=0, kind="bus_comp", scope="full", peak_reduction_db=None)]
    assert source["id"] == vox and source["integrated_lufs"] is not None and len(scan["sections"]) == 2
    assert scan["sections"][0]["end_frame"] == scan["sections"][1]["start_frame"]
    assert scan["from_origin"]
    for tap in (scan, source):
        assert tap["true_peak_dbtp"] >= tap["peak_dbfs"]
    assert abs(sum(scan["spectrum"]["power_pct"]) - 100) <= .04
    master = mcp.call("listen", master_only=True, **window)["data"]["analysis"]
    assert scan["insert_gr"] == master["insert_gr"]
    assert scan["insert_gr"][-1]["kind"] == "peak_limit"
    for key in ["spectrum", "integrated_lufs", "true_peak_dbtp", "stereo", "crest_db", "mono_delta_db"]:
        assert scan[key] == master[key], key
    audio = mcp.rpc("tools/call", dict(name="cadence_listen", arguments=dict(window, audio=True, stereo=True)))
    wav = base64.b64decode(audio["content"][1]["data"], validate=True)
    tap = dict(window, audio=True, stereo=True, track=vox, preview_strip=True, preview_trim_db=-6)
    audition = mcp.rpc("tools/call", dict(name="cadence_listen", arguments=tap))
    measured = json.loads(audition["content"][0]["text"])["data"]["analysis"]
    assert measured["preview"]["tap"] == "post_fader" and measured["preview"]["track"] == vox
    assert measured["tracks"] == [source] and measured["integrated_lufs"] == scan["integrated_lufs"]
    preview = base64.b64decode(audition["content"][1]["data"], validate=True)
    assert preview != wav and len(preview) == len(wav)
    mcp.call("listen", False, audio=True, preview_trim_db=3)
    mcp.call("listen", False, audio=True, preview_strip=True)
    exported = mcp.call("export", name="Stereo proof", range="custom", start=0, end=8,
                        tail="exact", format="wav", sample_rate=48000, if_revision=current)
    assert wav == Path(exported["data"]["path"]).read_bytes()
    mcp.call("save", name="Studio proof", if_revision=current)
    back = mcp.call("undo", if_revision=current)
    assert mcp.call("project")["data"] == before
    sibling = mcp.call("edit", label="No plate", if_revision=back["revision"],
                       edits=[dict(op="track", track=vox, reverb=0)])
    chosen = mcp.call("restore", version=applied["data"]["version"], if_revision=sibling["revision"])
    assert mcp.call("project")["data"] == after
    fresh = mcp.call("new", if_revision=chosen["revision"])
    mcp.call("open", name="Studio proof", if_revision=fresh["revision"])
    assert mcp.call("project")["data"] == after
    reduction(mcp, kit, tracks["Heel bass"])
    tune(mcp, tracks["Call sign"])
    slice_to_chop(mcp, kit)
    print("Stock controls: sparse edits, atomic rejection, single Undo, branches, save and reopen; unchanged clips.")
    print(f"Stereo preview = exact export ({len(wav)} bytes); strip, sections and master-only scan verified.")


def reduction(mcp, kit, bass):
    driven = dict(threshold_db=-60, ratio=10, range_db=6, attack_ms=.1)
    effects = [
        dict(kind="low_cut"),
        dict(kind="dynamic_eq", params=dict(driven, freq_hz=70, external=1)),
        dict(kind="bus_comp", mix=.5, params=driven),
        dict(kind="peak_limit", mix=0),
        dict(kind="dynamic_eq", params=dict(mode=1, listen=1)),
        dict(kind="bus_comp", params=dict(ratio=1)),
    ]
    edits = [
        dict(op="duck", track=bass, sidechain=dict(source=kit, depth_db=0, pre=True)),
        dict(op="inserts", track=bass, effects=effects),
        dict(op="inserts", effects=[dict(kind="bus_comp", params=driven, mix_curve=[
            dict(beat=0, value=1), dict(beat=1, value=1), dict(beat=1.9, value=0)]),
            dict(kind="peak_limit", params=dict(input_db=18, ceiling_db=-3))]),
    ]
    current = mcp.call("inspect")["revision"]
    rev = mcp.call("edit", label="Measure dynamics", if_revision=current, edits=edits)["revision"]
    window = dict(if_revision=rev, start=0, beats=4, section_beats=2, exact=True)
    scan = mcp.call("listen", track=bass, **window)["data"]["analysis"]
    strip, = scan["tracks"]
    assert strip["reduction_source"] == "routing.duck" and strip["max_reduction_db"] == 0
    slots = strip["insert_gr"]
    assert [v["index"] for v in slots] == [1, 2, 3, 4, 5]
    assert [v["scope"] for v in slots] == ["band", "full", "full", "high", "full"]
    assert [v["peak_reduction_db"] for v in slots] == [6, 2.49, None, None, 0], slots
    comp, limiter = scan["insert_gr"]
    assert comp["peak_reduction_db"] == 6 and limiter["peak_reduction_db"] > 0
    master = mcp.call("listen", master_only=True, **window)["data"]["analysis"]
    assert master["insert_gr"] == scan["insert_gr"]
    for section, wide in zip(scan["sections"], master["sections"], strict=True):
        cut = mcp.call("listen", start=section["start"], beats=2, exact=True, track=bass)["data"]["analysis"]
        assert section["insert_gr"] == cut["insert_gr"] == wide["insert_gr"]
        assert section["track_gr"] == [dict(id=bass, insert_gr=cut["tracks"][0]["insert_gr"])]
    assert scan["sections"][1]["insert_gr"][0]["peak_reduction_db"] is None
    print("Insert GR: wet blend, inactive vs unity, scope, duck, aligned section cuts and master lookahead verified.")


def tune(mcp, source):
    def finish(start):
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            info = mcp.call("inspect")
            state = info["data"]["stretch"]
            assert state["job"] == start["data"]["job"] and state["mode"] == "tune"
            if state["state"] not in ("rendering", "cancelling"):
                assert state["revision"] == info["revision"]
                return state
            time.sleep(.03)
        raise TimeoutError(state)

    folder = Path(env["CADENCE_HOME"], "imports")
    line = folder / "Call sign.wav"
    line.write_bytes(sp.check_output([EXE, "ctl", "listen", "start=0", "beats=8", f"track={source}",
                                      "preview_strip=true", "stereo=true", "exact=true", "--wav"], env=env))
    loaded = mcp.call("import", name=line.name, if_revision=mcp.call("inspect")["revision"])
    clip, = loaded["data"]["created"]["clips"]
    rev = loaded["revision"]
    before = mcp.call("project")
    dry = mcp.call("clip", clip=clip)["data"]
    mcp.call("stretch", False, clip=clip, mode="tune", if_revision=rev-1)
    started = mcp.call("stretch", mode="tune", clip=clip, if_revision=rev)
    mcp.call("cancel_stretch", job=started["data"]["job"], if_revision=rev)
    assert finish(started)["state"] == "cancelled"
    assert mcp.call("project") == before
    args = dict(amount=.6, retune_ms=85, vibrato=.9, root=9, scale="minor", voice_range="high")
    ready = finish(mcp.call("stretch", mode="tune", clip=clip, if_revision=rev, **args))
    assert ready["state"] == "ready" and ready["committed"] and ready["voiced_seconds"] > 0, ready
    assert ready["undo"]["author"] == "agent" and "Tune" in ready["undo"]["label"]
    corrected = mcp.call("clip", clip=clip)["data"]
    assert corrected["audio"]["original"]["source"] == dry["audio"]["source"] != corrected["audio"]["source"]
    assert corrected["length"] == dry["length"] and corrected["media"]["frame_count"] == dry["media"]["frame_count"]
    mcp.call("stretch", False, mode="tune", clip=clip, if_revision=ready["revision"])
    undone = mcp.call("undo", if_revision=ready["revision"])
    assert mcp.call("project")["data"] == before["data"]
    redone = mcp.call("redo", if_revision=undone["revision"])
    assert mcp.call("clip", clip=clip)["data"] == corrected
    restored = ctl("stretch", f"clip={clip}", "restore=true", "--if-revision", str(redone["revision"]))
    assert restored["data"]["state"] == "ready" and mcp.call("clip", clip=clip)["data"] == dry
    silence = folder / "Silence.wav"
    with wave.open(str(silence), "wb") as output:
        output.setparams((1, 2, 48000, 0, "NONE", ""))
        output.writeframes(bytes(96000))
    loaded = mcp.call("import", name=silence.name, if_revision=restored["revision"])
    silent = mcp.call("project")
    failed = finish(mcp.call("stretch", mode="tune", if_revision=loaded["revision"]))
    assert failed["state"] == "failed" and failed["error"], failed
    assert mcp.call("project") == silent
    print(f"Tune: {ready['voiced_seconds']} voiced seconds, fixed length, cancel, Undo, redo, restore and silence refusal.")


def catalog(mcp):
    stock(mcp)
    mcp.call("save", if_revision=mcp.call("inspect")["revision"], name="Before")
    rev = ideas(mcp, mcp.call("inspect")["revision"])
    song = mcp.call("song", name="Moth Atlas", if_revision=rev)
    project = mcp.call("project")["data"]
    assert project["name"] == "Moth Atlas"
    sketch = mcp.call("sketch", cells="E4:1/2 G4:1/2 D5 B4 G4", start=0, repeats=2, if_revision=song["revision"])
    assert sketch["data"]["beats"] == 8
    clip, = sketch["data"]["created"]["clips"]
    assert mcp.call("inspect", clip=clip)["data"]["total"] == 10
    assert sketch["data"]["committed"]
    revision = phrases(mcp, clip, sketch["revision"])
    mcp.call("undo", if_revision=revision)
    assert mcp.call("project")["data"] == project
    print("Factory Moth Atlas, two-pass Linen Tines Sketch, ten editable notes, exact Undo: OK")


def review(mcp):
    initial = mcp.call("project")
    revision = initial["revision"]
    original = initial["data"]
    recipes = mcp.call("describe", operation="recipes")["recipes"]
    for recipe in recipes:
        applied = mcp.call("edit", **recipe, if_revision=revision)
        revision = mcp.call("undo", if_revision=applied["revision"])["revision"]
    assert mcp.call("project")["data"] == original
    print(f"Applied and undid {len(recipes)} documented recipes")
    notes = [{k: v for k, v in note.items() if k != "id"} for note in original["tracks"][0]["clips"][0]["notes"]]
    rewrite = dict(op="replace_notes", clip=2, notes=notes)
    rep = mcp.call("edit", label="Replace", edits=[rewrite], if_revision=revision)
    assert len(rep["data"]["created"]["notes"]) == len(notes)
    assert len(mcp.call("inspect", clip=2)["data"]["notes"]) == len(notes)
    rev = mcp.call("undo", if_revision=rep["revision"])["revision"]
    assert not mcp.call("plugins")["data"]["devices"]
    mcp.call("plugins", False, path="Calibration.clap")
    mcp.call("plugins", False, id="0" * 64)
    slot = {"id": "0" * 64, "kind": "effect", "name": "Unapproved", "bypass": True}
    for invalid in [None, {}, [False], [slot], [dict(slot, bypass=False)], [dict(slot, path="Calibration.clap")]]:
        rack = dict(op="plugin_rack", track=1, plugins=invalid)
        mcp.call("edit", False, label="Unsafe", edits=[rack, {"op": "tempo", "bpm": 96}], if_revision=rev)
    assert mcp.call("project")["data"] == original
    same = mcp.call("edit", label="No change", edits=[dict(op="tempo", bpm=original["bpm"])], if_revision=rev)
    assert not same["data"]["changed"] and not same["data"]["committed"] and same["revision"] == rev
    clear = dict(op="plugin_rack", track=1, plugins=[])
    duplicate = dict(op="duplicate_clip", clip=2, start=16)
    make = mcp.call("edit", label="Answer", edits=[duplicate, clear], if_revision=rev)
    clip, = make["data"]["created"]["clips"]
    rev = make["revision"]
    assert make["data"]["committed"] and make["data"]["label"] == "Answer"
    assert mcp.call("inspect")["data"]["selection"]["clip"] == clip
    before = mcp.call("project")["data"]
    assert len(before["tracks"][0]["clips"][1]["notes"]) == len(notes)
    edits = [dict(op="transpose", clip=c, semitones=1) for c in (2, clip)]
    up = mcp.call("edit", label="Lift", edits=edits, if_revision=rev)
    for c in (2, clip):
        page = mcp.call("inspect", clip=c, limit=1)["data"]
        assert page["total"] == len(notes) and page["next_offset"] == 1 and page["notes"][0][3] == notes[0]["pitch"] + 1
    dropped = mcp.call("undo", if_revision=up["revision"])
    assert mcp.call("project")["data"] == before
    rev = mcp.call("undo", if_revision=dropped["revision"])["revision"]
    split = mcp.call("edit", label="Cut", edits=[dict(op="split", clip=2, beat=2)], if_revision=rev)
    parts = mcp.call("project")["data"]["tracks"][0]["clips"]
    assert len(parts) == 2 and [len(c["notes"]) for c in parts] == [2, 2]
    rev = mcp.call("undo", if_revision=split["revision"])["revision"]
    take = dict(op="launch_take", runs=[dict(clip=2, start=0, end=4)], end=4)
    mcp.call("edit", False, label="Invalid run", edits=[take, clear], if_revision=rev)
    applied = mcp.call("edit", label="Launch", edits=[take], if_revision=rev)
    assert mcp.call("project")["data"]["length"] == 4
    mcp.call("undo", if_revision=applied["revision"])
    assert mcp.call("project")["data"] == original
    print("Direct edits: rewritten notes, split, copy, selection, transpose, launch_take and unapproved rack rejection: OK")


def track_print(mcp):
    original = mcp.call("project")
    track = original["data"]["tracks"][0]["id"]
    rev = original["revision"]

    def finish(job):
        end = time.monotonic() + 30
        while time.monotonic() < end:
            status = mcp.call("inspect")
            state = status["data"]["print"]
            assert state["job"] == job
            if state["state"] not in ("rendering", "cancelling"):
                return status, state
            time.sleep(.03)
        raise TimeoutError(state)

    start = mcp.call("print_track", track=track, if_revision=rev)
    assert start["data"]["include_release"] and not start["data"].get("committed")
    job = start["data"]["job"]
    mcp.call("cancel_print", job=job, if_revision=rev)
    state, cancelled = finish(job)
    assert cancelled["state"] == "cancelled" and state["revision"] == rev
    assert mcp.call("project") == original
    start = mcp.call("print_track", track=track, if_revision=rev)
    state, ready = finish(start["data"]["job"])
    assert ready["state"] == "ready" and ready["committed"] and ready["undo"]["author"] == "agent", ready
    assert ready["version"] == state["data"]["version"] and ready["undo"] == state["data"]["undo"]
    assert ready["created"]["tracks"] == [ready["track"]] and ready["created"]["clips"] == [ready["clip"]]
    assert mcp.call("track", track=ready["track"])["data"]["print_source"] == track
    assert mcp.call("clip", clip=ready["clip"])["data"]["media"]["frame_count"] == start["data"]["frames"]
    back = mcp.call("return_to_source", track=ready["track"], source=track, if_revision=state["revision"])
    assert back["data"]["committed"] and back["data"]["undo"]["author"] == "agent"
    assert not mcp.call("track", track=track)["data"]["muted"]
    assert mcp.call("track", track=ready["track"])["data"]["muted"]
    step = mcp.call("undo", if_revision=back["revision"])
    assert mcp.call("inspect")["data"]["version"] == ready["version"]
    mcp.call("undo", if_revision=step["revision"])
    assert mcp.call("project")["data"] == original["data"]
    print("Print: cancelled job unchanged, completed stereo print, source switch and two exact Undos: OK")


def managed_imports(mcp):
    folder = Path(env["CADENCE_HOME"], "imports")
    name = "one.wav"
    with wave.open(str(folder / name), "wb") as out:
        out.setparams((1, 2, 8000, 0, "NONE", ""))
        out.writeframes(b"\x00\x20\x00\xe0" * 400)
    shutil.copyfile(folder / name, folder / "two.wav")
    (folder / "note.mid").write_bytes(bytes.fromhex(
        "4d546864 00000006 0000 0001 01e0 4d54726b 0000000d 00 903c64 8360 803c00 00 ff2f00"))
    (folder / "link.wav").symlink_to(folder / name)
    assert {name, "two.wav", "note.mid"} <= set(mcp.call("files")["data"]["imports"])
    base = mcp.call("project")
    rev = base["revision"]
    mcp.call("import", False, name=name)
    mcp.call("import", False, name=name, if_revision=rev-1)
    for args in [dict(name="../one.wav"), dict(name="link.wav"), dict(name=str(folder / name)),
                 dict(name=name, path=str(folder / name)), dict(name=name, sampler=True, track=1)]:
        mcp.call("import", False, if_revision=rev, **args)
    for alongside in [["../two.wav"], ["two.wav", 3], "two.wav", ["missing.wav"], ["note.mid"]]:
        mcp.call("import", False, name=name, alongside=alongside, if_revision=rev)
    assert mcp.call("project") == base
    mcp.call("import", False, name=name, if_revision=rev-1)
    for args in [dict(name=name, alongside=["two.wav"]), dict(name=name, sampler=True), dict(name="note.mid")]:
        receipt = mcp.call("import", **args, beat=2, if_revision=rev)
        created = receipt["data"]["created"]
        assert receipt["data"]["selection"] == mcp.call("inspect")["data"]["selection"]
        assert len(created["tracks"]) == (2 if "alongside" in args else 1)
        project = mcp.call("project")["data"]
        assert "pcm_f32le" not in json.dumps(project)
        track = project["tracks"][-1]
        assert track["id"] == created["tracks"][-1]
        if "sampler" in args:
            assert track["patch"]["sample"]["frame_count"] == 800
        elif "alongside" in args:
            assert all(t["clips"][0]["start"] == 2 for t in project["tracks"][-2:])
            clip = receipt["data"]["selection"]["clip"]
            assert clip in created["clips"]
            guard = dict(if_revision=receipt["revision"], clip=clip, beats=.25)
            mcp.call("stretch", False, **dict(guard, if_revision=rev))
            for pins in [[{"beat": .1}], [{"seconds": .02, "beat": .1, "op": "keep"}], [3]]:
                mcp.call("stretch", False, anchors=pins, **guard)
            mcp.call("cancel_stretch", False, job=123, if_revision=receipt["revision"])
            assert mcp.call("inspect")["data"]["stretch"] is None
        else:
            assert track["clips"][0]["notes"][0]["pitch"] == 60
        assert mcp.call("inspect")["data"]["undo"]["author"] == "agent"
        rev = mcp.call("undo", if_revision=receipt["revision"])["revision"]
        assert mcp.call("project")["data"] == base["data"]
    print("Managed MIDI, stems and sampler, private PCM, one Undo each; path, type, symlink, partial-stack, stale guards: OK")


def comp(mcp, source):
    root = Path(env["CADENCE_HOME"], "projects")
    shutil.copyfile(source, root / "Salt Glass.cadence")
    mcp.call("save", if_revision=mcp.call("inspect")["revision"], name="Before comp")
    rev = mcp.call("inspect")["revision"]
    rev = mcp.call("open", name="Salt Glass", if_revision=rev)["revision"]
    original = mcp.call("project")["data"]
    assert "pcm_f32le" not in json.dumps(original)
    assert len(original["media"]) == 3 and original["media"][0]["sample"]["frame_count"] > 1000
    page = mcp.call("inspect", clip=153, offset=0, limit=1)["data"]
    assert page["take_lane_count"] == 2 and page["takes_next_offset"] == 1
    stack = mcp.call("takes", clip=153, offset=1, limit=1)["data"]
    assert stack["lane_count"] == 2 and stack["phrase_count"] == 4 and stack["next_offset"] == 2
    assert "pcm_f32le" not in json.dumps(stack)
    pick = dict(op="comp", clip=153, action=dict(kind="pick", lane=2, start=4, end=6))
    mcp.call("edit", False, edits=[pick])
    command = [EXE, "ctl", "listen", "start=4", "beats=2", "--wav"]
    a = sp.check_output(command, env=env, timeout=30)
    take = mcp.call("edit", label="Ice keys", edits=[pick], if_revision=rev)
    assert take["data"]["committed"] and take["data"]["undo"]["label"] == "Ice keys"
    b = sp.check_output(command, env=env, timeout=30)
    assert a != b and len(a) == len(b) and a.startswith(b"RIFF")
    mcp.call("undo", if_revision=take["revision"])
    assert sp.check_output(command, env=env, timeout=30) == a
    assert mcp.call("project")["data"] == original
    path = Path(mcp.call("save", if_revision=mcp.call("inspect")["revision"], name="Restored comp")["data"]["path"])
    assert json.loads(path.read_bytes()) == json.loads(Path(source).read_bytes())
    print(f"Salt Glass: bounded PCM metadata, paged lanes, direct pick, distinct {len(a)}-byte WAVs, exact Undo incl all audio: OK")


def relink(mcp):
    profile = Path(env["CADENCE_HOME"])
    rev = mcp.call("save", if_revision=mcp.call("inspect")["revision"], name="Before media check")["revision"]
    rev = mcp.call("new", if_revision=rev)["revision"]
    audio = profile / "imports" / "Region.wav"
    with wave.open(str(audio), "wb") as out:
        out.setparams((1, 2, 8000, 0, "NONE", ""))
        out.writeframes((b"\x00\x28" * 16 + b"\x00\xd8" * 16) * (250 * 31))
    patch = audio.with_name("Keys.wav")
    shutil.copyfile(audio, patch)
    first = mcp.call("import", name=audio.name, if_revision=rev)
    clip = first["data"]["selection"]["clip"]
    second = mcp.call("import", name=patch.name, sampler=True, if_revision=first["revision"])
    track = second["data"]["selection"]["track"]
    saved = mcp.call("save", if_revision=mcp.call("inspect")["revision"], name="Disconnected")
    path = Path(saved["data"]["path"])
    doc = json.loads(path.read_bytes())
    disk_ids = {s["disk"]["id"] for s in [doc["media"][0]["sample"], doc["tracks"][-1]["patch"]["sample"]]}
    assert mcp.call("clip", clip=clip)["data"]["media"]["disk"]["online"]
    rev = mcp.call("new", if_revision=saved["revision"])["revision"]
    for i, source in enumerate(sorted(disk_ids)):
        (profile / "media" / f"{source}.wav").unlink()
        sidecar = Path(f"{path}.media", f"{source}.wav")
        if i == 0:
            sidecar.unlink()
        else:
            damaged = bytearray(sidecar.read_bytes())
            damaged[100] ^= 1
            sidecar.write_bytes(damaged)
    rev = mcp.call("open", name="Disconnected", if_revision=rev)["revision"]

    def verify(online):
        status = mcp.call("inspect")["data"]
        media = mcp.call("inspect", clip=clip)["data"]["media"]
        sample = mcp.call("inspect", track=track)["data"]["patch"]["sample"]
        assert media["disk"]["online"] == sample["disk"]["online"] == online
        assert media["name"] == "Region" and sample["name"] == "Keys"
        assert media["frame_count"] == sample["frame_count"] == 248000
        if online:
            assert "missing_media" not in status and "relink" not in status
        else:
            assert sorted(s["name"] for s in status["missing_media"]) == ["Keys", "Region"]
            assert all(not s["disk"]["online"] for s in status["missing_media"])
            assert "save" in status["relink"].lower()
        assert "pcm_f32le" not in json.dumps(mcp.call("project"))

    verify(False)
    before = mcp.call("project")
    assert "relink" in mcp.call("listen", False, beats=1)["error"].lower()
    mcp.call("export", False, if_revision=mcp.call("inspect")["revision"], name="Missing")
    mcp.call("save", False, if_revision=mcp.call("inspect")["revision"], name="Missing")
    wrong = audio.with_name("Changed.wav")
    altered = bytearray(audio.read_bytes())
    altered[80] ^= 16
    wrong.write_bytes(altered)
    mcp.call("import", False, name=wrong.name, if_revision=rev)
    assert mcp.call("project") == before
    rev = mcp.call("import", name=audio.name, if_revision=rev)["revision"]
    verify(True)
    assert not mcp.call("listen", beats=1)["data"]["analysis"]["silent"]
    rev = mcp.call("save", if_revision=mcp.call("inspect")["revision"], name="Reconnected")["revision"]
    rev = mcp.call("undo", if_revision=rev)["revision"]
    verify(False)
    assert mcp.call("project")["data"] == before["data"]
    rev = mcp.call("redo", if_revision=rev)["revision"]
    verify(True)
    assert json.loads(path.read_bytes()) == doc
    print("Disk: missing + corrupt, region and patch names, refused incomplete Listen, Save, export and wrong PCM, one relink, Save As, Undo and Redo: OK")


def private_socket():
    def refused(target):
        result = sp.run([EXE, "--serve", "--silent", "--blank"], env={**env, "CADENCE_SOCKET": str(target)},
                        capture_output=True, timeout=5)
        assert result.returncode == 1 and b"socket" in result.stderr.lower(), result

    refused("relative.sock")
    unsafe = Path(root, "public")
    unsafe.mkdir()
    unsafe.chmod(0o755)
    refused(unsafe / "studio.sock")
    victim = Path(root, "ordinary-file")
    victim.write_bytes(b"must survive")
    refused(victim)
    address.symlink_to(victim)
    refused(address)
    assert address.is_symlink() and victim.read_bytes() == b"must survive"
    address.unlink()
    with socket.socket(socket.AF_UNIX) as stale:
        stale.bind(str(address))
    print("Rejected relative, non-private, ordinary-file and symlink endpoints; left stale socket for startup")


def wire_guards(mcp):
    before = mcp.call("inspect")
    command = dict(op="edit", edits=[dict(op="tempo", bpm=141)])
    frame = json.dumps(dict(command=command, if_revision=before["revision"])).encode()
    for packet in [frame, frame + b"\n" + frame + b"\n", b" " * 1048576 + frame + b"\n"]:
        with socket.socket(socket.AF_UNIX) as stream:
            stream.settimeout(5)
            stream.connect(str(address))
            stream.sendall(packet)
            if len(packet) > 1048576:
                assert "1 MiB" in json.loads(stream.recv(4096))["Err"]
    identifier = "one-request"
    read = dict(jsonrpc="2.0", id=identifier, method="tools/call", params=dict(name="cadence_inspect"))
    cancel = dict(jsonrpc="2.0", method="notifications/cancelled", params=dict(requestId=identifier))
    mcp.proc.stdin.write(b"".join(json.dumps(p).encode() + b"\n" for p in (read, read, cancel)))
    mcp.proc.stdin.flush()
    error = json.loads(mcp.proc.stdout.readline())
    assert error["id"] == identifier and error["error"]["code"] == -32600
    assert mcp.call("inspect")["revision"] == before["revision"]
    print("Private wire: truncated, multi-frame and oversized writes did not commit. Duplicate MCP ID rejected, cancelled read dropped.")


def simultaneous(mcp, desk, revision):
    before = time.monotonic()
    args = dict(name="cadence_listen", arguments=dict(start=0, beats=16, if_revision=revision))
    for _ in range(3):
        mcp.send("tools/call", args)
    jobs = [mcp.seq - 2, mcp.seq - 1]
    busy = json.loads(mcp.proc.stdout.readline())
    assert busy["id"] == mcp.seq and "Two offline renders" in busy["result"]["content"][0]["text"], busy
    mcp.send("notifications/cancelled", dict(requestId=jobs[0]), notify=True)
    desk.send("undo")
    assert desk.generation > revision
    current = mcp.call("inspect")
    assert current["revision"] == desk.generation and "variation" not in current["data"]
    elapsed = time.monotonic() - before
    reply = json.loads(mcp.proc.stdout.readline())
    assert reply["id"] == jobs[1], reply["id"]
    got = json.loads(reply["result"]["content"][0]["text"])
    assert got["revision"] == got["data"]["revision"] == revision
    assert "variation" not in got["data"]
    assert got["data"]["analysis"]["frames"] == 576000
    assert mcp.rpc("ping") == {}
    print(f"Two live renders; third refused, one cancelled. Window undid and MCP inspected in {elapsed:.3f}s; 12 s of audio returned in {time.monotonic()-before:.3f}s with its original revision.")


def score(mcp, desk):
    path = Path(root, "Example.score")
    shutil.copyfile(Path(__file__).resolve().parent.parent / "score/Example.score", path)
    original = path.read_text()
    desk.send("open", path=str(path))
    desk.wait(lambda m: m["kind"] == "snapshot" and m.get("score_path") == str(path))
    state = mcp.call("inspect")
    assert not state["data"]["score"]["trouble"] and state["data"]["bpm"] == 100
    rev = state["revision"]
    applied = mcp.call("edit", label="Slower", edits=[dict(op="tempo", bpm=94)], if_revision=rev)
    desk.wait(lambda m: m["kind"] == "snapshot" and m["bpm"] == 94 and path.read_text() != original)
    rev = mcp.call("inspect")["revision"]
    assert rev == applied["revision"]
    mcp.call("undo", if_revision=rev)
    desk.wait(lambda m: m["kind"] == "snapshot" and m["bpm"] == 100 and path.read_text() == original)
    stale = desk.generation
    changed = original.replace("D5 B4 G4", "D5 A4 G4")
    path.write_text(changed)
    desk.wait(lambda m: m["kind"] == "snapshot" and m["generation"] > stale)
    assert "stale" in mcp.call("undo", False, if_revision=stale)["error"].lower()
    page = mcp.call("inspect", clip=2)["data"]
    assert sum(row[3] == 69 for row in page["notes"]) == 8
    assert not mcp.call("inspect")["data"]["score"]["conflict"]
    print("Score: direct write, MCP Undo restored exact bytes, outside edit changed all eight repeats and invalidated old revision: OK")


def draft(mcp, source):
    from control import Feed
    path = Path(root, "stack.cadence")
    shutil.copyfile(source, path)
    desk = Feed(EXE, Path(root), path)
    try:
        desk.pulse()
        original = mcp.call("project")
        stack = mcp.call("takes", clip=153)
        desk.send("comp", do="open", clip=153)
        desk.send("comp", do="revise", edit=dict(kind="blend", ms=19))
        state = mcp.call("inspect")["data"]["take_editor"]
        assert state["clip"] == 153 and state["draft"]
        assert mcp.call("takes", clip=153) == stack
        mcp.call("edit", False, if_revision=stack["revision"], label="Other", edits=[dict(op="tempo", bpm=91)])
        mcp.call("select", False, clip=156)
        mcp.call("panic")
        assert mcp.call("project") == original
        desk.send("comp", do="keep")
        assert mcp.call("takes", clip=153)["data"]["blend_ms"] == 19
        assert not mcp.call("inspect")["data"]["take_editor"]
        mcp.call("undo", if_revision=desk.generation)
        assert mcp.call("project")["data"] == original["data"]
        print("Window comp: draft reported but private, remote mutations refused, saved takes readable, window Keep + MCP Undo exact: OK")
    finally:
        desk.close()


def unavailable(mcp, source):
    from control import Feed
    song = json.loads(Path(source).read_text())
    path = Path(root, "unavailable.cadence")
    track = song["tracks"][0]
    slot = dict(id="1"*64, name="Absent", kind="effect", wet=.55, bypass=False, params=[dict(id=3, value=.75)])
    track["plugins"] = [slot]
    path.write_text(json.dumps(song))
    desk = Feed(EXE, Path(root), path)
    try:
        desk.wait(lambda m: m["kind"] == "snapshot")
        original = mcp.call("project")
        rev = original["revision"]
        assert original["data"]["tracks"][0]["plugins"] == [slot]
        health = mcp.call("plugins")["data"]
        assert not health["devices"] and health["tracks"][0]["status"] == "unavailable"
        assert mcp.call("inspect")["data"]["plugin_health"] == health["tracks"]
        mcp.call("listen", False, beats=1)
        mcp.call("export", False, name="Incomplete", if_revision=rev)
        assert not list(Path(root, "library", "exports").glob("Incomplete*"))
        for op in ["print_track", "print_plugins"]:
            mcp.call(op, False, track=track["id"], if_revision=rev)
        assert mcp.call("project") == original
        bypassed = dict(slot, bypass=True, params=[dict(value=.75, id=3)])
        rack = dict(op="plugin_rack", track=track["id"], plugins=[bypassed])
        for rejected in [[bypassed, bypassed], [dict(bypassed, name="Changed")], [dict(bypassed, params=[dict(id=3, value=.9)])]]:
            mcp.call("edit", False, label="Changed", edits=[dict(rack, plugins=rejected)], if_revision=rev)
        assert mcp.call("project") == original
        applied = mcp.call("edit", label="Bypass", edits=[rack], if_revision=rev)
        assert mcp.call("plugins")["data"]["tracks"][0]["status"] == "inactive"
        mcp.call("listen", beats=1)
        restored = mcp.call("undo", if_revision=applied["revision"])
        mcp.call("listen", False, beats=1)
        rev = mcp.call("redo", if_revision=restored["revision"])["revision"]
        mcp.call("edit", False, label="Not approved", edits=[dict(rack, plugins=[slot])], if_revision=rev)
        rev = mcp.call("edit", edits=[dict(rack, plugins=[])], if_revision=rev)["revision"]
        assert not mcp.call("plugins")["data"]["tracks"]
        rev = mcp.call("undo", if_revision=rev)["revision"]
        mcp.call("undo", if_revision=rev)
        assert mcp.call("project")["data"] == original["data"]
        print("Absent rack: settings retained, health visible, incomplete Listen, export and print refused, bypass audible, re-enable refused, clear and two Undos exact: OK")
    finally:
        desk.close()


def jam(mcp, desk):
    original = mcp.call("project")
    board = mcp.call("launcher", limit=2)
    assert not board["data"]["active"] and board["data"]["next_offset"] == 2
    rev = original["revision"]
    generation = board["data"]["generation"]
    desk.send("command", command=dict(op="launch", generation=generation, action=dict(kind="open")))
    active = mcp.call("launcher")["data"]
    assert active["owner"] == "you"
    mcp.call("launch", False, generation=active["generation"], if_revision=rev, action=dict(kind="back"))
    desk.send("command", command=dict(op="launch", generation=active["generation"], action=dict(kind="back")))
    generation = mcp.call("launcher")["data"]["generation"]

    def launch(kind, **params):
        nonlocal generation
        result = mcp.call("launch", generation=generation, if_revision=rev, action=dict(kind=kind, **params))
        assert result["data"]["generation"] > generation
        generation = result["data"]["generation"]
        return result

    mcp.call("launch", False, generation=generation, action=dict(kind="open"))
    assert launch("open")["data"]["owner"] == "agent"
    mcp.call("launch", False, generation=generation-1, if_revision=rev, action=dict(kind="back"))
    mcp.call("export", False, preview=True)
    mcp.call("edit", False, if_revision=rev, edits=[dict(op="tempo", bpm=109)])
    launch("fire", clips=[2])
    desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["beat"] > .2 and max(m["peaks"]) > 0)
    assert launch("finish", grid="now")["data"]["phase"] == "review"
    assert mcp.call("project") == original
    take = launch("take")
    assert take["revision"] > rev and take["data"]["committed"]
    assert take["data"]["undo"]["author"] == "agent" and take["data"]["label"] == "Clip launcher"
    assert mcp.call("project")["data"] != original["data"]
    undone = mcp.call("undo", if_revision=take["revision"])
    desk.wait(lambda m: m["kind"] == "snapshot" and m["generation"] == undone["revision"])
    assert mcp.call("project")["data"] == original["data"]
    print("Jam: musician ownership and generation guards, MCP fired Low Tide clip with real peak, finished, wrote performance and undid: OK")


def editor(mcp, source, sdk):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "studio/check"))
    from control import Feed
    path = Path(root, "song.cadence")
    shutil.copy2(source, path)
    desk = Feed(EXE, Path(root), path)
    try:
        frame = desk.wait(lambda m: m["kind"] == "snapshot")
        assert frame["engine"] == EXE and frame["socket"] == env["CADENCE_SOCKET"]
        original = mcp.call("project")
        assert original["revision"] == desk.generation
        t = original["data"]["tracks"][0]
        c = t["clips"][0]
        note = c["notes"][0]["id"]
        desk.send("select", track=t["id"], clip=c["id"], notes=[note])
        assert mcp.call("inspect")["data"]["selection"]["notes"] == [note]
        desk.send("gesture", active=True)
        request = dict(label="Studio test", edits=[{"op": "tempo", "bpm": 109}], if_revision=desk.generation)
        assert "hand edit" in mcp.call("edit", False, **request)["error"]
        mcp.call("select", False, track=t["id"])
        desk.send("gesture", active=False)
        desk.send("device", do="midi_panel", open=True)
        assert mcp.call("inspect")["data"]["editing_dialog"]
        mcp.call("edit", False, **request)
        assert mcp.call("project") == original
        desk.send("device", do="midi_panel", open=False)
        assert "editing_dialog" not in mcp.call("inspect")["data"]
        print("MIDI panel: editing_dialog set and cleared, reads allowed, edit blocked: OK")
        desk.send("record", enabled=True)
        mcp.call("stop", False)
        mcp.call("record", False, enabled=False, if_revision=desk.generation)
        mcp.call("note_on", False, track=t["id"], pitch=65)
        assert mcp.call("inspect")["data"]["transport"]["recording"]
        desk.send("record", enabled=False)
        desk.send("stop")
        if sdk:
            sp.run(["node", Path(__file__).with_name("sdk.mjs"), sdk, frame["engine"], frame["socket"]],
                   env=env, check=True, timeout=30)
        request["if_revision"] = mcp.call("inspect")["revision"]
        applied = mcp.call("edit", **request)
        desk.wait(lambda m: m["kind"] == "snapshot" and m["bpm"] == 109)
        assert desk.generation == applied["revision"] and applied["data"]["committed"]
        assert mcp.call("project")["data"]["bpm"] == 109
        desk.send("undo")
        assert mcp.call("project")["data"] == original["data"]
        print("Window protocol and live agent: shared selection, hand edit and musician recording guards, direct edit, exact Undo: OK")
        request["if_revision"] = desk.generation
        request["edits"] = [{"op": "time_map", "bpm": 64, "map": {"tempos": [], "meters": []}}]
        take = mcp.call("edit", **request)
        desk.wait(lambda m: m["kind"] == "snapshot" and m["generation"] == take["revision"])
        simultaneous(mcp, desk, take["revision"])
        jam(mcp, desk)
        if env.get("CADENCE_CATALOG"):
            score(mcp, desk)
    finally:
        desk.close()


with tempfile.TemporaryDirectory(prefix="cadence-agent-") as root:
    address = Path(root, "private", "live.sock")
    address.parent.mkdir(mode=0o700)
    env = dict(os.environ, HOME=root, XDG_RUNTIME_DIR=root, CADENCE_HOME=f"{root}/profile", CADENCE_SOCKET=str(address))
    env.pop("CADENCE_BLOOD_PROJECT", None)
    private_socket()
    ctl("inspect", ok=False)
    mcp = Mcp()
    try:
        discovery(mcp)
        with sp.Popen([EXE, "--serve", "--silent", "--blank"], env=env) as server:
            try:
                for _ in range(500):
                    with socket.socket(socket.AF_UNIX) as probe:
                        if probe.connect_ex(str(address)) == 0:
                            break
                    assert server.poll() is None
                    time.sleep(0.01)
                else:
                    raise TimeoutError("Studio did not accept connections")
                assert stat.S_IMODE(address.stat().st_mode) == 0o600
                duplicate = sp.run([EXE, "--serve", "--silent", "--blank"], env=env, capture_output=True, timeout=5)
                assert duplicate.returncode == 1 and b"Socket in use" in duplicate.stderr, duplicate
                with socket.socket(socket.AF_UNIX) as stream:
                    stream.settimeout(5)
                    stream.connect(str(address))
                    stream.sendall(b'{"command":{"op":"keep","op":"status"}}\n')
                    assert "Err" in json.loads(stream.recv(4096))
                wire_guards(mcp)
                if sys.argv[2:] == ["--production"]:
                    production(mcp)
                    peak_edges(mcp)
                    sys.exit(0)
                live(mcp)
                listen(mcp)
                studio_tools(mcp)
                review(mcp)
                track_print(mcp)
                managed_imports(mcp)
                if env.get("CADENCE_CATALOG"):
                    catalog(mcp)
                if len(sys.argv) > 4:
                    comp(mcp, sys.argv[4])
                relink(mcp)
            finally:
                server.terminate()
        assert not address.exists()
    finally:
        mcp.close()
    if len(sys.argv) > 2:
        env["CADENCE_SOCKET"] = str(Path(root, "studio.sock"))
        mcp = Mcp()
        try:
            mcp.rpc("initialize", {"protocolVersion": "2025-11-25"})
            editor(mcp, sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else None)
            unavailable(mcp, sys.argv[2])
            if len(sys.argv) > 4:
                draft(mcp, sys.argv[4])
        finally:
            mcp.close()
