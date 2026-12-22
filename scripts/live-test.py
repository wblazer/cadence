#!/usr/bin/env python3
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import wave


exe = str(Path(sys.argv[1] if len(sys.argv) > 1 else "target/debug/cadence").resolve())


def query(op, revision=None, **kwargs):
    packet = {"command": {"op": op, **kwargs}}
    if revision is not None:
        packet["if_revision"] = revision
    ctl = subprocess.run(
        [exe, "ctl", json.dumps(packet)], env=env, capture_output=True, text=True, timeout=90
    )
    if ctl.returncode != 0:
        raise RuntimeError(ctl.stderr or ctl.stdout)
    response = json.loads(ctl.stdout)
    if not response["ok"]:
        raise RuntimeError(response["error"])
    return response["revision"], response["data"]


def test():
    revision, before = query("status")
    assert before["transport"]["silent"]
    assert before["selection"]["clip"] == 2
    _, clip = query("clip", clip=2)
    assert clip["notes"]
    query("play")
    time.sleep(0.12)
    _, after = query("status")
    assert after["transport"]["beat"] > before["transport"]["beat"]
    alert = [{
        "op": "patch", "track": 1,
        "patch": {"layer": "bell", "layer_mix": 0.22, "layer_semitones": 12}
    }]
    proposal, _ = query("propose", revision, edits=alert, label="Glass answer")
    assert proposal == revision + 1
    _, new = query("track", track=1)
    assert new["patch"]["layer"] == "bell"
    query("compare", side="a")
    stable, comparison = query("status")
    assert stable == proposal and comparison["transport"]["beat"] >= after["transport"]["beat"]
    query("compare", side="b")
    kept, _ = query("keep", proposal)
    restored, _ = query("undo", kept)
    assert restored > kept and not query("status")[1]["variation"]
    try:
        query("edit", revision, edits=alert)
    except RuntimeError as error:
        assert "revision" in str(error).lower()
    else:
        raise AssertionError("Stale edit accepted")
    query("stop")
    fresh, _ = query("new", restored, name="Smoke test")
    changed, _ = query("edit", fresh, edits=[
        {"op": "length", "beats": 16}, {"op": "tempo", "bpm": 128},
        {"op": "add_notes", "clip": 2, "notes": [
            {"start": 0, "length": 1, "pitch": 60},
            {"start": 1.5, "length": 2, "pitch": 67},
        ]},
    ])
    assert query("save", name="One")[1]["path"].endswith("One.cadence")
    for name in ["../escape", "foo/bar"]:
        try:
            query("save", name=name)
        except RuntimeError:
            pass
        else:
            raise AssertionError("Unsafe save name allowed")
    edited, _ = query("edit", changed, edits=[{"op": "tempo", "bpm": 146}])
    reopened, session = query("open", edited, name="One")
    assert session["bpm"] == 128 and reopened > edited
    assert len(query("clip", clip=2)[1]["notes"]) == 2
    wav = query("export", name="One")[1]["path"]
    with wave.open(wav) as reader:
        assert reader.getsampwidth() == 3 and reader.getnchannels() == 2
        assert reader.getframerate() == 48000
        assert any(reader.readframes(4800))
    midi = query("export", name="One", format="midi")[1]["path"]
    assert Path(midi).read_bytes().startswith(b"MThd")
    for path in (midi, wav):
        imported = Path(env["CADENCE_HOME"]) / "imports" / Path(path).name
        imported.write_bytes(Path(path).read_bytes())
        reopened, session = query("import", reopened, name=imported.name)
    assert len(session["tracks"]) == 3
    assert not session["transport"]["playing"]
    print("Verified live playback clock, A/B, undo, stale edits, save/open, WAV and MIDI round trips.")


with tempfile.TemporaryDirectory(prefix="cadence-") as scratch:
    env = {**os.environ, "CADENCE_HOME": scratch, "CADENCE_SOCKET": scratch + "/live.sock"}
    server = subprocess.Popen([exe, "--serve", "--silent"], env=env)
    try:
        until = time.monotonic() + 8
        while not Path(env["CADENCE_SOCKET"]).exists():
            if server.poll() is not None or time.monotonic() > until:
                raise RuntimeError("Silent studio did not start")
            time.sleep(0.02)
        test()
    finally:
        server.terminate()
        server.wait(timeout=5)
