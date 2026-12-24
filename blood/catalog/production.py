"""Validate the device banks and embed them beside the matching Blood DSP."""

import json
import math
from pathlib import Path
import re


def unique(pairs):
    row = dict(pairs)
    if len(row) != len(pairs):
        raise ValueError(f"Repeated catalog field: {list(row)}")
    return row


def read(path):
    return json.loads(path.read_text(), object_pairs_hook=unique)


def check(ok, row):
    if not ok:
        raise ValueError(f"Invalid production catalog entry: {row!r}")


def text(s):
    return isinstance(s, str) and s.strip() and s.isprintable()


def number(n):
    return type(n) in (int, float) and math.isfinite(n)


def label(row, seen):
    name = row["name"]
    check(text(name) and len(name) <= 64 and name.casefold() not in seen, name)
    check(text(row["category"]), name)
    seen.add(name.casefold())


def value(p, n):
    check(number(n) and p["min"] <= n <= p["max"], (p, n))
    if p.get("step") == 1:
        check(int(n) == n, (p, n))


def device(row, kinds):
    kind = row["kind"]
    check(re.fullmatch("[a-z][a-z0-9_]{0,39}", kind) and kind not in kinds, kind)
    check(row["type"] in ("instrument", "effect") and text(row["about"]), kind)
    check(isinstance(row["params"], list), kind)
    check(isinstance(row.get("common", []), list) and all(text(k) for k in row.get("common", [])), kind)
    seen = set()
    for p in row["params"]:
        key = p["key"]
        check(re.fullmatch("[a-z][a-z0-9_]{0,39}", key) and key not in seen, (kind, key))
        check(text(p["name"]) and isinstance(p["unit"], str), p)
        check(number(p["min"]) and number(p["max"]) and p["min"] < p["max"], p)
        check(p.get("scale", "linear") in ("linear", "log"), p)
        check(p.get("scale") != "log" or p["min"] > 0, p)
        if "automation" in p:
            check(row["type"] == "effect" and p["automation"] == p.get("scale", "linear"), p)
            check("choices" not in p and p.get("step") != 1, p)
        if "requires" in p:
            check("automation" in p and any(c["key"] == p["requires"] and c.get("choices") for c in row["params"]), p)
        if "step" in p:
            check(number(p["step"]) and p["step"] >= 0, p)
        if "group" in p:
            check(isinstance(p["group"], str), p)
        if "choices" in p:
            check(isinstance(p["choices"], list) and all(text(s) for s in p["choices"]), p)
            check(p.get("step") == 1 and p["min"] == 0 and p["max"] + 1 == len(p["choices"]), p)
        value(p, p["default"])
        seen.add(key)
    kinds[kind] = row


def settings(kinds, item, role):
    kind = item["kind" if role == "effect" else "instrument"]
    if role == "effect":
        wet = item.get("mix", 1)
        check(number(wet) and 0 <= wet <= 1 and isinstance(item.get("bypass", False), bool), item)
    check(kind in kinds, item)
    if kinds[kind] is None:
        check("params" not in item, item)
        return
    check(kinds[kind]["type"] == role, item)
    controls = {p["key"]: p for p in kinds[kind]["params"]}
    for key, n in item.get("params", {}).items():
        check(key in controls, (kind, key))
        value(controls[key], n)


def literal(obj):
    data = json.dumps(obj, ensure_ascii=False, separators=(",", ":"), allow_nan=False)
    return json.dumps(data.replace("$", "\\u0024"), ensure_ascii=False)


def mixes(assets):
    index = assets / "mixes.json"
    mixes = read(index) if index.exists() else []
    check(isinstance(mixes, list), index)
    files = {p.name for p in assets.glob("produced-*.cadence")}
    check(len(files) == len(mixes) and files == {m["file"] for m in mixes}, index)
    if not mixes:
        return
    songs = {s["name"]: s["file"] for s in read(assets / "songs.json")}
    names = {name.casefold() for name in songs}
    names.update(t["name"].casefold() for t in read(assets / "templates.json"))
    for row in mixes:
        label(row, names)
        name = row["name"]
        check(row["origin"] in songs and text(row["about"]), name)
        check(re.fullmatch(r"produced-[a-z0-9-]+\.cadence", row["file"]), name)
        original = read(assets / songs[row["origin"]])
        project = read(assets / row["file"])
        check(project["version"] == 1 and project["name"] == name, name)
        for key in ("bpm", "length", "swing", "conductor", "media"):
            check(project.get(key, []) == original.get(key, []), (name, key))
        tracks = {t["id"]: t for t in original["tracks"]}
        for track in project["tracks"]:
            source = tracks.pop(track["id"], {})
            check(track["clips"] == source.get("clips", []) and not track.get("plugins"), (name, track["id"]))
            sample = track["patch"].get("sample")
            check(not sample or sample == source.get("patch", {}).get("sample"), (name, track["id"]))
        check(not tracks, name)


def stage(out):
    root = Path(__file__).resolve().parent
    mixes(root / "assets")
    bank = {"devices": [], "presets": [], "chains": []}
    for path in sorted((root / "production").glob("*.json")):
        rows = read(path)
        check(rows.keys() == bank.keys(), path)
        for key in bank:
            check(isinstance(rows[key], list), path)
            bank[key].extend(rows[key])
    names = {p["name"].casefold() for p in read(root / "assets/presets.json")}
    legacy = ("keys kit bass sub pluck pad lead bell synth sampler drive filter chorus delay reverb "
              "compressor bell_eq low_cut tape pump auto_pan phaser")
    kinds = dict.fromkeys(legacy.split())
    devices = set()
    for d in bank["devices"]:
        label(d, devices)
        device(d, kinds)
    for preset in bank["presets"]:
        label(preset, names)
        settings(kinds, preset["patch"], "instrument")
    for chain in bank["chains"]:
        label(chain, names)
        check(1 <= len(chain["effects"]) <= 6, chain)
        for item in chain["effects"]:
            settings(kinds, item, "effect")
    lines = ["namespace host", ""]
    for field in bank:
        lines.append(f"priv const STOCK_{field.upper()}: str = {literal(bank[field])}")
    lines.extend(["", "priv fn stock_device(kind: str) -> str {", "    match kind {"])
    for d in bank["devices"]:
        lines.append(f'        "{d["kind"]}" => {literal(d)},')
    lines.extend(['        _ => "",', "    }", "}", ""])
    out.write_text("\n".join(lines))
