import csv
import hashlib
import json
import os
from pathlib import Path
import runpy
import select
import statistics
import subprocess as sp
import sys
import tempfile
import time
from contextlib import ExitStack

ROOT = Path.cwd()
DESKTOP = runpy.run_path(str(ROOT / "scripts/native-test.py"))["Desktop"]
FAST = "--rehearse" in sys.argv
TAG = "stability-rehearsal" if FAST else "stability"
N, PERIOD, IDLE = (2, 12, 2) if FAST else (10, 60, 10)
clock = time.monotonic
hz = os.sysconf("SC_CLK_TCK")


def digest(obj):
    return hashlib.sha256(json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


class Client:
    def __init__(self, d, stack):
        self.child = sp.Popen([d.exe, "mcp"], env=d.env, cwd=d.folder, stdin=sp.PIPE, stdout=sp.PIPE, stderr=d.log, text=True, bufsize=1)
        stack.callback(self.close)
        self.seq = 0
        self.rpc("initialize", {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "studio-durability", "version": "1"}})
        self.write({"method": "notifications/initialized"})
        self.calls = 0

    def close(self):
        self.child.stdin.close()
        self.child.wait(timeout=7)

    def write(self, value):
        self.child.stdin.write(json.dumps({"jsonrpc": "2.0", **value}) + "\n")
        self.child.stdin.flush()

    def rpc(self, method, params):
        self.seq += 1
        self.write({"id": self.seq, "method": method, "params": params})
        assert select.select([self.child.stdout], [], [], 12)[0], method
        response = json.loads(self.child.stdout.readline())
        assert response["id"] == self.seq and "error" not in response, method
        return response["result"]

    def call(self, op, **args):
        result = self.rpc("tools/call", {"name": "cadence_" + op, "arguments": args})
        payload = json.loads(result["content"][0]["text"])
        assert not result.get("isError") and payload["ok"], (op, payload.get("error"))
        self.calls += 1
        return payload


def stats(pid):
    process = Path("/proc") / str(pid)
    raw = (process / "stat").read_text().rsplit(")", 1)[1].split()
    rss = {line.split(":")[0]: int(line.split()[1]) for line in (process / "status").read_text().splitlines() if line.startswith(("VmRSS:", "RssAnon:", "VmHWM:"))}
    return dict(t=clock(), cpu=(int(raw[11]) + int(raw[12])) / hz, rss=rss["VmRSS"]/1024,
                high=rss["VmHWM"]/1024, anon=rss["RssAnon"]/1024,
                threads=int(raw[17]), fd=len(list((process / "fd").iterdir())))


def cpu(a, b):
    return 100 * (b["cpu"]-a["cpu"]) / (b["t"]-a["t"])


def pctl(values, pct):
    values = sorted(values)
    return values[round((len(values)-1) * pct / 100)]


def summary(values):
    return "/".join(f"{v:.2f}" for v in (statistics.median(values), pctl(values, 95), max(values)))


with tempfile.TemporaryDirectory(prefix="cad-session-") as tmp, ExitStack() as stack:
    out = ROOT / "target" / TAG
    out.mkdir(exist_ok=True)
    d = DESKTOP(ROOT / "target/release/cadence", Path(tmp), out, stack)
    assert d.env["CADENCE_SOCKET"] == str(Path(tmp) / "control.sock")
    print("Studio", hashlib.sha256(Path(d.exe).read_bytes()).hexdigest(), sp.check_output(["git","rev-parse","HEAD"],text=True).strip())
    print("Native Xvfb 1280x800, silent 48k/256, isolated home and socket. No audio devices or personal services.")
    s = d.launch()
    monitor = Client(d, stack)
    damage = sp.Popen([sys.executable, "-IB", ROOT/"target/damage-watch.py", str(d.window)],
                      env={**d.env, "CADENCE_TEST_DISPLAY": d.env["DISPLAY"]}, stdin=sp.PIPE, stdout=sp.PIPE, text=True)
    stack.callback(damage.wait, timeout=5)
    stack.callback(damage.stdin.close)
    assert damage.stdout.readline().strip() == "ready"
    def draws():
        damage.stdin.write("count\n")
        damage.stdin.flush()
        assert select.select([damage.stdout], [], [], 3)[0]
        return int(damage.stdout.readline().strip())
    pid = d.app.pid
    stock = d.query("project")
    assert s["name"] == "Apricot Radio" and s["bpm"] == 124 and s["length"] == 224
    assert not s["looping"] and not s["dirty"]
    assert s["transport"]["sample_rate"] == 48000 and s["transport"]["device"] is None
    assert d.x("getwindowfocus") == str(d.window)
    inspect = monitor.call("inspect")
    assert inspect["revision"] == d.revision and inspect["data"]["selection"]["clip"] == 2
    time.sleep(1 if FAST else 6)
    draws()
    a = stats(pid)
    time.sleep(IDLE)
    b = stats(pid)
    print("Initial idle XDamage raw-rectangle events:", draws())
    print(f'Initial idle: {cpu(a,b):.2f}% of a core, RSS {b["rss"]:.2f} MiB, anon {b["anon"]:.2f} MiB, FD {b["fd"]}, threads {b["threads"]}')
    length = s["length"]
    bpm = s["bpm"]
    monitor.call("edit", if_revision=d.revision, label="Loop the whole song", edits=[{"op":"loop","start":0,"end":length,"enabled":True}])
    baseline = d.query("project")
    assert baseline == {**stock, "loop_start": 0, "loop_end": length, "looping": True}
    print(f'Project {digest(stock)}. {length/4:.0f} bars, {bpm:.0f} BPM, {length*60/bpm:.6f} seconds/lap.')
    print(f'Playing {N} x {PERIOD}s. Per pass: keyboard, a guarded MCP master proposal, A/B listens and live switching, alternating Discard and Keep/Undo, mixer pan and fader drags with hand Undo, Grid, back to piano roll.')
    table = stack.enter_context((ROOT/"target"/(TAG+".tsv")).open("w", newline=""))
    rows = csv.writer(table, delimiter="\t")
    rows.writerow(["elapsed_s","beat","lap","phase_ms","status_ms","panel","side","held","peak","cpu_s","rss_MiB","anon_MiB","fd","threads"])
    d.key("space")
    d.wait(lambda s: s["transport"]["playing"] and max(s["transport"]["master_peak"]) > .005)
    origin = None
    samples = []
    settles = []
    windows = []
    laps = 0
    previous = None
    levels = []
    def sample():
        global previous, origin, laps
        left = clock()
        s = d.status()
        right = clock()
        t = (left + right) / 2
        tr = s["transport"]
        assert tr["playing"] and not tr["recording"] and not tr["held"] and not tr["audio_take"]
        assert tr["silent"] and s["bpm"] == bpm and s["looping"] and s["loop_start"] == 0 and s["loop_end"] == length
        assert not s["dragging"] and not s.get("editing_dialog")
        assert d.server.poll() is None and d.app.poll() is None
        beat = tr["beat"]
        if previous is not None and beat < previous - length * .5:
            laps += 1
            print("Loop boundary", laps, "at sample", len(samples), flush=True)
        previous = beat
        unwrapped = (laps * length + beat) * 60 / bpm
        if origin is None:
            origin = (t, unwrapped)
        elapsed = t - origin[0]
        phase = 1000 * (unwrapped - origin[1] - elapsed)
        row = stats(pid)
        row.update(elapsed=elapsed, beat=beat, phase=phase, reply=1000*(right-left), panel=s["selection"]["panel"], peak=max(tr["master_peak"]))
        samples.append(row)
        rows.writerow([f"{elapsed:.5f}", f"{beat:.6f}",laps,f"{phase:.3f}",f'{row["reply"]:.3f}',row["panel"],(s["variation"] or {}).get("side","-"),tr["held"],f'{row["peak"]:.6f}',f'{row["cpu"]:.3f}',f'{row["rss"]:.2f}',f'{row["anon"]:.2f}',row["fd"],row["threads"]])
        return row
    def seek_time(second):
        time.sleep(max(0, origin[0] + second - clock()))
    def panel(name):
        d.wait(lambda state: state["selection"]["panel"] == name)
    def restored():
        state = d.status()
        assert state["transport"]["playing"] and state["variation"] is None and not state["dragging"]
        assert d.query("project") == baseline
    def hand_undo():
        rev = d.revision
        d.key("ctrl+z")
        d.wait(lambda s:d.revision == rev + 1 and s["redo"] is not None)
        restored()
    row = sample()
    damage_counts = []
    draws()
    for i in range(N):
        first = row
        window = []
        for second in range(60):
            seek_time((i + second/60) * PERIOD)
            if second == 1:
                d.x("keydown","a","keydown","d","keydown","g")
                d.wait(lambda s:s["transport"]["held"]==3)
                time.sleep(.12)
                d.x("keydown","Control_L","keyup","a","keyup","Control_L","keyup","d","keyup","g")
                d.wait(lambda s:not s["transport"]["held"])
            if second == 5:
                inspected = monitor.call("inspect")
                assert inspected["revision"] == d.revision and not inspected["data"]["variation"]
                proposal = monitor.call("propose", if_revision=inspected["revision"],label=f"Back the master off {i+1}",edits=[{"op":"master","gain":.55}])
                assert proposal["data"]["side"] == "b"
                rev = proposal["revision"]
            if second == 8:
                pair = [monitor.call("listen", if_revision=rev, side=side, start=0, beats=4)["data"]["analysis"] for side in ("a","b")]
                assert pair[0]["rms_dbfs"] > pair[1]["rms_dbfs"] + 2.5 and all(p["clipped_samples"] == 0 for p in pair)
                levels.append(tuple(p["rms_dbfs"] for p in pair))
            if second in (11,15,18):
                choice = "b" if second == 15 else "a"
                result = monitor.call("compare", side=choice)
                assert result["revision"] == rev and d.status()["variation"]["side"] == choice
            if second == 20:
                if i%2:
                    monitor.call("keep",if_revision=rev)
                    d.wait(lambda s:s["variation"] is None and abs(s["master"]-.55)<.001)
                    hand_undo()
                else:
                    monitor.call("discard",if_revision=rev)
                    restored()
            if second == 23:
                d.click(238,488)
                panel("mix")
            if second in (25,33):
                rev = d.revision
                d.drag(*((52,557,87,557) if second==25 else (45,632,45,661)))
                d.wait(lambda s:d.revision == rev + 1 and not s["dragging"])
                left = d.query("track",track=1)
                assert left["pan"]>.3 if second==25 else left["gain"]<.5
            if second in (29,37):
                hand_undo()
            if second == 39:
                d.click(65,485)
                panel("notes")
            if second == 42:
                d.key("ctrl+g")
                panel("grid")
            if second == 48:
                monitor.call("select", track=1, clip=2, panel="notes")
                panel("notes")
            if second==55:
                restored()
            if second:
                window.append(sample())
        seek_time((i+1)*PERIOD)
        row = sample()
        window.append(row)
        windows.append(window)
        settles.append(row)
        table.flush()
        damage_counts.append(draws())
        print(f'Cycle {i+1:02}  t={row["elapsed"]:.2f}s  lap={laps} beat={row["beat"]:.4f} phase={row["phase"]:+.2f}ms  CPU={cpu(first,row):.2f}%  RSS={row["rss"]:.2f} anon={row["anon"]:.2f} MiB  FD={row["fd"]} threads={row["threads"]}  A/B={levels[-1]} dBFS  restored, no keys held',flush=True)
    restored()
    print("Playing XDamage raw-rectangle events per cycle (not FPS):", damage_counts)
    assert all(n > 0 for n in damage_counts)
    d.query("stop")
    d.wait(lambda s:not s["transport"]["playing"] and s["transport"]["beat"] == 0)
    d.key("ctrl+z")
    final = d.wait(lambda s:not s["looping"] and not s["dirty"])
    assert d.query("project") == stock and final["variation"] is None and not final["transport"]["held"]
    assert monitor.call("inspect")["revision"] == d.revision
    print(f'{len(samples)} transport samples over {row["elapsed"]:.3f}s, {laps} wraps. CPU average {cpu(samples[0],row):.2f}% of a core; status p50/p95/max {summary([s["reply"] for s in samples])} ms.')
    print(f'Clock error vs monotonic time: last {row["phase"]:+.3f} ms, max abs {max(abs(s["phase"]) for s in samples):.3f} ms, first/last 30-sample medians {statistics.median(s["phase"] for s in samples[:30]):+.3f}/{statistics.median(s["phase"] for s in samples[-30:]):+.3f} ms. Includes CLI and UI sampling jitter.')
    print(f'Playing RSS range {min(s["rss"] for s in samples):.2f}–{max(s["rss"] for s in samples):.2f} MiB; high-water {row["high"]:.2f} MiB. Settled cycle 2 to last RSS delta {row["rss"]-settles[1]["rss"]:+.2f} MiB; anon delta {row["anon"]-settles[1]["anon"]:+.2f} MiB.')
    print(f'{monitor.calls} successful MCP tool calls on one connection; A/B RMS readings {set(levels)}; restored exact stock hash {digest(d.query("project"))}.')
    time.sleep(1 if FAST else 8)
    draws()
    settle = stats(pid)
    idle = [settle]
    for i in range(2 if FAST else 6):
        time.sleep(IDLE)
        next_sample = stats(pid)
        print(f'Idle {i+1}: {cpu(idle[-1],next_sample):.2f}% of a core, RSS {next_sample["rss"]:.2f} MiB, anon {next_sample["anon"]:.2f} MiB, FD {next_sample["fd"]}, threads {next_sample["threads"]}',flush=True)
        idle.append(next_sample)
    print("Settled idle XDamage raw-rectangle events:", draws())
    end = d.status()
    tr = end["transport"]
    print(f'Idle, no IPC polling for {idle[-1]["t"]-settle["t"]:.2f}s: {cpu(settle,idle[-1]):.2f}% CPU. Peak {tr["master_peak"]}, held {tr["held"]}, beat {tr["beat"]}, playing {tr["playing"]}, dirty {end["dirty"]}, variation {end["variation"]}.')
    assert not tr["playing"] and not tr["held"] and tr["beat"] == 0 and not end["dirty"] and end["variation"] is None and not end["dragging"]
    assert len(set(levels)) == 1 and (FAST or laps == 5)
    assert FAST or max(tr["master_peak"]) < .0001
    print("PASS; this exercises the silent clock and the visible studio, not physical audio latency or a hardware route.")
