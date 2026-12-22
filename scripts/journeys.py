#!/usr/bin/env python3
import argparse
import base64
from contextlib import ExitStack
import ctypes as ffi
import hashlib
import json
import math
import os
from pathlib import Path
import runpy
import shlex
import struct
import subprocess as sp
import sys
import tempfile
import time
import wave

Desktop = runpy.run_path(str(Path(__file__).with_name("native-test.py")))["Desktop"]


def isolated_clipboard():
    folder = Path(os.environ["XDG_RUNTIME_DIR"])
    assert folder.name.startswith("cad-journey-")
    assert os.environ["XAUTHORITY"] == str(folder / "authority")
    assert os.environ["DISPLAY"] == os.environ["CADENCE_TEST_DISPLAY"]
    xlib = ffi.CDLL("libX11.so.6")
    display = ffi.c_void_p
    atom = ffi.c_ulong
    integer = ffi.c_int

    def function(name, result, *types):
        f = getattr(xlib, name)
        f.restype = result
        f.argtypes = list(types)
        return f

    d = function("XOpenDisplay", display, ffi.c_char_p)(None)
    assert d
    root = function("XDefaultRootWindow", atom, display)(d)
    window = function("XCreateSimpleWindow", atom, display, atom, integer, integer,
                      integer, integer, integer, atom, atom)(d, root, 0, 0, 1, 1, 0, 0, 0)
    intern = function("XInternAtom", atom, display, ffi.c_char_p, integer)
    clipboard, utf8, prop = [intern(d, name, 0) for name in (b"CLIPBOARD", b"UTF8_STRING", b"CADENCE_TASK")]
    function("XConvertSelection", integer, display, atom, atom, atom, atom, atom)(
        d, clipboard, utf8, prop, window, 0)
    event = (ffi.c_long * 24)()
    read = function("XNextEvent", integer, display, display)
    while True:
        read(d, ffi.byref(event))
        if event[0] & 0xffffffff == 31:
            break
    kind, size, count, remaining, data = atom(), integer(), atom(), atom(), display()
    result = function("XGetWindowProperty", integer, display, atom, atom, ffi.c_long,
                      ffi.c_long, integer, atom, display, display, display, display, display)(
        d, window, prop, 0, 4096, 1, utf8, *map(ffi.byref, (kind, size, count, remaining, data)))
    assert result == 0 and size.value == 8 and count.value and not remaining.value
    sys.stdout.buffer.write(ffi.string_at(data, count.value))
    function("XFree", integer, display)(data)
    function("XCloseDisplay", integer, display)(d)


def copied(d, x, y):
    d.click(x, y)
    env = dict(d.env, CADENCE_TEST_DISPLAY=d.env["DISPLAY"])
    return sp.check_output([sys.executable, __file__, "--read-private-clipboard"], env=env,
                           text=True, timeout=5)


def fixture(d):
    folder = Path(d.env["CADENCE_HOME"]) / "imports"
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    path = folder / "Practice.wav"
    rate = 24000
    frames = bytearray()
    with wave.open(str(path), "wb") as f:
        f.setnchannels(2)
        f.setsampwidth(2)
        f.setframerate(rate)
        for i in range(4 * rate):
            t = i / rate
            env = 0.72 * math.sin(math.pi * (t % 0.25) / 0.25) ** 2
            phase = math.tau * t * [220, 330, 440, 550][int(t * 4) % 4]
            frames += struct.pack("<hh", round(30000 * env * math.sin(phase)),
                                  round(30000 * env * math.sin(phase * 1.5)))
        f.writeframes(frames)
    return path.name, rate, frames


def capture(d):
    name, rate, pcm = fixture(d)
    d.launch("--blank", "--input-fixture", name)
    d.query("seek", beat=4)
    d.key("ctrl+i")
    d.shot("inputs")
    assert d.status()["transport"]["audio_take"] is None
    d.click(734, 498)
    d.shot("before-capture")
    assert d.status()["transport"]["audio_take"] is None
    rev = d.revision
    d.click(801, 507)
    state = d.wait(lambda s: (s["transport"]["audio_take"] or {}).get("seconds", 0) > 0.25)
    assert not state["transport"]["playing"]
    d.shot("recording")
    for command in [{"op": "play"}, {"op": "edit", "edits": [{"op": "tempo", "bpm": 230}]},
                    {"op": "select", "track": 1}]:
        packet = json.dumps({"command": command, "if_revision": rev})
        result = sp.run([d.exe, "ctl", packet], env=d.env, capture_output=True, text=True, timeout=5)
        assert "recording" in (result.stdout + result.stderr).lower()
    d.key("space")
    review = d.wait(lambda s: (s["transport"]["audio_take"] or {}).get("phase") == "review")
    assert d.revision == rev and len(review["tracks"]) == 1
    d.shot("review")
    d.key("space")
    d.wait(lambda s: s["transport"]["playing"] and s["transport"]["audio_take"]["audition"])
    d.wait(lambda s: max(s["transport"]["master_peak"]) > 0.005)
    d.wait(lambda s: not s["transport"]["playing"])
    assert d.status()["transport"]["beat"] == 4
    d.click(803, 495)
    state = d.wait(lambda s: len(s["tracks"]) == 2)
    assert d.revision == rev + 1 and state["selection"]["track"] == 3
    clip = state["tracks"][1]["clips"][0]
    assert clip["start"] == 4 and not clip["notes"]
    d.shot("recorded-region")
    d.key("ctrl+z")
    d.wait(lambda s: len(s["tracks"]) == 1)
    d.key("ctrl+shift+z")
    d.wait(lambda s: len(s["tracks"]) == 2)
    path = Path(d.query("save", name="My recording")["path"])
    saved = json.loads(path.read_text())
    source = saved["media"][0]
    assert source["id"] == clip["audio"]["source"]
    assert source["sample"]["sample_rate"] == rate
    frames = base64.b64decode(source["sample"]["pcm_f32le"])
    assert len(frames) == round(review["transport"]["audio_take"]["seconds"] * rate) * 8
    for i in range(len(frames) // 8):
        values = struct.unpack_from("<hh", pcm, i * 4)
        assert struct.unpack_from("<ff", frames, i * 8) == tuple(x / 32768 for x in values)
    d.query("new", d.revision)
    state = d.query("open", d.revision, name=path.name)
    assert len(state["tracks"]) == 2 and "pcm_f32le" not in str(d.query("project"))
    check = Path(d.query("save", name="After reopen")["path"])
    assert json.loads(check.read_text())["media"] == saved["media"]
    print(f"Take: {len(frames) // 8} stereo frames at {rate} Hz · beat {clip['start']} · "
          f"PCM SHA-256 {hashlib.sha256(frames).hexdigest()}")
    print("Consent, remote lock, review, audible fixture, exact stereo frames, Undo, Redo and reopen: OK")


def region(d):
    name, rate, _ = fixture(d)
    d.launch("--blank")
    state = d.query("import", d.revision, name=name, beat=4)
    track = state["selection"]["track"]
    clip = state["selection"]["clip"]
    assert d.query("clip", clip=clip)["media"]["frame_count"] == rate * 4
    d.query("seek", beat=4)
    d.shot("audio-original")

    def action(label, gesture):
        rev = d.revision
        gesture()
        d.wait(lambda s: (s["undo"] or {}).get("label") == label)
        assert d.revision == rev + 1
        c = d.query("clip", clip=clip)
        print(label, "revision", d.revision, "beat", round(c["start"], 5),
              "length", round(c["length"], 5), c["audio"])
        return c

    original = d.query("clip", clip=clip)
    a = action("Trim start", lambda: d.drag(18, 645, 146, 645))
    assert a["start"] > 4 and abs(a["start"] + a["length"] - original["length"] - 4) < 1e-7
    b = action("Trim end", lambda: d.drag(1261, 645, 1070, 645))
    assert b["start"] == a["start"] and b["length"] < a["length"]
    a = action("Fade in", lambda: d.drag(151, 560, 301, 560))
    assert 0.45 < a["audio"]["fade_in"] < 0.5
    b = action("Fade out", lambda: d.drag(1066, 560, 923, 560))
    assert 0.44 < b["audio"]["fade_out"] < 0.5
    d.x("keydown", "Alt_L")
    a = action("Slip audio", lambda: d.drag(621, 614, 710, 614))
    d.x("keyup", "Alt_L")
    assert a["audio"]["offset"] > b["audio"]["offset"]
    assert abs(a["length"] - b["length"]) < 1e-7
    assert action("Reverse audio", lambda: d.click(298, 530))["audio"]["reverse"]
    assert action("Gain", lambda: d.drag(76, 531, 76, 551))["audio"]["gain"] < 0.8
    b = action("Speed", lambda: d.drag(192, 531, 192, 503))
    assert b["audio"]["speed"] > 1.6
    assert abs(b["length"] * b["audio"]["speed"] - a["length"]) < 1e-7
    d.click(584, 642)
    d.wait(lambda s: 6 < s["transport"]["beat"] < 7)
    d.shot("audio-edited")
    action("Split clip", lambda: d.click(1049, 485))
    parts = d.query("track", track=track)["clips"]
    assert len(parts) == 2 and parts[0]["audio"]["offset"] > parts[1]["audio"]["offset"]
    assert abs(sum(c["length"] for c in parts) - b["length"]) < 1e-7
    d.shot("audio-split")
    d.key("ctrl+z")
    d.wait(lambda s: s["tracks"][1]["clip_count"] == 1)
    assert d.query("clip", clip=clip) == b
    d.resize(720, 560)
    d.shot("audio-narrow")
    d.resize(540, 420)
    d.shot("audio-small")
    path = Path(d.query("save", name="Reverse edit")["path"])
    d.query("new", d.revision)
    d.query("open", d.revision, name=path.name)
    assert d.query("clip", clip=clip) == b
    check = Path(d.query("save", name="Restored edit")["path"])
    assert check.read_bytes() == path.read_bytes()
    print(f"Reopened edited WAV region: clip {clip} on track {track}, byte-identical project "
          f"({path.stat().st_size} bytes, SHA-256 {hashlib.sha256(path.read_bytes()).hexdigest()})")
    print("Trim, fade, slip, reverse, gain, varispeed, cue, split and exact hand Undo: OK")


def chords(d):
    d.launch("--blank")
    d.query("seek", beat=5.375)
    rev = d.revision
    d.key("ctrl+k")
    d.shot("chords")
    d.x("keydown", "1")
    d.wait(lambda s: s["transport"]["held"] == 3)
    d.x("keyup", "1")
    d.wait(lambda s: not s["dragging"] and not s["transport"]["held"])
    d.key("5", "6", "4")
    d.wait(lambda s: not s["dragging"])
    d.click(525, 588)
    d.key("space")
    d.wait(lambda s: s["transport"]["playing"] and s["dragging"])
    d.wait(lambda s: max(s["transport"]["master_peak"]) > 0.005)
    d.shot("chord-loop")
    assert d.revision == rev
    d.key("space")
    state = d.wait(lambda s: not s["transport"]["playing"] and not s["dragging"])
    assert abs(state["transport"]["beat"] - 5.375) < 0.01
    d.click(889, 589)
    b = d.wait(lambda s: s["variation"] is not None)
    assert d.revision == rev + 1 and len(b["tracks"]) == 2
    assert b["tracks"][1]["clips"][0]["notes"] == 32
    d.shot("chords-staged")
    d.query("keep", d.revision)
    d.key("ctrl+z")
    a = d.wait(lambda s: len(s["tracks"]) == 1)
    assert not a["tracks"][0]["clips"][0]["notes"]
    print("Chord pads, Ripple, preview restoration, Keep and hand Undo: OK")


def agent(d):
    d.launch("--blank")
    d.query("edit", d.revision, label="Three same-name phrases", edits=[{
        "op": "add_clip", "track": 1, "id": 7, "name": "First phrase",
        "start": 32.25, "length": 15.5,
        "notes": [dict(start=s, length=.5, pitch=p, velocity=.7)
                  for s, p in [(0, 67), (1.25, 70), (4., 67), (5.5, 69), (8, 65), (12, 62)]],
    }, {"op": "add_clip", "track": 1, "name": "First phrase", "start": 96, "length": 12},
        {"op": "length", "beats": 192}])
    ids = [n["id"] for n in d.query("clip", clip=7)["notes"][:2]]
    d.query("select", track=1, clip=7, notes=ids)
    point = 156.625
    d.query("seek", beat=point)
    original = d.query("project")
    d.key("ctrl+shift+a")
    d.shot("agent")
    rev = d.revision
    task = copied(d, 424, 417)
    for text in ["track ID 1, clip ID 7, Bars 9–12", "32.25000 to 47.75000",
                 f"selected note IDs {ids}", f"revision {rev}", "if_revision", "Don’t start playback"]:
        assert text in task, task
    print(task)
    config = json.loads(copied(d, 475, 545))["mcpServers"]["cadence"]
    command = copied(d, 664, 545)
    inspect = copied(d, 820, 545)
    exe = Path(d.exe)
    launcher = exe.parents[2] / "cadence" if exe.parent.parent.name == "target" else exe
    private = d.env["CADENCE_SOCKET"]
    assert config == {"command": str(launcher), "args": ["mcp"], "env": {"CADENCE_SOCKET": private}}
    binding = [f"CADENCE_SOCKET={private}", str(launcher)]
    assert shlex.split(command) == binding + ["mcp"]
    assert shlex.split(inspect) == binding + ["ctl", "inspect"]
    outside = d.folder / "external"
    outside.mkdir(mode=0o700)
    env = {"PATH": "/run/current-system/sw/bin:/usr/bin:/bin", "HOME": str(outside),
           "XDG_RUNTIME_DIR": str(outside), "CADENCE_HOME": str(outside / "music")}

    def invoke(args, messages="", extra=None):
        return sp.run(args, env=env | (extra or {}), cwd=outside, input=messages, check=True,
                      capture_output=True, text=True, timeout=30).stdout

    def mcp(tool, use_config=False, fail=False, **kwargs):
        packets = [
            {"id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25",
             "capabilities": {}, "clientInfo": {"name": "native-journey", "version": "1"}}},
            {"method": "notifications/initialized"},
            {"id": 2, "method": "tools/call", "params": {"name": "cadence_" + tool, "arguments": kwargs}},
        ]
        wire = "".join(json.dumps({"jsonrpc": "2.0", **p}) + "\n" for p in packets)
        if use_config:
            out = invoke([config["command"], *config["args"]], wire, config["env"])
        else:
            out = invoke(["/bin/sh", "-c", command], wire)
        init, reply = map(json.loads, out.splitlines())
        assert init["id"] == 1 and "result" in init and reply["id"] == 2
        payload = json.loads(reply["result"]["content"][0]["text"])
        assert reply["result"]["isError"] == fail, payload
        return payload

    current = json.loads(invoke(["/bin/sh", "-c", inspect]))
    assert current["revision"] == rev and current["data"]["selection"]["notes"] == ids
    for config_launch in [False, True]:
        inspected = mcp("inspect", use_config=config_launch)
        assert inspected["revision"] == rev and inspected["data"]["selection"] == current["data"]["selection"]
    print("Copied command, config and Inspect reached the private selection from a clean system PATH and HOME")
    d.key("Escape")
    preview = mcp("listen", start=32, beats=16, if_revision=rev)["data"]["analysis"]
    track = current["data"]["next_id"]
    edits = [
        dict(op="add_track", id=track, name="Dusk reply", instrument="bell", color=4),
        dict(op="track", track=track, gain=.46, pan=.22, delay=.10),
        dict(op="add_clip", track=track, name="Light through the curtains", start=32.25, length=15.5,
             notes=[dict(start=s, length=.72, pitch=p, velocity=.62)
                    for s, p in [(2.1, 74), (3, 72), (6.35, 70), (9.5, 69), (13, 65), (14, 67)]]),
    ]
    staged = mcp("propose", if_revision=rev, edits=edits, label="Light through the curtains")
    b = d.wait(lambda s: s["variation"] and s["variation"]["side"] == "b")
    assert staged["revision"] == d.revision == rev + 1
    assert b["transport"]["comparison"] == {"active": False, "start": 32., "beats": 16.}
    assert not b["transport"]["playing"] and b["transport"]["beat"] == point
    assert d.query("project")["tracks"][0] == original["tracks"][0]
    d.shot("agent-take")
    for side in ["a", "b"]:
        listened = mcp("listen", side=side, start=32, beats=16, if_revision=rev+1)["data"]
        analysis = listened["analysis"]
        assert listened["variation"]["side"] == side
        assert analysis["clipped_samples"] == 0 and not analysis["silent"]
        if side == "a":
            assert analysis == preview
        else:
            assert analysis["rms_dbfs"] != preview["rms_dbfs"]
        live = d.status()
        assert live["variation"]["side"] == "b" and live["transport"]["beat"] == point
        assert not live["transport"]["playing"] and live["view"] == b["view"]
        print(side.upper(), "peak", analysis["peak_dbfs"], "RMS", analysis["rms_dbfs"], "dBFS")
    assert not d.query("files")["projects"]
    d.key("ctrl+shift+a")
    d.shot("agent-pending")
    assert "Do not edit, propose or switch sides" in copied(d, 422, 397)
    d.key("Escape")
    d.click(820, 85)
    active = d.wait(lambda s: s["transport"]["comparison"]["active"] and s["transport"]["playing"])
    assert 32 <= active["transport"]["beat"] < 34
    d.wait(lambda s: max(s["transport"]["master_peak"]) > .001)
    d.shot("agent-cued")
    d.click(954, 84)
    a = d.wait(lambda s: s["variation"]["side"] == "a")
    assert a["transport"]["beat"] >= active["transport"]["beat"]
    assert a["transport"]["comparison"]["active"] and d.query("project") == original
    d.click(1039, 84)
    d.wait(lambda s: s["variation"]["side"] == "b")
    d.click(820, 85)
    resume = d.wait(lambda s: not s["transport"]["comparison"]["active"])
    assert resume["view"] == b["view"]
    assert not resume["transport"]["playing"] and resume["transport"]["beat"] == point
    d.click(820, 85)
    d.wait(lambda s: s["transport"]["playing"])
    d.click(1125, 85)
    kept = d.wait(lambda s: not s["variation"])
    assert not kept["transport"]["playing"] and kept["transport"]["beat"] == point
    assert kept["undo"]["author"] == "agent" and kept["undo"]["label"] == "Light through the curtains"
    d.key("ctrl+z")
    d.wait(lambda s: len(s["tracks"]) == 1)
    assert d.query("project") == original
    d.query("seek", beat=5.5)
    d.query("play")
    d.wait(lambda s: s["transport"]["beat"] > 5.65)
    edits[0]["id"] = edits[1]["track"] = edits[2]["track"] = d.status()["next_id"]
    mcp("propose", if_revision=d.revision, edits=edits, label="An alternative reply")
    take = d.wait(lambda s: s["variation"] is not None)
    assert take["transport"]["playing"] and 5.5 < take["transport"]["beat"] < 9.
    d.click(820, 85)
    d.wait(lambda s: s["transport"]["comparison"]["active"] and 32 < s["transport"]["beat"] < 34.)
    d.click(1201, 85)
    discarded = d.wait(lambda s: s["variation"] is None)
    assert discarded["transport"]["playing"] and 5.5 < discarded["transport"]["beat"] < 10.
    d.query("pause")
    assert d.query("project") == original
    before = d.revision
    d.drag(865, 32, 865, 11)
    d.wait(lambda s: s["bpm"] != original["bpm"])
    assert d.revision == before + 1
    rejected = mcp("propose", fail=True, if_revision=before, edits=edits, label="Out of date")
    assert "stale" in rejected["error"].lower()
    last = d.status()
    assert not last["variation"] and len(last["tracks"]) == 1
    print("Stopped A/B at bar 40, cue bars 9–12, Return, Keep, Undo, live Discard and stale refusal: OK")


def main():
    parser = argparse.ArgumentParser(description="Private, silent X11 musician journeys")
    parser.add_argument("binary", type=Path, nargs="?", default=Path("target/debug/cadence"))
    parser.add_argument("--output", type=Path, default=Path("target/journeys"))
    cases = [capture, region, chords, agent]
    parser.add_argument("--case", choices=[f.__name__ for f in cases])
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    print("Private Xvfb, --silent, isolated data and control socket. Stereo fixture only, no physical inputs.")
    with args.binary.open("rb") as binary:
        print(args.binary.name, "SHA-256", hashlib.file_digest(binary, "sha256").hexdigest())
    for case in cases:
        if args.case and args.case != case.__name__:
            continue
        with tempfile.TemporaryDirectory(prefix="cad-journey-") as tmp, ExitStack() as stack:
            desktop = Desktop(args.binary, Path(tmp), args.output, stack)
            case(desktop)


if __name__ == "__main__":
    if sys.argv[1:] == ["--read-private-clipboard"]:
        isolated_clipboard()
    else:
        main()
