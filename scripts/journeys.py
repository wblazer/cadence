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
import shutil
import struct
import subprocess as sp
import sys
import tempfile
import time
import wave
import zipfile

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


def hand_guard(d, op, **args):
    packet = json.dumps({"if_revision": d.revision, "command": {"op": op, **args}})
    response = sp.run([d.exe, "ctl", packet], env=d.env, capture_output=True, text=True, timeout=5)
    payload = json.loads(response.stdout)
    assert not payload["ok"] and "hand edit" in payload["error"].lower(), payload
    assert payload["revision"] == d.revision


def dialog_guard(d):
    d.launch()
    original = d.query("project")
    first, second = original["tracks"][:2]
    for x, y, button, name in [(88, 131, 3, "Night Bus"), (314, 130, 3, "Ink"), (103, 548, 1, "Key Relay")]:
        d.click(x, y, button)
        d.key("ctrl+a")
        d.x("type", "--delay", 24, name)
        d.wait(lambda s: s.get("editing_dialog"))
        rev = d.revision
        hand_guard(d, "select", track=second["id"])
        hand_guard(d, "edit", edits=[{"op": "tempo", "bpm": 135}])
        assert d.query("project") == original
        d.key("Return")
        d.wait(lambda s: not s.get("editing_dialog") and d.revision == rev + 1)
        left, right = d.query("project")["tracks"][:2]
        assert right == second and left["id"] == first["id"]
        assert name in (left["name"], left["clips"][0]["name"], (left["patch"].get("graph") or {}).get("name"))
        d.key("ctrl+z")
        d.wait(lambda s: s["redo"])
        assert d.query("project") == original
    d.key("ctrl+shift+a")
    d.query("select", track=second["id"])
    assert d.status()["selection"]["track"] == second["id"]
    print("Remote changes wait for track, clip and sound edits; Agent stays connected: OK")


def form(d):
    d.launch("--blank")
    d.query("idea", d.revision, kind="start", style="pocket", seed=22)
    d.query("keep", d.revision)
    source = d.query("project")
    assert source["length"] == 16
    rev = d.revision
    d.query("seek", beat=5.875)
    d.wait(lambda s: s["transport"]["beat"] == 5.875)
    d.click(33, 452)
    d.shot("form")
    d.click(512, 405)
    d.key("ctrl+d", "shift+Right")
    d.shot("form-arrange")
    d.key("ctrl+z", "ctrl+z", "ctrl+z", "End", "space")
    hearing = d.wait(lambda s: s["transport"]["playing"] and s["transport"]["beat"] >= 96
                     and max(s["transport"]["master_peak"]) > 0.005)
    assert hearing["dragging"] and d.revision == rev
    assert d.query("project") == source
    hand_guard(d, "pause")
    hand_guard(d, "seek", beat=0)
    d.shot("form-coda")
    d.key("ctrl+Return")
    live = d.wait(lambda s: s["variation"] is not None and s["transport"]["comparison"]["active"])
    assert live["length"] == 112 and live["transport"]["playing"]
    assert 96 <= live["transport"]["beat"] < 112
    assert live["transport"]["comparison"]["start"] >= 92
    phrase = d.query("clip", clip=live["selection"]["clip"])
    assert phrase["start"] == 96 and not phrase["muted"] and phrase["notes"]
    d.shot("form-take")
    d.query("discard", d.revision)
    d.wait(lambda s: not s["transport"]["playing"] and s["transport"]["beat"] == 5.875)
    assert d.query("project") == source

    order = d.query("form_chart")["suggested"]
    d.query("form", d.revision, order=order)
    d.query("seek", beat=96.125)
    d.wait(lambda s: s["transport"]["beat"] == 96.125)
    for side in ("a", "b", "a"):
        assert d.query("compare", side=side)["beat"] == 96.125
        time.sleep(0.12)
        state = d.status()
        assert state["transport"]["beat"] == 96.125 and state["view"]["beats"] == 112
        assert not state["transport"]["comparison"]["active"]
        assert state["length"] == (16 if side == "a" else 112)
    d.query("seek", beat=15.85)
    d.query("play")
    d.wait(lambda s: s["transport"]["beat"] > 16.1)
    d.query("compare", side="b")
    d.wait(lambda s: 16.1 < s["transport"]["beat"] < 20)
    d.query("pause")
    d.query("seek", beat=96.125)
    d.wait(lambda s: s["transport"]["beat"] == 96.125)
    d.query("cue", d.revision, enabled=True)
    d.wait(lambda s: s["transport"]["playing"] and s["transport"]["comparison"]["active"])
    d.query("compare", side="a")
    d.resize(480, 360)
    d.key("ctrl+e")
    d.wait(lambda s: s.get("editing_dialog"))
    d.click(238, 145)
    d.shot("form-export-original")
    hand_guard(d, "compare", side="b")
    d.click(382, 307)
    d.wait(lambda s: not s.get("editing_dialog"))
    target = Path(d.env["CADENCE_HOME"]) / "exports" / f'{source["name"]}.zip'
    until = time.monotonic() + 45
    while not target.is_file():
        assert time.monotonic() < until, "Compact stems export did not finish"
        time.sleep(.1)
    with zipfile.ZipFile(target) as stems:
        manifest = json.loads(stems.read("manifest.json"))
        assert manifest["beats"] == source["length"] == 16
        assert manifest["sample_rate"] == 48000 and "Reference.wav" in stems.namelist()
    assert d.status()["transport"]["comparison"]["active"]
    d.query("cue", d.revision, enabled=False)
    d.wait(lambda s: not s["transport"]["playing"] and s["transport"]["beat"] == 96.125)
    d.query("discard", d.revision)
    assert d.query("project") == source

    d.query("song", d.revision, name="Apricot Radio")
    original = d.query("project")
    assert original["length"] == 224
    d.resize(540, 420)
    d.key("ctrl+f")
    d.click(157, 90)
    d.shot("form-reprise")
    d.click(433, 362)
    compact = d.wait(lambda s: s["variation"] is not None and s["length"] == 256)
    assert not compact["transport"]["playing"]
    before = d.query("project")
    entry = d.query("variation")["entry"]
    assert entry["clips_delta"] > 0 and entry["notes_delta"] > 0
    d.shot("form-take-small")
    d.query("keep", d.revision)
    assert d.query("project") == before
    d.key("ctrl+z")
    d.wait(lambda s: s["length"] == 224)
    assert d.query("project") == original
    print("Form: Song arc 4→28, draft edits, Coda, shared A/B clock and Return, compact Reprise 56→64, Keep/Undo: OK")


def first_keys(d):
    d.launch("--blank")
    before = d.query("project")
    d.shot("first-keys")
    d.x("keydown", "a", "keydown", "d", "keydown", "g")
    d.wait(lambda s: s["transport"]["held"] == 3 and max(s["transport"]["master_peak"]) > 0.01)
    d.shot("first-chord")
    d.x("keyup", "a", "keyup", "d", "keyup", "g")
    d.wait(lambda s: not s["transport"]["held"])
    assert d.query("project") == before
    d.click(866, 248)
    d.wait(lambda s: s["transport"]["recording"])
    d.x("mousemove", "--window", d.window, 582, 291, "mousedown", 1)
    d.wait(lambda s: s["transport"]["held"] == 1)
    time.sleep(0.12)
    d.x("mouseup", 1)
    d.wait(lambda s: s["transport"]["note_take"]["notes"] == 1)
    d.x("keydown", "s", "keydown", "f", "keydown", "h")
    d.wait(lambda s: s["transport"]["held"] == 3)
    d.shot("first-recording")
    d.x("keyup", "s", "keyup", "f", "keyup", "h")
    d.wait(lambda s: s["transport"]["note_take"]["notes"] == 4)
    d.click(866, 248)
    d.wait(lambda s: not s["transport"]["recording"])
    d.query("pause")
    notes = d.query("clip", clip=2)["notes"]
    assert sorted(n["pitch"] for n in notes) == [61, 62, 65, 69]
    d.shot("first-phrase")
    d.key("ctrl+z")
    d.wait(lambda s: not s["tracks"][0]["clips"][0]["notes"])
    assert d.query("project") == before
    d.resize(540, 420)
    d.shot("first-keys-small")
    d.x("mousemove", "--window", d.window, 170, 204, "mousedown", 1)
    d.wait(lambda s: s["transport"]["held"] == 1)
    d.x("mouseup", 1)
    d.wait(lambda s: not s["transport"]["held"])
    print("Blank → sounding A D G; on-screen sharp plus S F H captured in one take; Undo and narrow keys: OK")


def held_controls(d):
    d.launch("--blank")
    rev = d.revision

    def hold(key, check):
        d.x("keydown", key)
        try:
            d.wait(check)
            until = time.monotonic() + 1.2
            while time.monotonic() < until:
                time.sleep(.07)
                assert check(d.status()), f"Unexpected repeat of {key}"
        finally:
            d.x("keyup", key)

    hold("space", lambda s: s["transport"]["playing"])
    d.key("space")
    d.wait(lambda s: not s["transport"]["playing"])
    hold("ctrl+d", lambda s: d.revision == rev + 1 and len(s["tracks"][0]["clips"]) == 2)
    d.key("ctrl+z")
    d.wait(lambda s: len(s["tracks"][0]["clips"]) == 1)
    hold("r", lambda s: s["transport"]["recording"] and s["transport"]["playing"])
    d.key("a")
    d.wait(lambda s: s["transport"]["note_take"]["notes"] == 1)
    d.key("space")
    d.wait(lambda s: not s["transport"]["recording"])
    assert len(d.query("clip", clip=2)["notes"]) == 1
    for key, mod in [("a", "Control_L"), ("semicolon", "Shift_L")]:
        d.x("keydown", key)
        d.wait(lambda s: s["transport"]["held"] == 1)
        d.x("keydown", mod, "keyup", key, "keyup", mod)
        d.wait(lambda s: not s["transport"]["held"])
    d.key("ctrl+k")
    d.x("keydown", "1")
    d.wait(lambda s: s["transport"]["held"] >= 3)
    d.x("keydown", "Control_L+Shift_L", "keyup", "1", "keyup", "Control_L+Shift_L")
    d.wait(lambda s: not s["transport"]["held"])
    d.key("Escape", "ctrl+f")
    d.x("keydown", "space")
    d.wait(lambda s: s["transport"]["playing"])
    d.x("keydown", "Control_L", "keyup", "space", "keyup", "Control_L")
    d.key("space")
    d.wait(lambda s: not s["transport"]["playing"])
    d.key("Escape")
    print("Holding Space, Ctrl+D or R fires once; one note recorded: OK")
    print("Notes, chord pad and Form release even after modifier keys change: OK")


def keys(d):
    d.launch("--blank")
    start = 34.75
    d.query("edit", d.revision, edits=[
        dict(op="tempo", bpm=120),
        dict(op="add_clip", track=1, start=start, length=2., name="After loop"),
    ])
    rev = d.revision
    original = d.query("project")
    assert original["loop_end"] == 16.
    d.key("r")
    first = d.wait(lambda s: start+.4 < s["transport"]["beat"] < start+.7)
    assert first["transport"]["note_take"] == {
        "clip": 3, "track": 1, "start": start, "beats": 2., "notes": 0, "grid": .25,
    }
    d.x("keydown", "a")
    time.sleep(.11)
    d.x("keyup", "a")
    d.wait(lambda s: s["transport"]["note_take"]["notes"] == 1)
    assert d.revision == rev and d.query("project") == original
    d.wait(lambda s: s["transport"]["beat"] > start+1.6)
    quiet = d.wait(lambda s: s["transport"]["beat"] < start+.3)
    peak = max(quiet["transport"]["master_peak"])
    lap = d.wait(lambda s: max(s["transport"]["master_peak"]) > max(.03, peak*2))
    assert lap["transport"]["beat"] < start+1.5 and not lap["transport"]["held"]
    d.shot("keys-loop")
    d.key("space")
    done = d.wait(lambda s: not s["transport"]["recording"])
    assert not done["transport"]["playing"] and d.revision == rev + 1
    notes = d.query("clip", clip=3)["notes"]
    assert len(notes) == 1 and notes[0]["pitch"] == 60
    assert notes[0]["start"] in [.5, .75, 1.]
    assert d.query("project")["loop_end"] == original["loop_end"]
    d.key("ctrl+z")
    d.wait(lambda s: s["tracks"][0]["clips"][1]["notes"] == 0)
    assert d.query("project") == original
    d.key("ctrl+i")
    d.shot("inputs-keys")
    d.click(572, 559)
    d.wait(lambda s: not s["view"]["record_snap"])
    d.key("Escape")
    d.key("r")
    d.wait(lambda s: start+.3 < s["transport"]["beat"] < start+.7)
    d.x("keydown", "s")
    time.sleep(.14)
    d.x("keyup", "s")
    d.key("space")
    d.wait(lambda s: not s["transport"]["recording"])
    natural = d.query("clip", clip=3)["notes"]
    assert len(natural) == 1 and natural[0]["pitch"] == 62
    assert .25 < natural[0]["length"] < .8 and natural[0]["length"] % .2375 > 1e-6
    d.key("q")
    d.wait(lambda s: s["undo"]["label"] == "Quantize notes")
    quantized = d.query("clip", clip=3)["notes"]
    assert quantized[0]["start"] % .25 == 0.
    print("Laptop keys: late clip looping and sounding across passes, Undo, natural timing and Q: OK")


def edit(d):
    d.launch("--blank")

    def notes(clip=2):
        return d.query("clip", clip=clip)["notes"]

    def hit(key, check):
        before = d.revision
        d.key(key)
        s = d.wait(check)
        assert d.revision == before + 1, (key, before, d.revision)
        return s

    start = d.revision
    d.key("Delete")
    assert not notes() and start == d.revision
    d.click(290, 684)
    d.drag(355, 655, 408, 655)
    d.click(476, 608)
    d.wait(lambda s: s["tracks"][0]["clips"][0]["notes"] == 3)
    assert [(n["start"], n["length"], n["pitch"]) for n in notes()] == [
        (0.25, 0.25, 60), (1.25, 1.0, 62), (3.25, 0.25, 65)]
    d.x("keydown", "Shift_L")
    d.drag(278, 703, 455, 631)
    d.x("keyup", "Shift_L")
    d.wait(lambda s: s["selection"]["notes"] == [3, 4])
    d.drag(290, 684, 354, 670)
    d.wait(lambda s: s["undo"]["label"] == "Move notes")
    assert [(n["start"], n["pitch"]) for n in notes()] == [(1.25, 61), (2.25, 63), (3.25, 65)]
    d.x("keydown", "Alt_L")
    d.drag(354, 670, 479, 670)
    d.x("keyup", "Alt_L")
    d.wait(lambda s: s["selection"]["notes"] == [6, 7])
    assert len(notes()) == 5
    hit("ctrl+z", lambda s: s["tracks"][0]["clips"][0]["notes"] == 3)
    d.key("ctrl+a")
    d.wait(lambda s: s["selected_note_count"] == 3)
    hit("shift+Up", lambda s: s["undo"]["label"].startswith("Transpose"))
    hit("alt+Right", lambda s: s["undo"]["label"] == "Nudge notes")
    hit("shift+Right", lambda s: s["undo"]["label"] == "Resize notes")
    assert [(n["id"], n["start"], n["length"], n["pitch"]) for n in notes()] == [
        (3, 1.28125, 0.5, 73), (4, 2.28125, 1.25, 75), (5, 3.28125, 0.5, 77)]
    d.key("ctrl+c", "Escape", "Right", "shift+Right")
    d.wait(lambda s: s["transport"]["beat"] == 4.25)
    hit("ctrl+v", lambda s: s["selection"]["notes"] == [8, 9, 10])
    assert [n["start"] for n in notes()[3:]] == [4.25, 5.25, 6.25]
    hit("ctrl+d", lambda s: s["selection"]["notes"] == [11, 12, 13])
    hit("ctrl+x", lambda s: s["tracks"][0]["clips"][0]["notes"] == 6)
    d.query("edit", d.revision, edits=[
        dict(op="add_track", name="Alto", id=20), dict(op="add_clip", id=21, track=20, start=3, length=2),
    ])
    d.query("select", clip=21)
    d.query("seek", beat=5.5)
    hit("ctrl+v", lambda s: s["selection"]["notes"] == [22, 23, 24])
    assert [n["start"] for n in notes(21)] == [2.5, 3.5, 4.5]
    assert d.query("clip", clip=21)["length"] == 8
    hit("BackSpace", lambda s: s["tracks"][1]["clips"][0]["notes"] == 0)
    hit("ctrl+z", lambda s: s["tracks"][1]["clips"][0]["notes"] == 3)
    d.query("view", start=0., beats=32.)
    time.sleep(0.12)
    d.drag(856, 196, 1028, 196)
    d.wait(lambda s: s["undo"]["label"] == "Draw clip")
    added = d.query("clip", clip=25)
    assert added["start"] == 19 and added["length"] == 6
    d.drag(1035, 196, 1100, 196)
    d.wait(lambda s: s["undo"]["label"] == "Resize clip")
    assert d.query("clip", clip=25)["length"] == 8
    d.x("keydown", "Alt_L")
    d.drag(900, 196, 971, 131)
    d.x("keyup", "Alt_L")
    d.wait(lambda s: s["selection"]["clip"] == 26)
    assert d.query("clip", clip=26)["track"] == 1
    d.drag(991, 131, 1055, 196)
    d.wait(lambda s: s["selection"]["track"] == 20)
    assert d.query("clip", clip=26)["start"] == 23
    hit("Up", lambda s: s["selection"]["track"] == 1)
    hit("Right", lambda s: s["undo"]["label"] == "Nudge clip")
    hit("shift+Left", lambda s: s["undo"]["label"] == "Resize clip")
    moved = d.query("clip", clip=26)
    assert moved["start"] == 23.25 and moved["length"] == 7.75
    d.x("keydown", "ctrl", "mousemove", "--window", d.window, 595, 196, "click", 4, "keyup", "ctrl")
    zoom = d.wait(lambda s: s["view"]["beats"] < 32)["view"]
    d.drag(324, 452, 600, 452)
    d.wait(lambda s: s["view"]["start"] > zoom["start"] + 8)
    d.shot("hand-edit")
    print("Hand edit: drawn C4, group move/Alt-copy, fine steps, octave, clipboard across tracks, "
          "clip draw/resize/Alt-copy/move, timeline zoom & overview: OK")


def clipboard(d):
    name, _, _ = fixture(d)
    d.launch("--blank")
    source = d.query("import", d.revision, name=name, beat=4.)
    clip = source["selection"]["clip"]
    d.query("edit", d.revision, edits=[
        dict(op="clip", clip=clip, audio=dict(speed=1.5, reverse=True, fade_in=.31))])
    original = d.query("clip", clip=clip)
    d.key("ctrl+a", "ctrl+x")
    d.wait(lambda s: s["tracks"][1]["clip_count"] == 0)
    assert not d.query("project").get("media")
    d.query("edit", d.revision, edits=[dict(op="tempo", bpm=131)])
    d.query("seek", beat=13.5)
    d.query("select", track=1)
    d.key("ctrl+v")
    state = d.wait(lambda s: s["tracks"][0]["clip_count"] == 2)
    pasted = d.query("clip", clip=state["selection"]["clip"])
    assert pasted["start"] == 13.5 and pasted["track"] == 1 and pasted["id"] != clip
    assert abs(pasted["length"] * 60 / 131 - 4. / 1.5) < 1e-8
    assert pasted["audio"] == {**original["audio"], "source": pasted["media"]["id"]}
    assert pasted["media"] == {**original["media"], "id": pasted["audio"]["source"]}
    d.key("ctrl+z")
    d.wait(lambda s: s["tracks"][0]["clip_count"] == 1)
    stable = d.revision
    d.key("Delete")
    assert d.status()["tracks"][0]["clip_count"] == 1 and d.revision == stable
    d.key("ctrl+shift+z")
    d.wait(lambda s: s["tracks"][0]["clip_count"] == 2)
    assert d.query("clip", clip=pasted["id"]) == pasted
    print("Audio clipboard: cut last reference, paste across tempo/track, Undo, safe fallback and Redo: OK")


def bank(d):
    d.launch("--blank")
    original = d.query("project")
    presets = d.query("library")["presets"]
    assert len(presets) >= 64 and presets[63]["name"] == "Key Relay"
    assert sum("fx_grid" in p for p in presets[37:64]) == 7
    rev = d.revision
    d.click(102, 546)
    d.click(408, 133)
    d.shot("sound-browser")
    d.x("type", "--delay", 30, "FX")
    d.shot("paired-fx")
    d.key("ctrl+a")
    d.x("type", "--delay", 30, "relay KEY")
    d.shot("find-relay")
    d.x("mousemove", "--window", d.window, 361, 239, "mousedown", 1)
    preview = d.wait(lambda s: s["dragging"] and s["transport"]["held"] == 1
                     and max(s["transport"]["master_peak"]) > 0.002)
    d.x("mouseup", 1)
    d.wait(lambda s: not s["dragging"] and not s["transport"]["held"])
    assert d.query("project") == original and d.revision == rev
    d.key("Return")
    d.wait(lambda s: s["undo"] and s["undo"]["label"] == "Load Key Relay")
    patch = d.query("track", track=1)["patch"]
    assert patch["graph"]["name"] == "Key Relay"
    assert len(patch["graph"]["nodes"]) == presets[63]["grid_nodes"]
    d.x("keydown", "a", "keydown", "g")
    d.wait(lambda s: s["transport"]["held"] == 2 and max(s["transport"]["master_peak"]) > 0.005)
    d.shot("relay-playing")
    d.x("keyup", "a", "keyup", "g")
    d.click(157, 484)
    d.click(1135, 530)
    d.x("type", "--delay", 27, "Relay keeper")
    d.key("Return")
    d.wait(lambda _: (Path(d.env["CADENCE_HOME"]) / "patches" / "Relay keeper.cadence-patch").exists())
    d.key("Escape", "ctrl+z")
    d.wait(lambda s: not s["undo"])
    assert d.query("project") == original
    d.click(88, 531)
    d.click(483, 90)
    d.shot("personal-shelf")
    d.click(873, 142)
    d.wait(lambda s: s["variation"] and s["variation"]["side"] == "b")
    assert d.query("track", track=1)["patch"] == patch
    d.query("keep", d.revision)
    d.key("ctrl+z")
    d.wait(lambda s: not s["undo"])
    assert d.query("project") == original
    d.query("select", track=1, panel="notes")
    d.click(102, 546)
    d.resize(480, 360)
    d.x("type", "--delay", 30, "Key Relay")
    d.shot("find-relay-small")
    d.key("Return")
    d.wait(lambda s: s["undo"] and s["undo"]["label"] == "Load Key Relay")
    assert d.query("track", track=1)["patch"] == patch
    d.resize(1280, 800)
    d.key("ctrl+g")
    d.shot("relay-grid")
    print(f"Sound browser: {len(presets)} voices, Grid + FX search, held Key Relay {preview['transport']['master_peak']}, "
          "personal A/B, Keep, Undo, 480×360: OK")


def console(d):
    d.launch()
    original = d.query("project")

    def change(action, *args):
        rev = d.revision
        action(*args)
        d.wait(lambda s: d.revision == rev + 1 and not s["dragging"])
        return d.query("track", track=1)

    def panel(name):
        d.wait(lambda s: s["selection"]["panel"] == name)

    def levels():
        return d.query("listen", start=0, beats=4)["analysis"]["rms_dbfs"]

    d.click(238, 488)
    panel("mix")
    assert change(d.click, 96, 745)["solo"]
    before = levels()
    assert change(d.click, 74, 745)["muted"] and levels() == -120
    change(d.key, "ctrl+z")
    assert change(d.drag, 45, 632, 45, 661)["gain"] < 0.5 and levels() < before - 6
    assert change(d.drag, 52, 557, 87, 557)["pan"] > 0.3
    assert change(d.drag, 25, 576, 25, 526)["reverb"] > 0.5
    rev = d.revision
    d.click(84, 580)
    panel("automation")
    assert d.revision == rev
    assert not change(d.click, 1048, 487)["automation"]
    d.click(234, 487)
    panel("mix")
    assert change(d.drag, 84, 580, 84, 523)["delay"] > 0.5
    d.click(29, 746)
    panel("sound")
    assert change(d.click, 1193, 568)["inserts"][0]["bypass"]
    assert change(d.drag, 769, 655, 769, 604)["inserts"][0]["amount"] > 0.6
    assert change(d.drag, 393, 634, 590, 700)["inserts"][0]["tone"] > 0.7
    d.click(168, 747)
    assert change(d.click, 499, 229)["inserts"][1]["kind"] == "drive"
    assert change(d.click, 1130, 568)["inserts"][0]["kind"] == "drive"
    d.click(316, 529)
    assert len(change(d.click, 1193, 568)["patch"]["mods"]) == 3
    assert change(d.drag, 1112, 686, 1112, 628)["patch"]["mods"][2]["amount"] > 0.8
    d.key("ctrl+g")
    panel("grid")
    assert change(d.click, 1211, 89)["patch"]["graph"]["right"] == 8
    d.x("mousemove", "--window", d.window, 839, 343, "mousedown", 1)
    cable = d.wait(lambda s: s["dragging"])
    hand_guard(d, "select", track=cable["tracks"][1]["id"])
    d.x("mousemove", "--window", d.window, 855, 364, "mouseup", 1)
    d.wait(lambda s: not s["dragging"])
    assert d.query("track", track=1)["patch"]["graph"]["right"] == 8
    assert change(d.drag, 839, 343, 907, 436)["patch"]["graph"]["right"] == 7
    d.key("ctrl+shift+g")
    d.wait(lambda s: s["selection"]["grid_fx"])
    assert change(d.click, 1211, 89)["patch"]["fx_graph"]["right"] == 5
    assert change(d.drag, 617, 345, 687, 437)["patch"]["fx_graph"]["right"] == 4
    assert change(d.drag, 1040, 311, 1199, 311)["patch"]["fx_graph"]["nodes"][3]["unit"]["hz"] > 2000
    assert change(d.click, 907, 90)["patch"]["fx_wet"] == 0
    while d.status()["undo"]:
        d.query("undo", d.revision)
    assert d.query("project") == original

    d.query("select", track=1, panel="automation")
    d.click(60, 557)
    for x, y in [(263, 683), (362, 590), (487, 730)]:
        change(d.click, x, y)
    auto = change(d.drag, 362, 590, 394, 626)["automation"]
    points = next(a["points"] for a in auto if a["param"] == "gain")
    assert [p["beat"] for p in points] == [2.75, 10.75, 16.25]
    d.shot("volume-curve")
    auto = change(d.click, 394, 626, 3)["automation"]
    assert len(next(a["points"] for a in auto if a["param"] == "gain")) == 2
    d.click(234, 487)
    panel("mix")
    rev = d.revision
    d.key("space")
    d.wait(lambda s: s["transport"]["playing"] and max(s["transport"]["master_peak"]) > 0.01)
    d.shot("mix-follows")
    d.key("space")
    d.click(44, 620)
    panel("automation")
    assert d.revision == rev and d.query("track", track=1)["automation"] == auto
    print("Mixer, audible solo/mute/fader, sends, inserts, modulation, both Grids, hand curves and automated controls: OK")


def melody(d):
    source = Path(__file__).resolve().parents[1] / "examples" / "Pocket Finch.wav"
    home = Path(d.env["CADENCE_HOME"])
    (home / "imports").mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, home / "imports" / source.name)
    d.launch("--blank")
    d.query("edit", d.revision, edits=[dict(op="tempo", bpm=100)])
    focus = d.query("import", d.revision, name=source.name, beat=4)
    clip = focus["selection"]["clip"]
    d.query("seek", beat=4)
    original = d.query("project")
    saved_rev = d.revision
    d.shot("melody-source")
    d.click(1218, 528)
    d.shot("melody")
    d.resize(540, 420)
    d.shot("melody-small")
    d.click(436, 317)
    s = d.wait(lambda s: s["variation"] and s["variation"]["side"] == "b")
    assert d.revision == saved_rev + 1
    assert not s["transport"]["playing"] and not s["melody_busy"]
    take = d.query("variation")
    analysis = take["analysis"]
    assert analysis["source_clip"] == clip and analysis["snap"] is False
    assert analysis["pitches"] == [57, 60, 64, 65, 67, 64, 60, 58, 62, 64, 62, 60, 57, 53]
    assert analysis["uncertain"] == [1, 5, 9, 12] and 0.84 < analysis["confidence"] < 0.88
    assert d.query("clip", clip=clip)["muted"]
    created = take["created"]["clips"][0]
    notes = d.query("clip", clip=created)
    assert (notes["start"], notes["length"]) == (4., 8.)
    assert [n["pitch"] for n in notes["notes"]] == analysis["pitches"]
    d.shot("melody-take-small")
    d.resize(1280, 800)
    d.shot("melody-take")
    d.click(111, 83)
    d.shot("melody-details")
    d.key("Escape")
    levels = [d.query("listen", d.revision, side=side, start=4, beats=8)["analysis"]
              for side in ("a", "b")]
    assert all(not result["silent"] for result in levels)
    assert levels[0]["rms_dbfs"] != levels[1]["rms_dbfs"]
    d.click(816, 85)
    d.wait(lambda s: s["transport"]["comparison"]["active"] and
           s["transport"]["playing"] and 4.12 < s["transport"]["beat"] < 12)
    d.click(950, 86)
    d.wait(lambda s: s["variation"]["side"] == "a" and s["transport"]["playing"])
    assert d.query("project") == original
    d.click(1037, 86)
    d.wait(lambda s: s["variation"]["side"] == "b" and s["transport"]["playing"])
    d.click(1125, 86)
    committed = d.wait(lambda s: not s["variation"] and not s["transport"]["playing"])
    assert committed["transport"]["beat"] == 4 and d.revision == saved_rev + 2
    assert committed["undo"]["label"] == "Melody · Sugar Reed"
    d.key("ctrl+z")
    d.wait(lambda s: len(s["tracks"]) == 2)
    assert d.query("project") == original
    d.key("ctrl+shift+z")
    d.wait(lambda s: len(s["tracks"]) == 3)
    assert d.query("clip", clip=created) == notes
    path = Path(d.query("save", name="Follow the finch")["path"])
    d.query("new", d.revision)
    d.query("open", d.revision, name=path.name)
    assert d.query("clip", clip=created) == notes
    d.query("select", clip=created, notes=[notes["notes"][1]["id"]])
    d.key("Up")
    d.wait(lambda s: s["undo"]["label"].startswith("Transpose"))
    assert d.query("clip", clip=created)["notes"][1]["pitch"] == 61
    d.key("ctrl+z")
    d.wait(lambda s: not s["dirty"])
    assert d.query("clip", clip=created) == notes
    d.query("select", clip=clip)
    d.key("ctrl+m")
    d.click(555, 509)
    d.click(806, 509)
    d.wait(lambda s: s["variation"] is not None)
    snapped = d.query("variation")
    assert snapped["analysis"]["snap"]
    assert snapped["analysis"]["pitches"] == analysis["pitches"]
    d.click(1205, 85)
    d.wait(lambda s: not s["variation"])
    assert d.query("clip", clip=created) == notes
    print("Pocket Finch (synthesized, not a human accuracy test):", analysis["pitches"],
          "tentative", analysis["uncertain"], "clarity", round(analysis["confidence"], 3),
          "A/B RMS dBFS", [r["rms_dbfs"] for r in levels])
    print("Melody: click 540×420, review, hear, A/B, Keep, single Undo, Redo, reopen, edit a note, Light snap and Discard: OK")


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
    config = json.loads(copied(d, 433, 538))["mcpServers"]["cadence"]
    raw = copied(d, 580, 538)
    assert len(raw.splitlines()) == 1
    opencode = json.loads(raw)
    studio = opencode["mcp"]["servers"]["studio"]
    command = copied(d, 726, 538)
    inspect = copied(d, 858, 538)
    exe = Path(d.exe)
    launcher = exe.parents[2] / "cadence" if exe.parent.parent.name == "target" else exe
    private = d.env["CADENCE_SOCKET"]
    assert config == {"command": str(launcher), "args": ["mcp"], "env": {"CADENCE_SOCKET": private}}
    assert studio == {"type": "local", "command": [str(launcher), "mcp"], "environment": config["env"]}
    skill = launcher.parent / "skills" / "cadence"
    if (skill / "SKILL.md").is_file():
        assert opencode["skills"] == {"paths": [str(skill)]}
    else:
        assert "skills" not in opencode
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
        if use_config == "opencode":
            out = invoke(studio["command"], wire, studio["environment"])
        elif use_config:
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
    for config_launch in [False, True, "opencode"]:
        inspected = mcp("inspect", use_config=config_launch)
        assert inspected["revision"] == rev and inspected["data"]["selection"] == current["data"]["selection"]
    print("Copied command, MCP, OpenCode and Inspect reached the private selection from a clean system PATH and HOME")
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


def recovery(d):
    d.launch("--blank")
    home = Path(d.env["CADENCE_HOME"])
    primary = home / "Last session.cadence"
    secondary = home / "Last session 2.cadence"
    read = lambda path: json.loads(path.read_bytes())
    d.query("edit", d.revision, edits=[dict(op="rename", name="Window seat"), dict(op="tempo", bpm=125)])
    shared = Path(d.query("save", name="Shared")["path"])
    d.wait(lambda _: primary.is_file() and read(primary)["bpm"] == 125)
    socket = home.parent / "second.sock"
    env = dict(d.env, CADENCE_SOCKET=str(socket))
    other = sp.Popen([d.exe, "--serve", "--silent", "--blank"], env=env)

    def query(op, rev=None, **arg):
        packet = dict(command=dict(op=op, **arg), if_revision=rev)
        result = json.loads(sp.check_output([d.exe, "ctl", json.dumps(packet)], env=env, timeout=5))
        assert result["ok"]
        return result

    try:
        d.wait(lambda _: socket.is_socket())
        current = query("status")
        later = query("edit", current["revision"], edits=[
            dict(op="rename", name="Last train"), dict(op="tempo", bpm=154)])
        query("save", later["revision"], name="Shared", overwrite=True)
        d.wait(lambda _: secondary.is_file() and read(secondary)["bpm"] == 154)
        assert read(primary)["bpm"] == 125 and read(shared)["bpm"] == 154
        d.query("edit", d.revision, edits=[dict(op="tempo", bpm=128)])
        d.key("ctrl+s")
        d.shot("stale-save")
        d.wait(lambda state: state["dirty"] and read(primary)["bpm"] == 128)
        assert read(shared)["bpm"] == 154
    finally:
        other.terminate()
        other.wait(timeout=5)
    slots = d.query("files")["recovery_slots"]
    assert [(s["slot"], s["name"]) for s in slots] == [(1, "Window seat"), (2, "Last train")]
    d.key("ctrl+o")
    d.shot("recovery")
    d.click(508, 620)
    d.click(704, 435)
    d.wait(lambda state: state["bpm"] == 154 and state["name"] == "Last train")
    d.key("ctrl+z")
    d.wait(lambda state: state["bpm"] == 128 and state["name"] == "Window seat")
    d.key("ctrl+shift+z")
    d.wait(lambda state: state["bpm"] == 154)
    d.query("edit", d.revision, edits=[dict(op="tempo", bpm=139)])
    second = Path(d.query("save", name="Return")["path"])
    d.query("open", d.revision, name="Shared")
    d.key("ctrl+z")
    d.wait(lambda state: state["dirty"] and state["bpm"] == 139)
    d.key("ctrl+s")
    d.shot("save-after-undo")
    assert read(shared)["bpm"] == 154 and read(second)["bpm"] == 139
    print("Distinct concurrent autosaves; stale Ctrl S blocked; recovery after exit; Undo/Redo across same-title files: OK")


def main():
    parser = argparse.ArgumentParser(description="Private, silent X11 musician journeys")
    parser.add_argument("binary", type=Path, nargs="?", default=Path("target/debug/cadence"))
    parser.add_argument("--output", type=Path, default=Path("target/journeys"))
    cases = [capture, region, chords, form, first_keys, held_controls, keys, edit, clipboard,
             bank, console, melody, agent, dialog_guard, recovery]
    parser.add_argument("--case", choices=[f.__name__ for f in cases])
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    print("Private Xvfb, --silent, isolated data and control socket. Synthetic fixtures only, no physical inputs.")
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
