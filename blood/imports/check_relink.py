#!/usr/bin/env python3
"""Missing-media repair through trusted Open, managed import and editor drop."""

import base64
import binascii
import json
from pathlib import Path
import sys
import wave

from check import mono, run
from check_stretch import wait


def offline(title, raw, digit, rate=8000):
    return {"name":title, "sample_rate":rate,
            "disk":{"id":digit*32, "frames":len(raw)//8, "crc32":binascii.crc32(raw)}}


def missing(s):
    return sorted(slot["name"] for slot in s.command("status").get("missing_media", []))


def relink(s):
    original = s.imports / "original.wav"
    data = mono(original, 1)
    s.send("import", path=str(original))
    clip = s.command("status")["selection"]["clip"]
    job = s.command("stretch", seconds=1.25)
    wait(s,job["job"])
    assert s.command("project")["media"]
    s.command("import",name=original.name,sampler=True)
    path, doc = s.saved()
    s.send("new")
    old = next(m for m in doc["media"] if m["id"] == job["input_source"])
    current = next(m for m in doc["media"] if m != old)
    current_pcm = base64.b64decode(current["sample"]["pcm_f32le"])
    old["sample"] = offline("First window", data, "1")
    doc["tracks"][-1]["patch"]["sample"] = offline("Sampler alias", data, "2")
    doc["tracks"][0]["patch"]["sample"] = offline("At double rate", data, "3", rate=16000)
    original_bytes = json.dumps(doc).encode()
    path.write_bytes(original_bytes)
    folder = Path(str(path)+".media")
    folder.mkdir(exist_ok=True)
    corrupt = folder / ("1"*32+".wav")
    corrupt.write_bytes(b"not a wave")
    s.send("open",path=str(path))
    s.send("select",clip=clip)
    names = ["At double rate","First window","Sampler alias"]
    assert missing(s) == names, missing(s)
    before = s.generation
    cache = set(s.media.iterdir())
    s.send("wave",source=old["id"],bins=10,ok=False)
    s.command("stretch",clip=clip,restore=True,ok=False)
    s.command("stretch",clip=clip,semitones=2,ok=False)
    s.send("save",ok=False)
    s.send("export",path=str(s.root/"incomplete.wav"),ok=False)
    assert not (s.root/"incomplete.wav").exists()
    wrong = s.imports / "wrong.wav"
    mono(wrong, 1)
    altered = bytearray(wrong.read_bytes())
    altered[60] ^= 1
    wrong.write_bytes(altered)
    s.agent("import", name=wrong.name, ok=False)
    mono(wrong, .5)
    s.send("import",path=str(wrong),ok=False)
    s.agent("import",name=original.name,sampler=True,ok=False)
    s.agent("import",name=original.name,alongside=[wrong.name],ok=False)
    assert missing(s) == names and s.generation == before and set(s.media.iterdir()) == cache
    receipt = s.agent("import",name=original.name)
    assert receipt["relinked"] == 2 and receipt["remaining"] == 1
    assert missing(s) == ["At double rate"] and s.generation == before+1
    assert len(set(s.media.iterdir())-cache) == 1
    assert min(s.send("wave",source=old["id"],bins=10)["data"]["peaks"]) > .36
    s.send("undo")
    assert missing(s) == names
    s.send("wave",source=old["id"],bins=10,ok=False)
    s.send("redo")
    assert missing(s) == ["At double rate"]
    other = s.root / "double.wav"
    with wave.open(str(original)) as f, wave.open(str(other),"wb") as out:
        out.setparams((1,2,16000,0,"NONE",""))
        out.writeframes(f.readframes(f.getnframes()))
    done = s.send("import",path=str(other),beat=5)
    assert "Save As" in done["text"] and not missing(s)
    saved, fixed = s.saved()
    assert path.read_bytes() == original_bytes and corrupt.read_bytes() == b"not a wave"
    assert len(fixed["tracks"]) == len(doc["tracks"]) and len(fixed["media"]) == len(doc["media"])
    repaired = next(m["sample"] for m in fixed["media"] if m["id"] == old["id"])
    sampler = fixed["tracks"][-1]["patch"]["sample"]
    fast = fixed["tracks"][0]["patch"]["sample"]
    assert repaired["disk"] == sampler["disk"] and fast["disk"] != sampler["disk"]
    assert sorted(x["name"] for x in [repaired,sampler,fast]) == names
    for sample in [repaired,fast]:
        copied = Path(str(saved)+".media")/(sample["disk"]["id"]+".wav")
        assert copied.read_bytes()[44:] == data
    s.send("undo")
    assert missing(s) == ["At double rate"]
    s.send("redo")
    assert not missing(s)
    s.send("new")
    for file in set(s.media.iterdir())-cache:
        file.unlink()
    s.send("open",path=str(saved))
    assert not missing(s)
    display = s.command("project")
    assert s.command("stretch",clip=clip,restore=True)["state"] == "ready"
    assert min(s.send("wave",clip=clip,bins=10)["data"]["peaks"]) > .36
    s.command("undo")
    assert s.command("project") == display
    assert s.saved()[1] == fixed
    s.send("new")
    for item in fixed["media"]:
        if item["id"] == current["id"]:
            item["sample"] = offline("New window",current_pcm,"4")
    saved.write_text(json.dumps(fixed))
    s.send("open",path=str(saved))
    assert missing(s) == ["New window"]
    s.send("wave",clip=clip,bins=10,ok=False)
    s.command("stretch",clip=clip,restore=True,ok=False)
    s.command("stretch",clip=clip,semitones=1,ok=False)
    s.send("new")
    assert not missing(s)
    print("Exact PCM relink: two matching aliases, one distinct rate, wrong length/CRC rejected, no leaked cache or edits, original protected, Undo/Redo across Save As, both Original guards")


if __name__ == "__main__":
    run(sys.argv[1],[relink])
