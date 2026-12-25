#!/usr/bin/env python3
"""Check new-song loop default, explicit discard for song switches and inspect.selected_clip."""

import json
import os
from pathlib import Path
import socket
import subprocess as sp
import sys
import tempfile
import time

EXE = str(Path(sys.argv[1]).resolve())


def ctl(env, op, ok=True, **fields):
    run = sp.run([EXE, "ctl", "-"], env=env, capture_output=True, timeout=30,
                 input=json.dumps(dict(op=op, **fields)).encode())
    reply = json.loads(run.stdout) if run.stdout.strip().startswith(b"{") else None
    assert (run.returncode == 0) == ok, (op, fields, run.returncode, run.stderr[:400], run.stdout[:400])
    return reply


def edit(env, rev, *edits):
    return ctl(env, "edit", label="Lifecycle", edits=list(edits), if_revision=rev)


def project(env):
    return ctl(env, "project")["data"]


def check(env, catalog):
    info = ctl(env, "inspect")
    rev = info["revision"]
    assert not info["data"]["dirty"]
    assert info["data"]["selected_clip"]["id"] == 2
    song = project(env)
    assert song["looping"] is False and song["loop_start"] == 0 and song["loop_end"] == 16, song
    print("Blank song starts with the loop off, region kept at 0-16")

    rev = edit(env, rev, dict(op="loop", enabled=True))["revision"]
    assert project(env)["looping"] is True
    rev = ctl(env, "save", name="Legacy loop", if_revision=rev)["revision"]
    rev = ctl(env, "new", if_revision=rev)["revision"]
    assert project(env)["looping"] is False
    rev = ctl(env, "open", name="Legacy loop", if_revision=rev)["revision"]
    assert project(env)["looping"] is True and not ctl(env, "inspect")["data"]["dirty"]
    print("Saved project with loop on reopens with loop on")

    rev = edit(env, rev, dict(op="remove_clip", clip=2))["revision"]
    data = ctl(env, "inspect")["data"]
    assert "selected_clip" in data and data["selected_clip"] is None, data
    assert data["selected_track"]["id"] == 1
    rev = edit(env, rev, dict(op="add_clip", track=1, id=7, name="Back", start=0, length=4))["revision"]
    ctl(env, "select", track=1, clip=7, if_revision=rev)
    assert ctl(env, "inspect")["data"]["selected_clip"]["id"] == 7
    print("inspect.selected_clip is null without a clip and an object with one")

    rev = ctl(env, "save", overwrite=True, if_revision=ctl(env, "inspect")["revision"])["revision"]
    rev = ctl(env, "new", name="Scratch", if_revision=rev)["revision"]
    rev = edit(env, rev, dict(op="tempo", bpm=97))["revision"]
    assert ctl(env, "inspect")["data"]["dirty"]
    before = project(env)
    for op, fields in (("new", {}), ("open", dict(name="Legacy loop")), ("song", dict(name="Six Forty-Six")),
                       ("recover", dict(slot=1)), ("new", dict(discard=False))):
        reply = ctl(env, op, ok=False, if_revision=rev, **fields)
        assert "discard:true" in reply["error"] and reply["revision"] == rev, reply
    assert project(env) == before
    print("Unsaved work still blocks new, open, song and recover; error names discard:true")

    kept = ctl(env, "new", name="Fresh", discard=True, if_revision=rev)
    rev = kept["revision"]
    slot, version = kept["data"]["discarded"]["recovery_slot"], kept["data"]["discarded"]["version"]
    assert project(env)["name"] == "Fresh" and project(env)["bpm"] == 112
    slots = {s["slot"]: s["name"] for s in ctl(env, "files")["data"]["recovery_slots"]}
    assert slots.get(slot) == "Scratch", slots
    rev = edit(env, rev, dict(op="tempo", bpm=131))["revision"]
    second = ctl(env, "open", name="Legacy loop", discard=True, if_revision=rev)
    rev = second["revision"]
    assert second["data"]["discarded"]["recovery_slot"] != slot
    slots = {s["slot"]: s["name"] for s in ctl(env, "files")["data"]["recovery_slots"]}
    assert slots[slot] == "Scratch" and slots[second["data"]["discarded"]["recovery_slot"]] == "Fresh", slots
    rev = ctl(env, "recover", slot=slot, if_revision=rev)["revision"]
    recovered = project(env)
    assert recovered["name"] == "Scratch" and recovered["bpm"] == 97
    print("discard:true replaces unsaved work, keeps each discarded song in its own recovery slot")

    rev = ctl(env, "restore", version=version, if_revision=rev)["revision"]
    assert project(env) == before
    print("discarded.version restores the discarded song from History")

    rev = ctl(env, "save", name="Clean", if_revision=rev)["revision"]
    clean = ctl(env, "new", discard=True, if_revision=rev)
    assert "discarded" not in clean["data"]
    rev = clean["revision"]
    if catalog:
        rev = edit(env, rev, dict(op="tempo", bpm=90))["revision"]
        factory = ctl(env, "song", name="Six Forty-Six", discard=True, if_revision=rev)
        assert "recovery_slot" in factory["data"]["discarded"]
        print("song accepts discard:true")
    print("discard:true on a clean song is a plain switch")

    rev = ctl(env, "new", name="Draft", if_revision=ctl(env, "inspect")["revision"])["revision"]
    rev = edit(env, rev, dict(op="tempo", bpm=80))["revision"]
    for _ in range(80):
        backups = ctl(env, "files")["data"]["recovery_slots"]
        source = next((s["slot"] for s in backups if s["name"] == "Draft"), None)
        if source:
            break
        time.sleep(.05)
    assert source
    rev = edit(env, rev, dict(op="tempo", bpm=81))["revision"]
    reply = ctl(env, "recover", slot=source, discard=True, if_revision=rev)
    assert project(env)["bpm"] == 80
    assert reply["data"]["discarded"]["recovery_slot"] != source
    print("Recovering the current autosave did not overwrite it with the discarded edit")

    for op in ("new", "song", "open", "recover"):
        spec = json.loads(sp.run([EXE, "ctl", "describe", op], env=env, capture_output=True, check=True, timeout=10).stdout)
        assert spec["schema"]["properties"]["discard"] == {"type": "boolean"}, spec
    print("describe lists discard for new, song, open and recover")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="cadence-lifecycle-") as root:
        address = Path(root, "private", "live.sock")
        address.parent.mkdir(mode=0o700)
        env = dict(os.environ, HOME=root, XDG_RUNTIME_DIR=root, CADENCE_HOME=f"{root}/profile", CADENCE_SOCKET=str(address))
        env.pop("CADENCE_BLOOD_PROJECT", None)
        with sp.Popen([EXE, "--serve", "--silent", "--blank"], env=env) as server:
            try:
                for _ in range(1000):
                    with socket.socket(socket.AF_UNIX) as probe:
                        if probe.connect_ex(str(address)) == 0:
                            break
                    assert server.poll() is None
                    time.sleep(0.01)
                else:
                    raise TimeoutError("Studio did not accept connections")
                check(env, bool(env.get("CADENCE_CATALOG")))
            finally:
                server.terminate()
