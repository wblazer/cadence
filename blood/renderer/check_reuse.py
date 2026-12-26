#!/usr/bin/env python3
"""Compare excerpts rendered after edits with cold passes, byte for byte.

    check_reuse.py BUILD SONG.cadence [SONG.cadence ...] [--only PATTERN] [--rate HZ]

Two private copies of the renderer run side by side. One keeps its saved state through a chain
of edits, the way an agent works. The other plays every version from zero without reuse. Each
window compares the output, returns, every track's meter tap and duck gain, and the insert gain
reduction. The report also says how much was reused, and fails if nothing ever was.
"""

import argparse
import copy
import ctypes as c
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

FRAMES = 6000
BLOCK = 4096


def build(out, folder, name):
    path = Path(folder) / f"{name}.so"
    subprocess.run(["cc", "-O2", "-shared", "-fPIC", "-I", out, Path(__file__).with_suffix(".c"),
                    "-Wl,--whole-archive", Path(out) / "libcadence_renderer.a", "-Wl,--no-whole-archive",
                    "-lm", "-lpthread", "-ldl", "-o", path], check=True)
    lib = c.CDLL(str(path))
    p, n, u = c.c_void_p, c.c_size_t, c.c_uint64
    for fn, result, args in [("cadence_renderer_new", p, [c.c_char_p, n, p, c.c_uint32, c.c_int, p, n]),
                             ("cadence_renderer_free", None, [p]), ("cadence_renderer_tracks", n, [p]),
                             ("cadence_renderer_reductions", n, [p, p, n]),
                             ("cadence_renderer_seconds_at", c.c_double, [p, c.c_double]),
                             ("cadence_renderer_release_at", u, [p, c.c_double]),
                             ("cadence_renderer_forget", None, []), ("cadence_renderer_reuse_limit", None, [n]),
                             ("cadence_renderer_replayed", n, [p]),
                             ("reuse_windows", u, [p, c.c_int, p, n, n, n, p, p])]:
        f = getattr(lib, fn)
        f.restype, f.argtypes = result, args
    return lib


class Song:
    def __init__(self, lib, project, rate, release=None):
        raw = json.dumps(project, separators=(",", ":")).encode()
        error = c.create_string_buffer(512)
        self.lib, self.rate = lib, rate
        self.p = lib.cadence_renderer_new(raw, len(raw), None, rate, 1, error, 512)
        if not self.p:
            raise ValueError(error.value.decode())
        if release:
            assert lib.cadence_renderer_release_at(self.p, release)
        self.tracks = lib.cadence_renderer_tracks(self.p)
        self.slots = lib.cadence_renderer_reductions(self.p, None, 0)

    def frame(self, beat):
        return round(self.lib.cadence_renderer_seconds_at(self.p, beat) * self.rate)

    def windows(self, starts, warm):
        size = (FRAMES * (7 + 3 * self.tracks) + self.slots) * 4
        out = c.create_string_buffer(size * len(starts))
        replayed = c.c_size_t()
        spots = (c.c_uint64 * len(starts))(*starts)
        begun = time.monotonic()
        resumed = self.lib.reuse_windows(self.p, warm, spots, len(starts), FRAMES, self.slots, out, c.byref(replayed))
        return [out.raw[i * size:(i + 1) * size] for i in range(len(starts))], resumed, replayed.value, time.monotonic() - begun

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.lib.cadence_renderer_free(self.p)


def put_back(now, was):
    """Restore a song in place, so the edits keep pointing at the same tracks."""
    if isinstance(was, dict):
        for key in set(now) - set(was):
            del now[key]
        for key, value in was.items():
            if type(now.get(key)) is type(value) and isinstance(value, (dict, list)):
                put_back(now[key], value)
            else:
                now[key] = value
    else:
        known = {x["id"]: x for x in now if isinstance(x, dict) and "id" in x}
        for i, value in enumerate(was):
            if isinstance(value, dict) and value.get("id") in known:
                put_back(known[value["id"]], value)
                was[i] = known[value["id"]]
        now[:] = was


def explain(a, b, song):
    row = (7 + 3 * song.tracks) * 4
    at = next(i for i in range(len(a)) if a[i] != b[i])
    frame, field = at // row, at % row // 4
    if frame >= FRAMES:
        return f"insert reduction {(at - FRAMES * row) // 4}"
    names = ["left", "right", "guard", "echo L", "echo R", "space L", "space R"]
    k = field - 7
    return f"frame {frame}: " + (names[field] if k < 0 else f"track {k // 2} tap" if k < 2 * song.tracks
                                 else f"track {k - 2 * song.tracks} duck")


class Edits:
    """One change of each kind, placed relative to the length of whatever song is loaded."""

    def __init__(self, song):
        self.song = song
        self.length = song["length"]
        tracks = song["tracks"]
        self.players = [t for t in tracks if any(k.get("notes") and not k.get("muted") for k in t["clips"]) and not t.get("muted")]
        self.lead = max(self.players, key=lambda t: sum(len(k["notes"]) for k in t["clips"]))
        self.other = next((t for t in self.players if t is not self.lead), self.lead)
        fed = [(t.get("routing") or {}).get("output") for t in tracks]
        self.bus = next((t for t in tracks if t["id"] in fed), self.lead)
        self.sound = next((t for t in tracks if any(k.get("audio") for k in t["clips"])), None)

    def clip(self, track, beat):
        clips = [k for k in track["clips"] if k.get("notes") and not k.get("muted")]
        return min(clips, key=lambda k: abs(k["start"] + k["length"] / 2 - beat))

    def identity(self):
        self.song["next_id"] = self.song.get("next_id", 10**6) + 1000
        return self.song["next_id"]

    def add(self, share, track=None):
        clip = self.clip(track or self.lead, self.length * share)
        clip["notes"].append(dict(id=self.identity(), start=clip["length"] * .5, length=min(1, clip["length"] * .4),
                                  pitch=62, velocity=.7))
        clip["notes"].sort(key=lambda n: (n["start"], n["id"]))

    def note(self, share):
        clip = self.clip(self.lead, self.length * share)
        return clip["notes"][len(clip["notes"]) // 2]

    def lane(self, name, share, track=None):
        track = track or self.lead
        lanes = track.setdefault("automation", [])
        lane = next((a for a in lanes if a["param"] == name), None)
        if not lane:
            lane = dict(param=name, points=[dict(beat=0, value=.5), dict(beat=self.length / 2, value=.5)])
            lanes.append(lane)
        at = self.length * share
        lane["points"] = [p for p in lane["points"] if p["beat"] != at] + [dict(beat=at, value=.31)]
        lane["points"].sort(key=lambda p: p["beat"])

    def tempo(self, share, bpm, ramp=False):
        points = self.song.setdefault("conductor", {}).setdefault("tempos", [])
        self.song["conductor"].setdefault("meters", [])
        at = round(self.length * share)
        points[:] = [p for p in points if p["beat"] != at] + [dict(beat=at, bpm=bpm, ramp=ramp)]
        points.sort(key=lambda p: p["beat"])

    def rack(self, track=None):
        return (track or self.lead).setdefault("inserts", [])

    def push(self, effect, track=None):
        rack = self.rack(track)
        if len(rack) == 6:
            rack.pop(0)
        rack.append(effect)

    def route(self, track):
        return self.lead_routing(track)

    def lead_routing(self, track):
        if not track.get("routing"):
            track["routing"] = {}
        return track["routing"]

    def all(self):
        s, lead, other, bus = self.song, self.lead, self.other, self.bus
        yield "no change", lambda: None
        yield "late note", lambda: self.add(.93)
        yield "early note", lambda: self.add(.04)
        yield "note pitch", lambda: self.note(.6).update(pitch=65)
        yield "note length", lambda: self.note(.7).update(length=self.note(.7)["length"] * .5)
        yield "note removed", lambda: self.clip(lead, self.length * .8)["notes"].pop()
        yield "fader", lambda: lead.update(gain=lead.get("gain", .7) * .89)
        yield "trim", lambda: other.update(trim_db=-1.5)
        yield "pan", lambda: other.update(pan=.21)
        yield "sends", lambda: lead.update(reverb=.23, delay=.12)
        yield "late tone lane", lambda: self.lane("tone", .8)
        yield "moved tone lane", lambda: self.lane("tone", .7)
        yield "late volume lane", lambda: self.lane("gain", .75, other)
        yield "late pan lane", lambda: self.lane("pan", .85, other)
        yield "new insert", lambda: self.push(dict(kind="precision_eq", mix=1, params=dict(bell1_db=3, bell1_hz=900)))
        yield "insert parameter", lambda: self.rack()[-1]["params"].update(bell1_db=-4)
        yield "insert curve", lambda: self.rack()[-1].update(param_curve=dict(key="bell1_db", points=[
            dict(beat=0, value=-4), dict(beat=self.length * .6, value=-4), dict(beat=self.length * .8, value=2)]))
        yield "late insert curve", lambda: self.rack()[-1]["param_curve"]["points"].append(dict(beat=self.length * .9, value=-6))
        yield "tape and space", lambda: (self.push(dict(kind="tape", mix=.5), other), self.push(dict(kind="atrium", mix=.2), other))
        yield "late wet curve", lambda: self.rack(other)[-1].update(mix_curve=[
            dict(beat=0, value=.2), dict(beat=self.length * .7, value=.2), dict(beat=self.length * .9, value=.6)])
        yield "insert bypassed", lambda: self.rack(other)[-1].update(bypass=True)
        yield "insert removed", lambda: self.rack(other).pop()
        yield "bus fader", lambda: bus.update(trim_db=-2)
        yield "bus insert", lambda: self.push(dict(kind="bus_comp", mix=1, params=dict(threshold_db=-24, ratio=4)), bus)
        yield "duck", lambda: self.duck()
        yield "duck depth", lambda: self.duck(11)
        yield "send", lambda: self.send(-9)
        yield "send level", lambda: self.send(-14)
        yield "output", lambda: self.lead_routing(other).update(output=None)
        yield "master gain", lambda: s.update(master=.71)
        yield "master insert", lambda: self.push(dict(kind="stereo_field", mix=1, params=dict(width_pct=120)), s)
        yield "master limit", lambda: self.push(dict(kind="peak_limit", mix=1, params=dict(ceiling_db=-3)), s)
        yield "master limit bypassed", lambda: s["inserts"][-1].update(bypass=True)
        yield "mute", lambda: other.update(muted=True)
        yield "edit while muted", lambda: self.add(.5, other)
        yield "unmute", lambda: other.update(muted=False)
        yield "solo", lambda: lead.update(solo=True)
        yield "unsolo", lambda: lead.update(solo=False)
        yield "clip muted", lambda: self.clip(other, self.length * .55).update(muted=True)
        yield "clip moved", lambda: self.move()
        yield "performance", lambda: self.clip(lead, self.length * .65).update(performance=[
            dict(beat=0, state=dict(bend=0)), dict(beat=.5, state=dict(bend=1500, modulation=40, expression=100))])
        yield "patch", lambda: other.setdefault("patch", {}).update(attack=.04, release=.5)
        yield "mono patch", lambda: other.update(patch=dict(instrument="arc", params=dict(mode=2, glide_ms=90)))
        yield "audio gain", lambda: self.audio()
        yield "track copied", lambda: self.copy(other)
        yield "track moved", lambda: s["tracks"].insert(0, s["tracks"].pop())
        yield "track removed", lambda: s["tracks"].pop(0)
        yield "late tempo", lambda: self.tempo(.85, 97)
        yield "tempo ramp", lambda: self.tempo(.95, 120, True)
        yield "late meter", lambda: self.meter()
        yield "swing", lambda: s.update(swing=.4)
        yield "shorter song", lambda: s.update(length=round(self.length * .97), loop_start=0, loop_end=round(self.length * .97))
        yield "base tempo", lambda: s.update(bpm=s["bpm"] * 1.01)

    def duck(self, depth=6):
        self.lead_routing(self.lead)["duck"] = dict(source=self.other["id"], pre=True, depth_db=depth, threshold_db=-34)
        if self.lead is self.other:
            del self.lead["routing"]["duck"]
            self.lead["routing"].update(duck=None)

    def send(self, db):
        routing = self.lead_routing(self.lead)
        target = next((t for t in self.song["tracks"] if t["name"] == "Reuse return"), None)
        if not target:
            target = dict(id=self.identity(), name="Reuse return", gain=1, pan=0, reverb=0, delay=0, muted=False, solo=False,
                          clips=[], automation=[], patch=dict(instrument="keys"), inserts=[dict(kind="reverb", mix=1)])
            self.song["tracks"].append(target)
        routing["sends"] = [x for x in routing.get("sends") or [] if x["target"] != target["id"]] + [
            dict(target=target["id"], db=db, pre=False)]

    def move(self):
        clip = self.clip(self.lead, self.length * .85)
        clip["start"] = max(0, clip["start"] - .5)

    def audio(self):
        if self.sound:
            clip = [k for k in self.sound["clips"] if k.get("audio")][-1]
            clip["audio"]["gain"] = clip["audio"].get("gain", 1) * .8

    def copy(self, track):
        twin = copy.deepcopy(track)
        twin["id"] = self.identity()
        twin["name"] = "Twin"
        for clip in twin["clips"]:
            clip["id"] = self.identity()
            for note in clip.get("notes", []):
                note["id"] = self.identity()
        self.song["tracks"].append(twin)

    def meter(self):
        c = self.song.setdefault("conductor", {})
        c.setdefault("tempos", [])
        at = round(self.length * .8)
        c["meters"] = [m for m in c.get("meters", []) if m["beat"] < at] + [dict(beat=at, numerator=7, denominator=8)]


def check(warm, cold, path, rate, only):
    song = json.loads(Path(path).read_text())
    song["looping"] = False
    original = copy.deepcopy(song)
    warm.cadence_renderer_forget()
    edits = Edits(song)
    skipped = cells = fast = 0
    saved = [0, 0]
    steps = list(edits.all())
    spots = [(.9, .42), (.55, .96), (.93, .15), (.7, .88)]
    chain = [("first pass", lambda: None)] + steps + [("undo everything", None), ("same again", lambda: None)]
    for step, (name, change) in enumerate(chain):
        before = copy.deepcopy(song)
        if change is None:
            song.clear()
            song.update(copy.deepcopy(original))
        else:
            change()
        if only and not re.search(only, name) and step:
            continue
        shares = sorted(spots[step % len(spots)])
        try:
            ref = Song(cold, song, rate)
        except ValueError as reason:
            print(f"  {name:22} not possible in this song: {reason}", flush=True)
            put_back(song, before)
            skipped += 1
            continue
        with ref:
            starts = [ref.frame(song["length"] * x) for x in shares]
            if step % 3 == 0:
                starts = [x // BLOCK * BLOCK for x in starts]
            want, _, _, slow = ref.windows(starts, 0)
        for start, expected in list(zip(starts, want))[::-1 if step % 2 else 1]:
            with Song(warm, song, rate) as r:
                (got,), resumed, replayed, seconds = r.windows([start], 1)
            cells += 1
            fast += resumed > 0 or replayed > 0
            saved[0] += seconds
            saved[1] += slow * start / starts[-1]
            if got != expected:
                raise SystemExit(f"FAIL {Path(path).name}: {name} at frame {start}: {explain(expected, got, ref)}"
                                 f" (resumed {resumed}, replayed {replayed})")
            print(f"  {name:22} {start:9} resumed {resumed:9} replayed {replayed:3} {seconds:6.2f}s of {slow * start / starts[-1]:6.2f}s", flush=True)
    print(f"PASS {Path(path).name}: {cells} windows match cold passes, {fast} reused something, "
          f"{saved[0]:.0f}s instead of {saved[1]:.0f}s", flush=True)
    assert only or (fast > cells / 4 and skipped < 8)


def limits(warm, cold, path):
    """A full memory budget, a release tail and several windows in one pass must not change a byte."""
    song = json.loads(Path(path).read_text())
    song["looping"] = False
    track = song["tracks"][0]
    for budget in (1, 6 << 20, 2 << 30):
        warm.cadence_renderer_forget()
        warm.cadence_renderer_reuse_limit(budget)
        for gain in (.5, .55):
            track["gain"] = gain
            for shares, release in (((.3, .31, .8), None), ((.5,), .5), ((.75,), None)):
                end = song["length"] * release if release else None
                with Song(cold, song, 48000, end) as a, Song(warm, song, 48000, end) as b:
                    starts = [a.frame(song["length"] * x) - (9000 if release else 0) for x in shares]
                    want, got = a.windows(starts, 0)[0], b.windows(starts, 1)[0]
                    assert want == got, (budget, gain, shares, release)
    print(f"PASS {Path(path).name}: memory limits, release tails and multiple windows")


def crowd(warm, cold, path):
    """More notes than voices: replay must notice, start over and still match."""
    song = json.loads(Path(path).read_text())
    song["looping"] = False
    warm.cadence_renderer_forget()
    edits = Edits(song)
    clip = dict(id=edits.identity(), name="Crowd", start=0, length=song["length"], muted=False, notes=[])
    song["tracks"].append(dict(id=edits.identity(), name="Crowd", gain=.2, pan=0, reverb=0, delay=0, muted=False, solo=False,
                               clips=[clip], automation=[], patch=dict(instrument="synth", release=5)))
    quiet = [dict(id=edits.identity(), start=song["length"] * .1, length=1, pitch=60, velocity=.5)]
    loud = quiet + [dict(id=edits.identity(), start=song["length"] * .4 + k / 50, length=.02, pitch=36 + k % 60, velocity=.5)
                    for k in range(300)]
    fell = 0
    for name, notes in (("few", quiet), ("many", loud), ("many, fader", loud), ("few again", quiet), ("many again", loud)):
        clip["notes"] = sorted(notes, key=lambda n: (n["start"], n["id"]))
        if "fader" in name:
            edits.other["gain"] = .33
        with Song(cold, song, 48000) as a, Song(warm, song, 48000) as b:
            start = [a.frame(song["length"] * .5)]
            want, got = a.windows(start, 0)[0], b.windows(start, 1)
            assert want == got[0], name
            fell += got[2] > 0 and not warm.cadence_renderer_replayed(b.p)
    assert fell, "no pass had to start over"
    print(f"PASS {Path(path).name}: voices run out, {fell} passes started over")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("build")
    p.add_argument("songs", nargs="+")
    p.add_argument("--only", help="pattern of edits to render; the rest are applied unheard")
    p.add_argument("--rate", type=int, default=48000)
    args = p.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        warm, cold = build(args.build, tmp, "warm"), build(args.build, tmp, "cold")
        for path in args.songs:
            check(warm, cold, path, args.rate, args.only)
        if not args.only:
            limits(warm, cold, args.songs[0])
            crowd(warm, cold, args.songs[0])


if __name__ == "__main__":
    sys.exit(main())
