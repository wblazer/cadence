#!/usr/bin/env python3
"""Round trips through an integrated native studio, private ALSA file devices only."""

import base64
import binascii
import json
import math
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import time
import wave


ROOT = Path(__file__).absolute().parents[2]
FIXTURES = ROOT / "crates/studio/tests/fixtures"
sys.path.insert(0, str(ROOT / "blood/studio/check"))
from control import Feed


class Studio(Feed):
    def __init__(self, exe, root):
        self.root = root
        self.channel, child = socket.socketpair()
        self.channel.settimeout(20)
        self.feed = self.channel.makefile("rb")
        config = root / "alsa.conf"
        (root / "input.raw").write_bytes(struct.pack("<ff", .25, -.75) * 96000)
        config.write_text('pcm.!default { type file slave.pcm { type null } '
                          f'file "/dev/null" infile "{root}/input.raw" format "raw" }}\n')
        self.env = {**os.environ, "HOME": str(root), "CADENCE_HOME": str(root / "library"),
                    "CADENCE_SOCKET": str(root / "studio.sock"), "XDG_RUNTIME_DIR": str(root),
                    "CADENCE_BLOOD_SILENT": "0", "CADENCE_BLOOD_PROJECT": "",
                    "ALSA_CONFIG_PATH": str(config)}
        self.process = subprocess.Popen([exe, "--blood", "--blank"], cwd=root, stdin=child,
                                        stdout=child, env=self.env)
        child.close()
        self.id = self.generation = 0
        self.snapshot = None
        self.wait(lambda m: m["kind"] == "pulse")
        self.imports = root / "library/imports"
        self.media = root / "library/media"

    def command(self, op, ok=True, **fields):
        return self.send("command", command=dict(op=op, **fields), ok=ok).get("data")

    def saved(self):
        path = self.root / f"test-{self.id}.cadence"
        self.send("save_as", path=str(path))
        return path, json.loads(path.read_bytes())

    def agent(self, op, ok=True, **fields):
        request = {"command": dict(op=op, **fields), "if_revision": self.generation}
        with socket.socket(socket.AF_UNIX) as stream:
            stream.settimeout(10)
            stream.connect(self.env["CADENCE_SOCKET"])
            stream.sendall(json.dumps(request).encode() + b"\n")
            packet = json.loads(stream.makefile("rb").readline())
        reply = packet.get("Ok", {})
        assert bool(reply.get("ok")) == ok, packet
        if ok:
            self.generation = reply["revision"]
            return reply["data"]


def mono(path, seconds, rate=8000, channels=1):
    frames = int(seconds * rate)
    block = [round(math.sin(math.tau * 220 * i / rate) * 12000) for i in range(rate)]
    data = (block * math.ceil(seconds))[:frames]
    with wave.open(str(path), "wb") as out:
        out.setparams((channels, 2, rate, 0, "NONE", ""))
        out.writeframes(b"".join(struct.pack("<h", v) * channels for v in data))
    return b"".join(struct.pack("<ff", v / 32768, v / 32768) for v in data)


def smf(*tracks, tpq=480):
    return (b"MThd" + struct.pack(">IHHH", 6, int(len(tracks) > 1), len(tracks), tpq)
            + b"".join(b"MTrk" + struct.pack(">I", len(t)) + t for t in tracks))


def vlq(n):
    out = [n % 128]
    while n >= 128:
        n //= 128
        out.insert(0, 128 + n % 128)
    return bytes(out)


def native_map(s):
    clock = {"tempos":[{"beat":2,"bpm":90,"ramp":True}],
             "meters":[{"beat":0,"numerator":7,"denominator":8}]}
    tag = b"}CadenceTime:1:" + json.dumps([120,clock]).encode()
    data = b"\0\xff\x7f" + vlq(len(tag)) + tag + bytes.fromhex("00 ff5804 07030c08 00 ff5103 07a120")
    step = int(960 * math.sqrt(.0008 / (60*15/90**2)))
    last = 0
    tick = 1
    written = 500000/960
    while tick < 1920:
        end = min(1920, tick+step)
        seconds = -4*math.log1p(-end/(960*8))
        micros = round((seconds*1e6-written)*960/(end-tick))
        data += vlq(tick-last) + b"\xff\x51\x03" + micros.to_bytes(3,"big")
        written += micros*(end-tick)/960
        last, tick = tick, end
    data += vlq(tick-last) + bytes.fromhex("ff5103 0a2c2b 00 ff2f00")
    notes = bytes.fromhex("00 903c40 8740 803c00 00 ff2f00")
    path = s.imports / "timing.midi"
    path.write_bytes(smf(data,notes,tpq=960))
    s.agent("import", name=path.name)
    doc = s.saved()[1]
    assert doc["bpm"] == 120 and doc["conductor"] == clock, doc["conductor"]["tempos"][:3]
    s.send("undo")
    path.write_bytes(smf(data.replace(bytes.fromhex("07a120"),bytes.fromhex("0927c0"),1),notes,tpq=960))
    s.agent("import", name=path.name)
    doc = s.saved()[1]
    assert doc["bpm"] == 100 and len(doc["conductor"]["tempos"]) > 10
    s.send("undo")
    print("SMF 960 PPQN: restored tagged 7/8 linear ramp; changed standard tempo wins over stale tag")


def midi(s):
    path = s.root / "controls.mid"
    clock = bytes.fromhex("00 ff5103 07a120 00 ff5804 03021808 8360 ff5103 0f4240 00 ff2f00")
    notes = bytes.fromhex("00 c021 00 903c64 78 407f 78 b0407f 00 e00500 00 803c00 "
                          "8170 4000 8360 b04000 00 99247f 78 2400 00 ff2f00")
    for bad in (smf(notes)[:-1], smf(notes, tpq=0x8000), smf(bytes.fromhex("8080808000")),
                smf(bytes.fromhex("00 909080")), smf(b"\x00\xff\x2f\x00")):
        path.write_bytes(bad)
        s.send("import", path=str(path), ok=False)
    path.write_bytes(smf(clock, notes))
    s.send("import", path=str(path))
    _, project = s.saved()
    assert project["bpm"] == 120 and project["conductor"] == {
        "tempos": [{"beat": 1, "bpm": 60, "ramp": False}],
        "meters": [{"beat": 0, "numerator": 3, "denominator": 4}]}
    bass, kit = project["tracks"][-2:]
    assert [row["patch"]["instrument"] for row in (bass, kit)] == ["bass", "kit"]
    clip = bass["clips"][0]
    assert clip["length"] == 3 and clip["performance"][0]["state"]["bend"] == -8187
    assert [(n["pitch"], n["start"], n["length"]) for n in clip["notes"]] == [(60, 0, 2), (64, .25, 1.75)]
    assert kit["clips"][0]["notes"][0]["start"] == 2
    mono(s.root / "one.wav", 1)
    s.send("import", path=str(s.root / "one.wav"), beat=.5, track=bass["id"])
    _, project = s.saved()
    assert project["tracks"][-2]["clips"][-1]["length"] == 1.25
    assert project["tracks"][-2]["patch"] == bass["patch"]
    s.send("undo")
    s.send("undo")
    path.write_bytes(smf(notes))
    s.send("import", path=str(path), beat=7)
    _, project = s.saved()
    assert project["tracks"][-1]["clips"][0]["start"] == 7 and project["bpm"] == 112
    s.send("undo")
    print("SMF 0/1: 480 PPQN, 3/4, 120→60, running status, program/drums, sustain, signed bend, offset; 1s from beat .5 = 1.25 beats")


def codecs(s):
    for ext in ["flac", "aiff", "ogg", "mp3"]:
        source = FIXTURES / f"chime.{ext}"
        path = s.imports / f"Room.{ext.upper()}"
        raw = source.read_bytes()
        for damaged in (raw[:-150], raw[:len(raw)//2], b"not audio"):
            path.write_bytes(damaged)
            s.send("import", path=str(path), ok=False)
        path.write_bytes(raw)
        s.send("import", path=str(path), beat=2)
        _, doc = s.saved()
        source = doc["media"][-1]
        pcm = base64.b64decode(source["sample"]["pcm_f32le"], validate=True)
        assert source["sample"]["sample_rate"] == 48000 and len(pcm) == 6007 * 8
        clip = doc["tracks"][-1]["clips"][0]
        assert clip["audio"]["source"] == source["id"]
        assert abs(clip["length"] * 60 / doc["bpm"] - 6007/48000) < 1e-10
        delta = sum(abs(l - .3 * math.sin(math.tau * 440 * i/48000)) +
                    abs(r - .2 * math.cos(math.tau * 660 * i/48000))
                    for i, (l, r) in enumerate(struct.iter_unpack("<ff", pcm))) / 6007
        assert delta < (.0001 if ext in ("flac", "aiff") else .05)
        print(f"{ext}: stereo 6007 frames at 48000 Hz; L+R mean absolute error {delta:.8g}, three malformed variants rejected")
        s.send("undo")
    before = s.generation
    receipt = s.agent("import", name="Room.FLAC", alongside=["Room.AIFF", "Room.MP3"], beat=2)
    assert len(receipt["created"]["clips"]) == 3 and s.generation == before+1
    assert receipt["selection"]["clip"] == receipt["created"]["clips"][0]
    _, song = s.saved()
    assert len(song["tracks"]) == 4
    s.send("undo")
    _, song = s.saved()
    assert len(song["tracks"]) == 1
    s.agent("import", name="Room.FLAC", sampler=True)
    _, song = s.saved()
    t = song["tracks"][-1]
    assert t["patch"]["instrument"] == "sampler" and "audio" not in t["clips"][0]
    assert len(base64.b64decode(t["patch"]["sample"]["pcm_f32le"])) == 6007 * 8
    s.send("edit", edits=[{"op":"add_notes", "clip":t["clips"][0]["id"],
                          "notes":[{"start":0, "pitch":60, "length":1}]}])
    s.send("play")
    peak = s.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["left"] > .001)
    s.send("stop")
    print("Stack: one history revision; managed sampler: live PCM peak", peak["left"])
    s.send("undo")
    s.send("undo")
    first = s.agent("import",name="Room.AIFF",beat=4)
    track = first["created"]["tracks"][0]
    s.send("edit",edits=[{"op":"add_clip","track":track,"name":"Keys","start":0,"length":1,
                           "notes":[{"start":0,"pitch":60,"length":1}]}])
    _, before = s.saved()
    old = before["tracks"][-1]["clips"][1]["audio"]["source"]
    s.agent("import",name="Room.FLAC",track=track,beat=2)
    _, after = s.saved()
    t = after["tracks"][-1]
    assert t["sample_source"] == old != t["clips"][1]["audio"]["source"]
    assert t["patch"] == before["tracks"][-1]["patch"]
    s.send("undo")
    assert s.saved()[1] == before
    s.send("undo")
    s.send("undo")
    print("An earlier region leaves the original sampler key source intact behind a leading note clip")


def precision(s):
    path = s.imports / "precision.wav"
    def riff(kind, bits, body):
        width = bits//8 * 2
        return (b"RIFF" + struct.pack("<I",36+len(body)) + b"WAVEfmt " +
                struct.pack("<IHHIIHH",16,kind,2,48000,48000*width,width,bits) +
                b"data" + struct.pack("<I",len(body)) + body)
    for width in (1,2,3,4):
        scale = 1 << (width*8-1)
        values = [-scale, scale-1, 1, -1, 0, scale//4] * 128
        body = b"".join((x+128 if width == 1 else x).to_bytes(width,"little",signed=width>1) for x in values)
        path.write_bytes(riff(1,width*8,body))
        s.agent("import",name=path.name)
        doc = s.saved()[1]
        raw = base64.b64decode(doc["media"][-1]["sample"]["pcm_f32le"])
        assert raw == b"".join(struct.pack("<f",x/scale) for x in values)
        s.send("undo")
    raw = struct.pack("<ffff", .123456, -.98765, -1.25, 1.125) * 256
    path.write_bytes(riff(3,32,raw))
    s.agent("import",name=path.name)
    assert base64.b64decode(s.saved()[1]["media"][-1]["sample"]["pcm_f32le"]) == raw
    s.send("undo")
    for bad in (4.01, math.nan, math.inf):
        path.write_bytes(riff(3,32,raw+struct.pack("<ff",bad,0)))
        s.agent("import",name=path.name,ok=False)
    path.write_bytes(riff(3,32,raw)[:-8])
    s.send("import",path=str(path),ok=False)
    print("PCM WAV 8/16/24/32-bit and float32 bit-exact stereo; NaN, infinity, excess headroom and short file rejected")


def disk(s):
    path = s.imports / "long.wave"
    pcm = mono(path, 31.01)
    cache = set(s.media.iterdir())
    revision = s.generation
    for name in ("../long.wave", ".hidden.wav", str(path), "x:y.wav", "x\\y.wav", "a\nb.wav"):
        s.agent("import", name=name, ok=False)
        s.command("import", name=name, ok=False)
    outside = s.root / "source.wav"
    mono(outside, .1)
    (s.imports / "link.wav").symlink_to(outside)
    os.link(outside, s.imports / "hard.wav")
    os.mkfifo(s.imports / "pipe.wav")
    mono(s.imports / "six.wav", .1, channels=6)
    for name in ("link.wav", "hard.wav", "pipe.wav", "six.wav"):
        s.agent("import", name=name, ok=False)
    s.agent("import", name=path.name, alongside=["../bad.wav"], ok=False)
    s.agent("import", name=path.name, alongside=["missing.wav"], ok=False)
    s.command("import", name=path.name, track=99999, ok=False)
    s.command("import", name=path.name, beat=16383.9, ok=False)
    assert set(s.media.iterdir()) == cache and revision == s.generation
    s.send("import", path=str(path))
    saved, doc = s.saved()
    disk = doc["media"][0]["sample"]["disk"]
    collected = Path(str(saved) + ".media") / (disk["id"] + ".wav")
    cached = s.media / collected.name
    assert collected.read_bytes() == cached.read_bytes() and cached.read_bytes()[44:] == pcm
    assert binascii.crc32(pcm) == disk["crc32"] and disk["frames"] * 8 == len(pcm)
    def peaks():
        m = s.send("wave", source=doc["media"][0]["id"], bins=64)["data"]
        assert min(m["peaks"]) > .36 and abs(m["seconds"] - 31.01) < 1e-6
    peaks()
    s.send("undo")
    s.send("redo")
    peaks()
    s.send("new")
    cached.unlink()
    s.send("open", path=str(saved))
    peaks()
    reopened, after = s.saved()
    assert doc == after and Path(str(reopened)+".media", collected.name).read_bytes() == collected.read_bytes()
    s.send("new")
    print("Mono → stereo disk: exact", disk["frames"], "frames, CRC32", disk["crc32"], "wave/undo/redo/reopen from collected media; rejected unsafe files and rolled back failed stacks")


def microphone(s):
    s.send("seek", beat=3)
    s.wait(lambda m: m["kind"] == "pulse" and abs(m["beat"]-3) < .01)
    s.send("take", step="start")
    time.sleep(.18)
    s.send("take", step="stop")
    s.send("take", step="keep")
    _, project = s.saved()
    pcm = base64.b64decode(project["media"][0]["sample"]["pcm_f32le"])
    assert project["tracks"][-1]["clips"][0]["start"] == 3
    assert len(pcm) > 256 and struct.unpack("<ff",pcm[:8])[0] == .25
    captured = next((s.root/"library").rglob("take-*.wav"))
    s.send("undo")
    assert captured.exists()
    print("Kept virtual microphone:", len(pcm)//8, "frames at beat 3, source retained after undo")


def run(exe, tests):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as tmp:
        s = Studio(str(Path(exe).resolve()), Path(tmp))
        try:
            for test in tests:
                test(s)
        finally:
            s.close()


if __name__ == "__main__":
    run(sys.argv[1], [midi, native_map, codecs, precision, disk, microphone])
