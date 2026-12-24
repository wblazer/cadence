#!/usr/bin/env python3
"""Compare the delivered Natural prefix with an independent full Release render."""
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile

sys.dont_write_bytecode = True
from check_mp3 import BLOOD, Feed, audit, compare, mcp


def cutoff(release, minimum, rate):
    total = len(release)//6
    for i in range(total*2-1, minimum*2-1, -1):
        value = int.from_bytes(release[i*3:i*3+3], "little", signed=True)
        if abs(value)/8388608 >= 10**(-96/20):
            stop = i//2+1+(rate+4)//5
            return min(stop, total), stop > total
    return minimum, False


def check(exe, root, desk, rate):
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root),
               CADENCE_HOME=str(root/"library"), CADENCE_SOCKET=str(root/"studio.sock"))
    rev = desk.generation
    window = dict(range="custom", start=1.25, end=4.275, sample_rate=rate)
    args = dict(if_revision=rev, tail="natural", **window)
    release = desk.command("export", name="Release", format="wav", tail="release", **window)
    full = Path(release["path"]).read_bytes()[44:]
    maximum = release["bounce"]["frames"]
    minimum = maximum-release["bounce"]["tail_frames"]
    end, limited = cutoff(full, minimum, rate)
    assert minimum < end < maximum and not limited
    for fmt in ("stems", "midi"):
        mcp(exe, env, False, format=fmt, preview=True, **args)
        mcp(exe, env, False, format=fmt, **args)
    listen = json.loads(sp.check_output([exe, "ctl", "describe", "listen"], env=env))
    assert set(listen["schema"]["properties"]["tail"]["enum"]) == {"release", "exact"}
    for fmt in ("wav", "flac", "mp3"):
        dest = root / f"Natural.{fmt}"
        preview = mcp(exe, env, format=fmt, preview=True, **args)["data"]
        bounds = preview["bounce"]
        assert bounds["pending_tail"] and bounds["tail"] == "natural" and "bytes" not in preview
        assert not {"frames", "duration_seconds", "tail_frames", "pcm_bytes"} & bounds.keys()
        assert bounds["min_frames"] == minimum and bounds["max_frames"] == maximum
        assert bounds["min_duration_seconds"] == minimum/rate and bounds["max_duration_seconds"] == maximum/rate
        assert bounds["max_tail_frames"] == maximum-minimum and not dest.exists()
        if fmt == "wav":
            result = desk.send("export", path=str(dest), tail="natural", **window)["data"]
        elif fmt == "mp3":
            result = mcp(exe, env, format=fmt, name="Listening", **args)["data"]
        else:
            options = [f"{k}={v}" for k, v in window.items()]
            command = [exe, "ctl", "export", "--if-revision", str(rev), "format=flac", "tail=natural", *options]
            result = json.loads(sp.check_output(command, env=env))["data"]
        path = Path(result["path"])
        plan = result["bounce"]
        assert result["bytes"] == path.stat().st_size and result["rendered_revision"] == rev
        assert not plan["pending_tail"] and plan["tail"] == "natural" and plan["tail_limit_reached"] == limited
        assert plan["frames"] == end and plan["tail_frames"] == end-minimum
        assert plan["trimmed_frames"] == maximum-end and plan["duration_seconds"] == end/rate
        if fmt == "wav":
            assert path == dest and path.read_bytes()[44:] == full[:6*end]
            desk.send("export", ok=False, path=str(dest), tail="natural", **window)
            assert path.read_bytes()[44:] == full[:6*end]
        elif fmt == "flac":
            pcm = sp.check_output(["ffmpeg", "-v", "error", "-xerror", "-i", path, "-f", "s24le", "-"])
            assert pcm == full[:6*end]
        else:
            compare(root/"Natural.wav", audit(path, plan), plan)
    assert not list(root.rglob(".cadence-*"))
    print(rate, "Hz: WAV and FLAC = Release prefix; gapless MP3;", minimum, "→", end, "of", maximum)


def edges(desk):
    custom = dict(range="custom", start=0, end=.25, sample_rate=48000, format="wav")
    for name, feedback in [("Late", 0), ("At cap", .9)]:
        delay = dict(kind="relay", mix=1, params=dict(clock=1, mode=0, left_ms=1990, right_ms=1990,
                                                      feedback=feedback, duck=0))
        desk.command("edit", label=name, edits=[dict(op="inserts", effects=[delay])])
        full = desk.command("export", name=name+" full", tail="release", **custom)
        pcm = Path(full["path"]).read_bytes()[44:]
        assert not any(pcm[:48000*6])
        out = desk.command("export", name=name, tail="natural", **custom)
        plan = out["bounce"]
        end, limited = cutoff(pcm, plan["end_frame"], 48000)
        assert end > 48000*2 and limited == (feedback != 0)
        assert plan["tail_limit_reached"] == limited and plan["frames"] == end
        assert Path(out["path"]).read_bytes()[44:] == pcm[:6*end]
        print(name, "after silent gap:", end, "frames; at limit:", limited)
    desk.command("edit", label="Silent range", edits=[dict(op="master", gain=0)])
    out = desk.command("export", name="Silence", tail="natural", **custom)
    plan = out["bounce"]
    assert plan["frames"] == plan["end_frame"] > 0 and not plan["tail_frames"] and not plan["tail_limit_reached"]
    assert Path(out["path"]).read_bytes()[44:] == bytes(6*plan["end_frame"])
    print("Silent range retained, no added tail:", plan["frames"])


if __name__ == "__main__":
    os.umask(0o077)
    exe = str(Path(sys.argv[1]).resolve())
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        project = root / "song.cadence"
        shutil.copyfile(BLOOD / "catalog/assets/produced-downshift.cadence", project)
        desk = Feed(exe, root, project)
        try:
            desk.pulse()
            desk.send("device", do="release")
            for rate in (44100, 48000):
                check(exe, root, desk, rate)
                for path in (root/"library/exports").iterdir():
                    path.unlink()
                (root/"Natural.wav").unlink()
            edges(desk)
        finally:
            desk.close()
