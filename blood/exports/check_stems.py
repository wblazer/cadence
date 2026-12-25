#!/usr/bin/env python3
"""Stems: preview with overwrite, selected and routed tracks, compact encoding and Natural length."""
from array import array
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile
import zipfile

sys.dont_write_bytecode = True
from check_mp3 import BLOOD, Feed, mcp
from check_natural import cutoff

BUS, CHILDREN, PYLON = 5000, (102, 367), 1


def members(path):
    with zipfile.ZipFile(path) as z:
        assert z.testzip() is None
        return {name: z.read(name) for name in z.namelist()}


def pcm24(wave):
    data = wave[68:]
    return array("d", (int.from_bytes(data[i:i+3], "little", signed=True)/8388608 for i in range(0, len(data), 3)))


def check(exe, root, desk):
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root),
               CADENCE_HOME=str(root/"library"), CADENCE_SOCKET=str(root/"studio.sock"))
    exports = root/"library/exports"
    rev = desk.generation
    window = dict(range="custom", start=0, end=16, sample_rate=48000)
    stems = dict(format="stems", tail="release", if_revision=rev, **window)

    plain = mcp(exe, env, preview=True, name="Full", **stems)["data"]["bounce"]
    for fmt in ("stems", "wav", "flac", "mp3", "midi"):
        args = dict(stems, format=fmt, tail="exact" if fmt == "midi" else "release", name="Full")
        alone = mcp(exe, env, preview=True, **args)["data"]
        again = mcp(exe, env, preview=True, overwrite=True, **args)["data"]
        assert again == alone and again["preview"]
    assert not list(exports.glob("*")) if exports.exists() else True
    assert plain["stem_encoding"] == "float32" and plain["reference"] and plain["returns"]
    assert "tail \"release\"" in plain["duration_matches"]
    print("Preview ignores overwrite for every format and writes nothing: OK")

    for change, text in [(dict(tracks=[]), "at least one track"), (dict(tracks=[4242]), "No track 4242"),
                         (dict(tail="natural"), "natural_frames"), (dict(stem_encoding="int16"), "stem_encoding")]:
        reply = mcp(exe, env, False, preview=True, name="Bad", **dict(stems, **change))
        assert text in json.dumps(reply), reply
    for key, value in [("tracks", [PYLON]), ("stem_encoding", "pcm24"), ("reference", False), ("returns", False)]:
        reply = mcp(exe, env, False, preview=True, name="Bad", **dict(stems, format="wav", **{key: value}))
        assert "only with stems" in json.dumps(reply), reply
    schema = json.loads(sp.check_output([exe, "ctl", "describe", "export"], env=env))
    fields = schema["schema"]["properties"]
    assert fields["tracks"]["type"] == "array" and fields["stem_encoding"]["enum"] == ["float32", "pcm24"]
    assert fields["reference"]["type"] == fields["returns"]["type"] == "boolean"
    print("Stem-only fields, unknown IDs, empty selection and Natural guidance: OK")

    release = desk.command("export", name="Release", format="wav", tail="release", **window)
    natural = desk.command("export", name="Natural", format="wav", tail="natural", **window)
    full = Path(release["path"]).read_bytes()[44:]
    short = Path(natural["path"]).read_bytes()[44:]
    receipt = mcp(exe, env, name="Full", max_zip_bytes=plain["zip_upper_bytes"], **stems)["data"]
    assert receipt["bounce"] == plain
    files = members(receipt["path"])
    manifest = receipt["manifest"]
    assert manifest["stem_encoding"] == "float32" and "selection" not in manifest
    assert {t["reason"] for t in manifest["omitted"] if t["id"] in CHILDREN} == {"routed_to_bus"}
    assert files["Reference.wav"][68:] == full
    end, limited = cutoff(full, plain["end_frame"]-plain["start_frame"], 48000)
    assert manifest["natural_frames"] == natural["bounce"]["frames"] == end
    assert manifest["natural_tail_limit_reached"] == natural["bounce"]["tail_limit_reached"] == limited
    assert files["Reference.wav"][68:68+6*end] == short
    assert f"is {end} frames" in files["Import.txt"].decode()
    print("Default stems unchanged: routed children omitted, Reference = Release WAV;",
          "natural_frames", end, "= Natural WAV frames and PCM prefix: OK")

    picked = mcp(exe, env, name="Pair", tracks=[PYLON, CHILDREN[0]], **stems)["data"]
    pair = members(picked["path"])
    names = sorted(n for n in pair if n.startswith("Stems/"))
    assert names == ["Stems/01 Pylon.wav", "Stems/02 Breaks.wav"] and "Reference.wav" in pair
    assert pair["Stems/01 Pylon.wav"] == files["Stems/01 Pylon.wav"]
    assert pair["Reference.wav"] == files["Reference.wav"]
    info = picked["manifest"]
    assert info["selection"] and [t.get("feeds") for t in info["tracks"]] == [None, BUS]
    assert {t["reason"] for t in info["omitted"]} == {"not_selected"}
    print("Selected float32 stems are byte-identical to the full export; routed Breaks included: OK")

    compact = dict(stems, tracks=[BUS, *CHILDREN], stem_encoding="pcm24", reference=False, returns=False)
    preview = mcp(exe, env, preview=True, name="Steel", **compact)["data"]["bounce"]
    assert preview["candidate_tracks"] == [*CHILDREN, BUS] and preview["candidate_outputs"] == 3
    assert preview["zip_upper_bytes"] < plain["zip_upper_bytes"]/4
    result = mcp(exe, env, name="Steel", **compact)["data"]
    small = members(result["path"])
    assert sorted(small) == ["Import.txt", "Stems/02 Breaks.wav", "Stems/03 Metal.wav",
                             "Stems/10 Breaks Steel.wav", "manifest.json"]
    frames = plain["frames"]
    for name in ("Stems/02 Breaks.wav", "Stems/03 Metal.wav", "Stems/10 Breaks Steel.wav"):
        wave = small[name]
        assert len(wave) == 68 + 6*frames and wave[34:36] == b"\x18\x00" and wave[44:46] == b"\x01\x00"
    info = result["manifest"]
    assert info["reference"] is None and info["returns"] == [] and info["stem_encoding"] == "pcm24"
    assert b"Reference.wav" not in small["Import.txt"] and "excluded" in info["routing"]
    assert all(t["clipped_samples"] == 0 for t in info["tracks"])
    assert result["bytes"] <= preview["zip_upper_bytes"] and result["bytes"]*2 < Path(receipt["path"]).stat().st_size
    bus = pcm24(small["Stems/10 Breaks Steel.wav"])
    parts = [pcm24(small[f"Stems/0{n} {t}.wav"]) for n, t in ((2, "Breaks"), (3, "Metal"))]
    total = array("d", (a+b for a, b in zip(*parts)))
    power = sum(x*x for x in total)
    gain = sum(x*y for x, y in zip(bus, total))/power
    residual = (sum((x-gain*y)**2 for x, y in zip(bus, total))/power)**.5
    assert power > 0 and abs(gain-1) < .01 and residual < 1e-4, (gain, residual)
    print(f"Compact pcm24 selection {result['bytes']} bytes vs {Path(receipt['path']).stat().st_size};",
          f"linear bus = Breaks + Metal (gain {gain:.6f}, residual {residual:.2e}): OK")


if __name__ == "__main__":
    os.umask(0o077)
    exe = str(Path(sys.argv[1]).resolve())
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        project = root/"song.cadence"
        song = json.loads((BLOOD/"catalog/assets/produced-downshift.cadence").read_text())
        for track in song["tracks"]:
            if track["id"] == BUS:
                track["inserts"] = []
        project.write_text(json.dumps(song))
        desk = Feed(exe, root, project)
        try:
            desk.pulse()
            desk.send("device", do="release")
            check(exe, root, desk)
        finally:
            desk.close()
