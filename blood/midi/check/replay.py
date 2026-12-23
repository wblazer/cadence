"""Private Linux VM replay. Requires the synthetic ALSA fixture, never hardware."""
import array
import json
import math
import os
from pathlib import Path
import runpy
import shutil
import sys
import tempfile
import time


def monitor(stream, emit):
    def sample(*data):
        emit(*data)
        time.sleep(0.34)
        with stream.open("rb") as f:
            f.seek(-8 * 8192, os.SEEK_END)
            return array.array("f", f.read())[::2]

    def pitch(block):
        def power(hz):
            c = 2 * math.cos(2 * math.pi * hz / 48000)
            a = b = 0.0
            for v in block:
                a, b = v + c * a - b, a
            return a*a + b*b - c*a*b
        return max(range(400, 520), key=power)

    def rms(block):
        return math.sqrt(sum(x*x for x in block) / len(block))

    base = sample(0x92, 69, 112)
    bent = sample(0xE2, 0, 96)
    quiet = sample(0xB2, 11, 0)
    reset = sample(0xB2, 121, 0)
    emit(0x82, 69, 0)
    frequencies = list(map(pitch, [base, bent, reset]))
    levels = list(map(rms, [base, bent, quiet, reset]))
    print("live 48 kHz PCM, A4 / +4096 / reset Hz:", frequencies, "RMS with CC11=0 before reset:", levels)
    assert all(abs(a - b) < 5 for a, b in zip(frequencies, [440, 466, 440]))
    assert levels[0] > 0.001 and levels[2] < levels[3] * 0.4


def verify(desk, root, silent):
    calls = root / "calls"
    packets = root / "packets"
    state = root / "state"
    fifo = root / "midi"
    saved = root / "Session.cadence"

    def dev(op, ok=True, **args):
        return desk.send("device", do=op, ok=ok, **args)

    def status():
        return desk.send("command", command={"op": "status"})["data"]["transport"]["midi"]

    def wait(check):
        start = time.monotonic()
        while True:
            m = status()
            if check(m):
                return m
            if time.monotonic() - start > 3:
                raise AssertionError(m)
            time.sleep(0.02)

    def snapshot():
        desk.send("save")
        return json.loads(saved.read_text())

    def tone():
        return desk.send("command", command={"op": "track", "track": 1})["data"]["patch"]["tone"]

    def emit(*data):
        fd = os.open(fifo, os.O_WRONLY | os.O_NONBLOCK)
        try:
            assert os.write(fd, bytes(data)) == len(data)
        finally:
            os.close(fd)
        time.sleep(0.055)

    desk.wait(lambda m: m["kind"] == "pulse")
    desk.send("save_as", path=str(saved))
    dev("midi_panel", open=True)
    panel = desk.wait(lambda m: m["kind"] == "devices" and m["midi_panel"])
    assert not panel["midi_inputs"] and not panel["midi_outputs"] and not calls.read_text()
    dev("midi_input", port=0, generation=1, ok=False)
    dev("midi_output", port=0, generation=1, ok=False)
    dev("midi_thru", enabled=True, generation=1, ok=False)
    dev("learn", track=1, param="tone", generation=1, ok=False)
    dev("midi_channel", channel=0, ok=False)
    dev("midi_channel", channel=17, ok=False)
    assert not calls.read_text()
    if silent:
        for output in [False, True]:
            dev("midi_scan", output=output, ok=False)
        dev("midi_input", port=0, ok=False)
        dev("midi_output", port=0, ok=False)
        dev("midi_thru", enabled=True, ok=False)
        desk.send("edit", edits=[dict(op="midi_learn", track=1, param="tone", channel=5, cc=21)])
        assert len(status()["setup"]["mappings"]) == 1
        desk.send("edit", edits=[dict(op="midi_learn", channel=5, cc=21)])
        assert status()["setup"]["mappings"] == []
        desk.send("undo")
        assert len(status()["setup"]["mappings"]) == 1 and not calls.read_text()
        print("silent mode: manual Learn/Forget/Undo; zero sequencer calls")
        return
    print("opening panel, stale attach, bad channel: zero sequencer calls")
    state.write_text("X")
    dev("midi_scan", output=False, ok=False)
    assert status()["error"]
    state.write_text("0")
    dev("midi_scan", output=False)
    assert not status()["input"] and not status()["error"]
    state.write_text("1")
    dev("midi_scan", output=False)
    dev("midi_scan", output=True)
    assert "subscribe" not in calls.read_text() and "output" not in calls.read_text()
    state.write_text("R")
    dev("midi_input", port=0, ok=False)
    dev("midi_output", port=0, track=1, ok=False)
    state.write_text("2")
    dev("midi_scan", output=False)
    dev("midi_input", port=0, ok=False)
    dev("midi_input", port=1)
    assert "Fennel" in status()["input"]
    print("scan/access failure, empty list, endpoint rename/reorder, denied port, explicit connection passed")
    desk.send("edit", edits=[dict(op="midi_route")])
    emit(0x91, 60, 112, 0x92, 60, 83, 0xB1, 64, 127, 0x81, 60, 0)
    assert len(status()["keys"]) == 1 and not status()["keys"][0]["sustained"]
    emit(0x92, 60, 0)
    assert status()["keys"][0]["sustained"]
    desk.send("select", track=3, clip=4)
    emit(0x93, 62, 77)
    assert [k["track"] for k in status()["keys"]] == [1, 3]
    desk.send("edit", edits=[dict(op="midi_route", channel=3, track=1)])
    assert not status()["record_clip"]
    desk.send("record", enabled=True, ok=False)
    emit(0xB1, 64, 0, 0xB3, 123, 0)
    assert not status()["keys"] and not status()["sustain_channels"]
    print("Omni duplicate pitch, pedal, Follow, track-only pin, filtered releases passed")
    desk.send("edit", edits=[dict(op="midi_route", channel=3, track=1, clip=2)])
    desk.send("select", track=3, clip=4)
    assert status()["monitor_track"] == 1 and status()["record_clip"] == 2
    monitor(root / "stream.raw", emit)
    emit(0x91, 55, 104)
    assert not status()["keys"] and "Filtered" in status()["activity"]
    emit(0x92, 60, 98, 0xB2, 64, 127, 0x82, 60, 0, 0x92, 64, 91, 0x92, 67, 88)
    m = status()
    assert m["sustain_channels"] == [3] and len(m["keys"]) == 3
    assert [k["pitch"] for k in m["keys"] if k["sustained"]] == [60]
    print("pinned track 1 while selecting 3; channel filter, held keys and sustain:", m["keys"])
    emit(0xB2, 64, 0)
    assert len(status()["keys"]) == 2
    desk.send("command", command={"op": "panic"})
    assert not status()["keys"] and not status()["sustain_channels"]
    prev = tone()
    dev("learn", track=1, param="tone")
    dev("midi_panel", open=False)
    assert status()["learn"] is None
    dev("learn", track=1, param="tone", ok=False)
    dev("midi_panel", open=True)
    dev("learn", track=1, param="tone")
    assert status()["learn"] == [1, "tone"]
    emit(0xB4, 21, 0)
    link = dict(channel=5, cc=21, track=1, param="tone")
    assert status()["setup"]["mappings"] == [link] and tone() == prev
    emit(0xB4, 21, 3)
    assert "Pick up" in status()["activity"] and tone() == prev
    print("learned outside filter with no jump:", status()["activity"])
    dev("midi_panel", open=False)
    emit(0x92, 69, 112)
    time.sleep(0.2)
    emit(0xB4, 21, 120)
    assert abs(tone() - 120 / 127) < 1e-5
    emit(0xB4, 21, 107)
    assert abs(tone() - 107 / 127) < 1e-5
    time.sleep(0.38)
    with (root / "stream.raw").open("rb") as stream:
        stream.seek(-8 * 8192, os.SEEK_END)
        audio = array.array("f", stream.read())
    held = math.sqrt(sum(v*v for v in audio) / len(audio))
    print("live held note after learned control sweep RMS:", held)
    assert held > 0.01
    emit(0x82, 69, 0)
    desk.send("undo")
    assert tone() == prev and status()["setup"]["mappings"] == [link]
    emit(0xB4, 21, 47)
    emit(0xB4, 21, 91)
    assert abs(tone() - 91 / 127) < 1e-5
    snapshot()
    emit(0xB4, 21, 97)
    assert abs(tone() - 97 / 127) < 1e-5
    desk.send("undo")
    assert abs(tone() - 91 / 127) < 1e-5
    print("live pickup, single Undo per sweep, save boundary split passed")
    desk.send("edit", edits=[dict(op="automate", track=1, param="tone", points=[dict(beat=0, value=0.6)])])
    emit(0xB4, 21, 91, 0xB4, 21, 37)
    assert abs(tone() - 91 / 127) < 1e-5 and "Automation" in status()["activity"]
    desk.send("undo")
    desk.send("edit", edits=[dict(op="midi_learn", track=1, param="pan", channel=3, cc=1)])
    emit(0xB2, 1, 64, 0xB2, 1, 25)
    assert not status()["expression"]
    assert abs(snapshot()["tracks"][0]["pan"] - (50 / 127 - 1)) < 1e-5
    desk.send("undo")
    desk.send("undo")
    assert status()["setup"]["mappings"] == [link]
    print("closing panel disarms Learn; automation and learned CC precedence passed")
    dev("midi_channel", channel=6)
    dev("midi_output", track=1, port=0)
    dev("midi_channel", channel=7, ok=False)
    assert status()["output"]["track"] == 1
    emit(0x92, 77, 81, 0x82, 77, 0)
    assert "on 6 77" not in packets.read_text()
    dev("midi_thru", enabled=True)
    desk.send("audition", track=3, pitch=81, velocity=0.5)
    desk.send("audition", track=3, pitch=81, velocity=0)
    desk.send("audition", track=1, pitch=82, velocity=0.5)
    desk.send("audition", track=1, pitch=82, velocity=0)
    assert "on 6 81" not in packets.read_text() and "on 6 82 64" in packets.read_text()
    emit(0xE2, 0, 32, 0xB2, 1, 44, 0xD2, 90, 0)
    assert all(s in packets.read_text() for s in ["bend 6 -4096", "cc 6 1 44", "pressure 6 90"])
    emit(0x92, 77, 81, 0xB2, 64, 127, 0x82, 77, 0)
    assert "on 6 77 81" in packets.read_text()
    desk.send("command", command={"op": "panic"})
    assert not status()["keys"] and not status()["sustain_channels"]
    assert all(t in packets.read_text() for t in ["off 6 77", "cc 6 64 0", "cc 6 123 0", "cc 6 120 0"])
    print("explicit channel-6 output, thru off/on, Panic transmitted pedal up, notes off and sound off")
    dev("midi_thru", enabled=False)
    before = snapshot()
    desk.send("record", enabled=True)
    time.sleep(0.12)
    emit(0x92, 79, 112, 0xB2, 64, 127, 0x82, 79, 0, 0xE2, 0, 79)
    emit(0xB2, 1, 88)
    emit(0xB2, 11, 93)
    emit(0xB2, 74, 100)
    emit(0xD2, 88, 0)
    emit(0xB2, 64, 0, 0xE2, 0, 64)
    desk.send("record", enabled=False)
    desk.send("stop")
    after = snapshot()
    clip = after["tracks"][0]["clips"][0]
    old = before["tracks"][0]["clips"][0]
    assert len(clip["notes"]) == len(old["notes"]) + 1
    added = [n for n in clip["notes"] if n["id"] not in {k["id"] for k in old["notes"]}]
    assert len(added) == 1 and added[0]["pitch"] == 79 and added[0]["length"] > 0.15, added
    assert clip["performance"][-1]["state"] == dict(bend=0, modulation=88, expression=93, brightness=100, pressure=88)
    assert clip["performance"][0]["state"]["bend"] == 1920
    assert len(clip["performance"]) == 6
    assert after["tracks"][1] == before["tracks"][1]
    assert after["midi"] == dict(channel=3, track=1, clip=2, mappings=[link])
    desk.send("undo")
    assert snapshot() == before
    desk.send("redo")
    assert snapshot() == after
    print("pinned clip 2, six expression snapshots, sustain length, exact project Undo/Redo:", added[0])
    start = len(packets.read_text())
    desk.send("play")
    time.sleep(0.85)
    desk.send("pause")
    play = packets.read_text()[start:]
    for item in ["on 6 79 112", "off 6 79", "bend 6 1920", "pressure 6 88", "cc 6 1 88", "cc 6 11 93", "cc 6 74 100"]:
        assert item in play, (item, play)
    print("recorded playback packets:\n" + play.rstrip())
    desk.send("stop")
    desk.send("play")
    time.sleep(0.05)
    prior = len(packets.read_text())
    desk.send("seek", beat=6.6)
    time.sleep(0.11)
    desk.send("stop")
    chase = packets.read_text()[prior:]
    assert "on 6 69" in chase and "on 6 67" not in chase and "on 6 76" not in chase, chase
    for edit in [dict(op="track", track=1, muted=True), dict(op="track", track=3, solo=True),
                 dict(op="clip", clip=2, muted=True)]:
        desk.send("edit", edits=[edit])
        prior = len(packets.read_text())
        desk.send("play")
        time.sleep(0.32)
        desk.send("stop")
        assert "on 6 " not in packets.read_text()[prior:]
        desk.send("undo")
    print("forward seek chases without burst; track mute, other solo and clip mute suppress output")
    desk.send("record", enabled=True)
    emit(0xE2, 1, 65)
    emit(0xB2, 11, 55)
    desk.send("record", enabled=False)
    desk.send("stop")
    expression_only = snapshot()["tracks"][0]["clips"][0]
    assert expression_only["notes"] == clip["notes"] and len(expression_only["performance"]) == 2
    desk.send("undo")
    assert snapshot() == after
    desk.send("record", enabled=True)
    emit(0x92, 84, 95)
    emit(0x82, 84, 0)
    desk.send("record", enabled=False)
    desk.send("stop")
    note_only = snapshot()["tracks"][0]["clips"][0]
    assert note_only["performance"] == clip["performance"] and len(note_only["notes"]) == len(clip["notes"]) + 1
    desk.send("undo")
    assert snapshot() == after
    print("expression-only pass replaces gestures, note-only pass preserves gestures; exact Undo")
    emit(0x92, 67, 81)
    state.write_text("0")
    wait(lambda m: not m["input"] and not m["output"]["port"] and not m["keys"])
    state.write_text("1")
    dev("midi_input", port=1)
    dev("midi_output", port=0, track=1)
    desk.send("open", path=str(saved))
    m = status()
    assert not m["input"] and not m["output"]["port"] and not m["output"]["live"]
    assert m["setup"] == after["midi"]
    print("unplug cleared both links and keys; reopen retained setup only")


def main(exe, source, fixture):
    os.umask(0o077)
    if Path("/dev/snd").exists() or not Path(fixture).is_file():
        raise SystemExit("Use a disposable Linux VM with no sound devices and an isolated fixture")
    feed = runpy.run_path(str(Path(__file__).parents[2] / "studio/check/control.py"))["Feed"]
    for silent in [True, False]:
        with tempfile.TemporaryDirectory() as private:
            root = Path(private)
            path = root / "Tide Wheel.cadence"
            shutil.copyfile(source, path)
            for key in ["state", "calls", "packets"]:
                (root / key).touch()
            os.mkfifo(root / "midi")
            os.environ.update(LD_PRELOAD=str(Path(fixture).resolve()), FIXTURE_STATE=str(root / "state"),
                              FIXTURE_CALLS=str(root / "calls"), FIXTURE_OUT=str(root / "packets"),
                              FIXTURE_MIDI=str(root / "midi"))
            program = Path(exe).resolve()
            if silent:
                program = root / "silent"
                program.write_text('#!/bin/sh\nexport CADENCE_BLOOD_SILENT=1\nexec "$STUDIO" "$@"\n')
                program.chmod(0o700)
                os.environ["STUDIO"] = str(Path(exe).resolve())
            desk = feed(program, root, path)
            try:
                verify(desk, root, silent)
            finally:
                desk.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
