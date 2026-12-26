"""Run Blood storage and real host history tests without starting audio hardware."""

import base64
import copy
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib


def fixture(original):
    song = json.loads(original.read_bytes())
    sample, = [m["sample"] for m in song["media"]]
    pcm = base64.b64decode(sample.pop("pcm_f32le"))
    rate = sample["sample_rate"]
    n = len(pcm)
    disk = sample["disk"] = dict(id="a" * 32, frames=n // 8, crc32=zlib.crc32(pcm))
    sound = song["tracks"][0]["patch"]
    sound.update(instrument="sampler", sample=dict(copy.deepcopy(sample), name="Second slot"))
    wav = struct.pack("<4sI8sIHHIIHH4sI", b"RIFF", n + 36, b"WAVEfmt ", 16, 3, 2,
                      rate, rate * 8, 8, 32, b"data", n) + pcm
    return song, wav, disk


def prepare(root, original):
    song, wav, disk = fixture(original)
    rate = song["media"][0]["sample"]["sample_rate"]
    (root / "expected.json").write_text(json.dumps([dict(disk, sample_rate=rate)], separators=(",", ":")))
    for name in ("lost", "empty", "broken", "header", "invalid", "real", "forged", "symlink", "hardlink",
                 "pipe", "folder", "conflict", "badcrc", "badid", "repaired"):
        obj = copy.deepcopy(song)
        desc = obj["tracks"][0]["patch"]["sample"]["disk"]
        if name == "conflict":
            desc["crc32"] ^= 1
        if name == "badcrc":
            desc["crc32"] = "0"
        if name == "badid":
            desc["id"] = "../" + "c" * 29
        if name == "repaired":
            desc["id"] = obj["media"][0]["sample"]["disk"]["id"] = "b" * 32
        if name == "forged":
            desc["online"] = False
        (root / f"{name}.cadence").write_text(json.dumps(obj, separators=(",", ":")))
        directory = root / f"{name}.cadence.media"
        target = directory / (disk["id"] + ".wav")
        if name == "folder":
            directory.symlink_to(root / "real.cadence.media")
        elif name == "repaired":
            (root / "media").mkdir()
            for key in ["a", "b"]:
                (root / "media" / (key * 32 + ".wav")).write_bytes(wav)
        elif name not in {"lost", "conflict", "badid", "badcrc"}:
            directory.mkdir()
            if name in {"real", "forged"}:
                target.write_bytes(wav)
            if name == "broken":
                target.write_bytes(wav[:-4] + struct.pack("<f", 0.123456))
            if name == "header":
                target.write_bytes(b"broken")
            if name == "invalid":
                target.write_bytes(wav[:-4] + struct.pack("<f", float("nan")))
            if name == "symlink":
                target.symlink_to(root / "real.cadence.media" / target.name)
            if name == "hardlink":
                (root / "other.wav").write_bytes(wav)
                os.link(root / "other.wav", target)
            if name == "pipe":
                os.mkfifo(target)
    (root / "path").mkdir()
    shutil.copyfile(root / "real.cadence", root / "path/real.cadence")
    (root / "indirect").symlink_to(root)
    return wav


def moved(desk, root):
    def heard(name):
        assert not desk.command("status").get("missing_media")
        path = root / f"{name}.wav"
        desk.send("export", path=str(path))
        return path.read_bytes()

    desk.send("open", path=str(root / "real.cadence"))
    first = heard("First")
    desk.command("edit", label="Quieter", edits=[dict(op="master", gain=0.4)])
    second = heard("Second")
    assert first != second
    desk.send("save_as", path=str(root / "elsewhere.cadence"))
    desk.send("undo")
    assert heard("Undone") == first
    desk.send("redo")
    assert heard("Redone") == second
    print("Undo and Redo across Save As: linked audio reachable, exports identical")


def live(blood, kit, root, wav):
    sys.path.insert(0, str(blood / "studio/check"))
    from control import Feed
    os.environ["CADENCE_CATALOG"] = str(blood / "catalog/assets")
    desk = Feed(str((kit / "cadence-studio").resolve()), root, None)
    try:
        desk.pulse()
        for name in ["lost", "empty", "broken", "header", "invalid"]:
            reply = desk.send("open", path=str(root / f"{name}.cadence"))
            assert "Save As" in reply["text"], reply
            desk.send("play")
            pulse = desk.wait(lambda m: m["kind"] == "pulse" and m["playing"] and m["left"] > 0.0001)
            desk.send("pause")
            desk.send("save", ok=False)
            desk.send("save_as", path=str(root / "no.cadence"), ok=False)
            assert not (root / "no.cadence").exists()
            print(name, "other tracks audible", pulse["left"], reply["text"])
        for name in ["conflict", "badcrc", "badid", "symlink", "hardlink", "folder", "pipe", "indirect/path/real", "forged"]:
            before = desk.generation
            desk.send("open", path=str(root / f"{name}.cadence"), ok=False)
            assert desk.generation == before
            desk.send("save", ok=False)
            print(name, "blocked, prior generation retained")
        desk.send("open", path=str(root / "real.cadence"))
        desk.send("save_as", path=str(root / "clean.cadence"))
        filename = "a" * 32 + ".wav"
        assert (root / "clean.cadence.media" / filename).read_bytes() == wav
        moved(desk, root)
        desk.send("open", path=str(root / "clean.cadence"))
        desk.send("link_score", path=str(root / "still.score"))
        desk.send("unlink_score")
        (root / "still.score.cadence.media" / filename).unlink()
        reply = desk.send("open", path=str(root / "still.score"))
        assert "Save As" in reply["text"], reply
        desk.send("save", ok=False)
        print("Valid WAV collected exactly; reopened missing linked audio and blocked linked save")
    finally:
        desk.close()


def main():
    os.umask(0o077)
    blood = Path(__file__).resolve().parents[2]
    kit, original = map(Path, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="offline-") as folder:
        base = Path(folder)
        root = base / "library"
        root.mkdir()
        wav = prepare(root, original)
        if sys.argv[3:] == ["--live"]:
            live(blood, kit, root, wav)
            return
        for name in ("test", "trip"):
            shutil.copyfile(blood / "score/Example.score", root / f"{name}.score")
        shutil.copyfile(blood / "catalog/assets/apricot-radio.cadence", root / "Apricot Radio.cadence")
        stage = base / "blood"
        shutil.copytree(blood, stage)
        vendor = Path("vendor/signalsmith")
        if (blood.parent / vendor).is_dir():
            shutil.copytree(blood.parent / vendor, base / vendor)
        tests = stage / "studio/host_tests.blood"
        extra = [(stage / f"storage/check/{name}.blood").read_text().removeprefix("namespace host")
                 for name in ("offline", "roundtrip")]
        tests.write_text("\n".join([tests.read_text(), *extra]))
        subprocess.run([stage / "studio/build", kit.resolve(), "--test", "--dev", "--host-only"],
                       env={**os.environ, "CADENCE_HOME": str(root), "CADENCE_CATALOG": str(blood / "catalog/assets")}, check=True)
        assert not any(root.glob("no.*"))
        assert json.loads((root / "Last session.cadence").read_bytes())["name"] == "Draft"
        assert (root / "fixed.cadence").read_bytes() == (root / "repaired.cadence").read_bytes()
        assert (root / "fixed.cadence.media" / ("b" * 32 + ".wav")).read_bytes() == wav
        print("Invalid and unsafe sources rejected; unavailable tuples scoped to both slots; "
              "Save As/Undo/Redo, strict collection, open rollback and reset verified")


if __name__ == "__main__":
    main()
