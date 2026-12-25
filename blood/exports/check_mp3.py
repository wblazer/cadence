#!/usr/bin/env python3
"""Exercise the real studio, CLI and MCP with local factory mixes and a virtual device."""
from array import array
import hashlib
import json
import math
import os
from pathlib import Path
import resource
import shutil
import subprocess as sp
import sys
import tempfile

sys.dont_write_bytecode = True
BLOOD = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(BLOOD / "studio/check"))
from control import Feed


def mcp(exe, env, ok=True, **args):
    params = {"name": "cadence_export", "arguments": args,
              "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}
    call = dict(jsonrpc="2.0", id=1, method="tools/call", params=params)
    raw = sp.check_output([exe, "mcp"], env=env, input=json.dumps(call).encode()+b"\n", timeout=60)
    result = json.loads(raw)["result"]
    reply = json.loads(result["content"][0]["text"])
    assert result["isError"] != ok and reply["ok"] == ok, reply
    return reply


def decode(path):
    raw = sp.check_output(["ffmpeg", "-v", "error", "-xerror", "-i", path, "-f", "f32le", "-"])
    return array("f", raw)


def audit(path, plan):
    data = path.read_bytes()
    rate, frames = plan["sample_rate"], plan["frames"]
    assert plan["format"] == "mp3" and plan["bitrate_kbps"] == 320
    assert plan["duration_seconds"] == frames/rate
    info = json.loads(sp.check_output(["ffprobe", "-v", "error", "-show_streams", "-of", "json", path]))
    stream, = info["streams"]
    assert stream["codec_name"] == "mp3" and stream["channels"] == 2
    assert int(stream["sample_rate"]) == rate and int(stream["bit_rate"]) == 320000
    pos = count = 0
    while pos < len(data):
        header = data[pos:pos+4]
        assert header[:2] == b"\xff\xfb" and header[3] >> 6 != 3
        assert header[2] >> 4 == 14 and (header[2] >> 2) & 3 == int(rate == 48000)
        pos += 144*320000//rate + ((header[2] >> 1) & 1)
        count += 1
    assert pos == len(data) and data[36:40] == b"Info" and data[156:160] == b"LAME"
    assert int.from_bytes(data[44:48], "big") == count-1
    assert int.from_bytes(data[48:52], "big") == pos
    packed = int.from_bytes(data[177:180], "big")
    delay, pad = packed >> 12, packed & 4095
    assert (count-1)*1152 - delay - pad == frames
    audio = decode(path)
    assert len(audio) == frames*2 and all(map(math.isfinite, audio))
    print(path.name, rate, frames, "frames;", count, "CBR 320 packets; delay/pad", delay, pad,
          "sha256", hashlib.sha256(data).hexdigest())
    return audio


def compare(wav, audio, plan):
    ref = decode(wav)
    assert len(ref) == len(audio)
    power = sum(x*x for x in ref)
    error = sum((x-y)**2 for x, y in zip(ref, audio))
    gain = 10*math.log10(sum(y*y for y in audio)/power)
    snr = 10*math.log10(power/error)
    assert abs(gain) < .3 and snr > 18, (gain, snr)
    assert any(l != r for l, r in zip(audio[::2], audio[1::2]))
    if not plan["tail_frames"]:
        for edge in (slice(None, 4096), slice(-4096, None)):
            energy = sum(x*x for x in ref[edge])
            assert sum((x-y)**2 for x, y in zip(ref[edge], audio[edge])) < energy*.1
    print(f"  aligned vs WAV: {gain:+.3f} dB RMS change; signal/error {snr:.1f} dB")


def exercise(exe, root, desk, song, rate):
    desk.pulse()
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root),
               CADENCE_HOME=str(root/"library"), CADENCE_SOCKET=str(root/"studio.sock"))
    exports = root / "library/exports"
    clip = song["tracks"][0]["clips"][1]["id"]
    desk.command("select_clips", clips=[clip], anchor=clip)
    desk.command("edit", label="Leave headroom", edits=[dict(op="master", gain=.62)])
    revision = desk.generation
    base = dict(format="mp3", sample_rate=rate, range="selection")
    args = dict(**base, if_revision=revision, name="Clip")
    target = exports / "Clip.mp3"
    preview = mcp(exe, env, **args, preview=True)["data"]["bounce"]
    assert not target.exists() and preview["start_frame"] > 0 and preview["selection_clips"] == 1
    assert preview["tail"] == "exact" and not preview["tail_frames"]
    for change in (dict(sample_rate=96000), dict(sample_rate=32000, preview=True),
                   dict(name="../escape"),
                   dict(bitrate_kbps=128), dict(if_revision=revision-1), dict(max_zip_bytes=100)):
        mcp(exe, env, False, **dict(args, **change))
    assert mcp(exe, env, **args, preview=True, overwrite=True)["data"]["bounce"] == preview
    assert not target.exists()
    receipt = mcp(exe, env, **args)["data"]
    assert receipt["rendered_revision"] == revision and receipt["bounce"] == preview
    assert Path(receipt["path"]) == target and receipt["bytes"] == target.stat().st_size
    assert target.stat().st_mode & 0o777 == 0o600 and target.name in desk.command("files")["exports"]
    audio = audit(target, preview)
    before = target.read_bytes()
    mcp(exe, env, False, **args)
    assert before == target.read_bytes()
    wave = desk.command("export", name="Clip", format="wav", sample_rate=rate, range="selection")
    assert preview == dict(wave["bounce"], format="mp3", bitrate_kbps=320)
    compare(wave["path"], audio, preview)
    chosen = root / "chosen.mp3"
    chosen.symlink_to(target)
    desk.send("export", ok=False, path=str(chosen), overwrite=True, **base)
    assert chosen.is_symlink() and target.read_bytes() == before
    chosen.unlink()
    desk.send("export", ok=False, path=str(root/"wrong.flac"), **base)
    desk.send("export", path=str(chosen), sample_rate=rate, range="selection")
    assert chosen.read_bytes() == before
    command = [exe, "ctl", "export", "--if-revision", str(revision), "name=Clip", "format=mp3",
               f"sample_rate={rate}", "range=custom", "start=3.5", "end=9.125", "tail=release", "overwrite=true"]
    updated = json.loads(sp.check_output(command, env=env, timeout=60))["data"]
    plan = updated["bounce"]
    assert updated["rendered_revision"] == revision and plan["tail_frames"] > 0
    assert target.read_bytes() != before
    release = desk.command("export", name="Tail", format="wav", sample_rate=rate, range="custom",
                           start=3.5, end=9.125, tail="release")
    assert plan == dict(release["bounce"], format="mp3", bitrate_kbps=320)
    compare(release["path"], audit(target, plan), plan)
    tiny = desk.command("export", name="One", format="mp3", sample_rate=rate,
                        range="custom", start=0, end=song["bpm"]/(60*rate))
    assert len(audit(Path(tiny["path"]), tiny["bounce"])) == 2
    default = desk.command("export", format="mp3", preview=True)["bounce"]
    assert default["range"] == "song" and default["tail"] == "release" and default["sample_rate"] == 48000
    desk.send("device", do="release")
    assert desk.pulse()["output"] == "released"
    limit = resource.prlimit(desk.process.pid, resource.RLIMIT_FSIZE)
    resource.prlimit(desk.process.pid, resource.RLIMIT_FSIZE, (1024, limit[1]))
    try:
        rejected = desk.send("export", ok=False, path=str(chosen), overwrite=True, **base)
        assert "size limit" in rejected["text"]
    finally:
        resource.prlimit(desk.process.pid, resource.RLIMIT_FSIZE, limit)
    assert chosen.read_bytes() == before and not list(root.rglob(".cadence-*"))
    print("  MCP selection, window destination, CLI release, one frame, size limit and no-clobber: OK")


if __name__ == "__main__":
    os.umask(0o077)
    exe = str(Path(sys.argv[1]).resolve())
    for name, rate in [("switchyard", 44100), ("produced-downshift", 48000)]:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            project = root / "song.cadence"
            shutil.copyfile(BLOOD / f"catalog/assets/{name}.cadence", project)
            desk = Feed(exe, root, project)
            try:
                exercise(exe, root, desk, json.loads(project.read_text()), rate)
            finally:
                desk.close()
