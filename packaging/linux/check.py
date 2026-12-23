#!/usr/bin/env python3
"""Verify the package offline on Ubuntu 24.04, outside the source tree."""

import base64
from contextlib import contextmanager
import hashlib
import io
import json
import os
from pathlib import Path
import statistics
import subprocess as sp
import sys
import tarfile
import tempfile
import time
import wave


APP = "/opt/My Music/Cadence/cadence"
OUT = Path("/proof")
clock = time.perf_counter


def sandbox(archive, proof):
    sha = hashlib.sha256(archive.read_bytes()).hexdigest()
    assert sha == Path(str(archive) + ".sha256").read_text().split()[0]
    print(f"{archive.name} · {archive.stat().st_size:,} bytes · SHA-256 {sha}", flush=True)
    proof.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        with tarfile.open(archive) as package:
            assert all(m.isdir() or m.isfile() for m in package)
            package.extractall(folder, filter="data")
        cmd = ["bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv"]
        for name in ["bin", "lib", "lib64", "share", "libexec"]:
            cmd.extend(["--ro-bind", f"/usr/{name}", f"/usr/{name}"])
        for name in ["bin", "lib", "lib64"]:
            cmd.extend(["--symlink", f"usr/{name}", f"/{name}"])
        for name in ["passwd", "group", "ld.so.cache", "fonts", "X11", "vulkan", "alsa"]:
            cmd.extend(["--ro-bind-try", f"/etc/{name}", f"/etc/{name}"])
        sp.run([*cmd, "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp",
                "--ro-bind", folder, "/opt/My Music", "--bind", proof, OUT,
                "--ro-bind", Path(__file__).resolve(), "/check.py",
                "--setenv", "PATH", "/usr/bin:/bin", "--setenv", "LANG", "C.UTF-8",
                "--setenv", "HOME", "/tmp/New Musician", "--setenv", "XDG_RUNTIME_DIR", "/tmp/run",
                "--dir", "/tmp/Other folder", "--chdir", "/tmp/Other folder",
                "--", "/usr/bin/python3", "-u", "/check.py"], check=True, timeout=180)


def ctl(*args):
    reply = json.loads(sp.check_output([APP, "ctl", *args], timeout=60))
    assert reply["ok"], reply
    return reply["data"]


@contextmanager
def child(*args, env=None):
    with (OUT / "native.log").open("a") as log:
        p = sp.Popen(args, env=env, stdout=log, stderr=log, stdin=sp.DEVNULL)
        try:
            yield p
        finally:
            p.terminate()
            try:
                p.wait(timeout=3)
            except sp.TimeoutExpired:
                p.kill()
                p.wait()


def ready(p, fn):
    until = clock() + 15
    while p.poll() is None and clock() < until:
        if result := fn():
            return result
        time.sleep(.01)
    raise RuntimeError(f"Not ready: {p.args!r} (exit {p.poll()}); see native.log")


def status():
    probe = sp.run([APP, "ctl", "status"], capture_output=True, timeout=5)
    if probe.returncode == 0:
        return json.loads(probe.stdout)["data"]


def desktop(wayland, no_driver=False):
    from PIL import ImageGrab

    env = dict(os.environ)
    if no_driver:
        env["VK_DRIVER_FILES"] = "/tmp/no-vulkan-icd.json"
    if wayland:
        env.update(WAYLAND_DISPLAY="wayland-private", XDG_SESSION_TYPE="wayland")
        server = ["weston", "--backend=headless", "--renderer=pixman", "--shell=kiosk",
                  "--socket=wayland-private", "--width=1440", "--height=920", "--no-config"]
        probe = Path(env["XDG_RUNTIME_DIR"], "wayland-private").is_socket
    else:
        env.update(DISPLAY=":82", XDG_SESSION_TYPE="x11")
        server = ["Xvfb", ":82", "-nolisten", "tcp", "-screen", "0", "1440x920x24", "-noreset"]
        probe = lambda: sp.run(["xdpyinfo"], env=env, capture_output=True).returncode == 0
    with child(*server, env=env) as display:
        ready(display, probe)
        start = clock()
        with child(APP, env=env) as app:
            s = ready(app, status)
            mode = "no Vulkan ICD" if no_driver else "default"
            print(f"{server[0]} ({mode}) · no arguments → ctl status {(clock()-start)*1000:.1f} ms",
                  s["name"], "device:", s["transport"]["device"])
            assert s["transport"]["device"] is None
            if not wayland:
                def x(*args):
                    return sp.run(["xdotool", *args], env=env, capture_output=True,
                                  text=True, timeout=4).stdout.strip()
                window = ready(app, lambda: x("search", "--onlyvisible", "--name", "Cadence"))
                x("windowfocus", "--sync", window)
                assert x("getwindowfocus") == window
                time.sleep(.5)
                pixels = ImageGrab.grab(xdisplay=env["DISPLAY"])
                assert not pixels.getcolors(100)
                if not no_driver:
                    geometry = dict(line.split("=", 1) for line in
                                    x("getwindowgeometry", "--shell", window).splitlines())
                    left, top, w, h = (int(geometry[k]) for k in ("X", "Y", "WIDTH", "HEIGHT"))
                    pixels.crop((left, top, left+w, top+h)).save(OUT / "first-run.png")
                x("key", "space")
            else:
                ctl("play")
            ready(app, lambda: ctl("status")["transport"]["beat"] > .4)
            ctl("stop")
            print("Transport advanced without a sound device; stop OK")


def wav(data, channels, rate, width):
    with wave.open(io.BytesIO(data)) as f:
        assert (f.getnchannels(), f.getframerate(), f.getsampwidth()) == (channels, rate, width)
        frames = f.getnframes()
        pcm = f.readframes(frames)
        assert len(pcm) == frames * channels * width
        high = memoryview(pcm).cast("b")[width - 1::width]
        peak = max(max(high), -min(high)) / 128
        assert .01 < peak <= 1
        print(f"{channels} ch / {rate} Hz / {8*width} bit · {frames:,} frames · approx peak {peak:.3f}"
              f" · {len(data):,} bytes · SHA-256 {hashlib.sha256(data).hexdigest()}")
        print(f"PCM SHA-256 {hashlib.sha256(pcm).hexdigest()}")
        return frames / rate


def studio():
    skill = Path(APP).parent / "skills/cadence"
    files = {str(p.relative_to(skill)) for p in skill.rglob("*") if p.is_file()}
    assert files == {"SKILL.md", "START.md", "references/five-past.md", "references/extensions.md", "references/arranging.md", "references/scores.md"}, files
    assert all((skill / f).stat().st_size for f in files)
    print("Bundled Cadence skill, setup and example beside the executable: OK")
    home = Path.home() / ".local/share/cadence-studio"
    start = clock()
    with child(APP, "--serve") as app:
        s = ready(app, status)
        print(f"Headless host → ctl status {(clock()-start)*1000:.1f} ms", s["name"])
        assert s["transport"]["silent"]
        latencies = []
        for _ in range(40):
            t = clock()
            assert ctl("status")["name"] == s["name"]
            latencies.append((clock()-t)*1000)
        print(f"40 ctl status subprocesses · p50 {statistics.median(latencies):.2f} ms"
              f" · p95 {sorted(latencies)[37]:.2f} ms")
        calls = [
            ("initialize", {"capabilities": {}, "protocolVersion": "2025-11-25",
                            "clientInfo": {"name": "linux-release-check", "version": "1"}}),
            ("notifications/initialized", {}),
            ("tools/list", {}),
            ("tools/call", {"name": "cadence_listen",
                            "arguments": {"start": 0, "beats": 4, "audio": True}}),
        ]
        request = ""
        for index, (method, params) in enumerate(calls):
            message = dict(jsonrpc="2.0", method=method, params=params)
            if not method.startswith("notifications/"):
                message["id"] = index
            request += json.dumps(message) + "\n"
        result = sp.check_output([APP, "mcp"], input=request, text=True, timeout=20)
        hello, tools, listen = [json.loads(line)["result"] for line in result.splitlines()]
        preview = base64.b64decode(listen["content"][1]["data"], validate=True)
        assert preview == sp.check_output([APP, "ctl", "listen", "start=0", "beats=4", "--wav"])
        print("MCP", hello["protocolVersion"], len(tools["tools"]), "tools · preview = ctl --wav")
        wav(preview, 1, 24000, 2)
        project = ctl("project")
        ctl("save", "name=My song")
        path = home / "projects/My song.cadence"
        assert path.is_file() and json.loads(path.read_bytes())["name"] == s["name"]
        assert home.stat().st_mode & 0o777 == 0o700
        start = clock()
        ctl("export", "name=My mix", "format=wav", "sample_rate=48000")
        elapsed = clock() - start
        seconds = wav((home / "exports/My mix.wav").read_bytes(), 2, 48000, 3)
        print(f"Export {seconds:.3f} s in {elapsed:.3f} s · {seconds/elapsed:.1f}× realtime")
    with child(APP, "--serve") as app:
        ready(app, status)
        revision = json.loads(sp.check_output([APP, "ctl", "inspect"]))["revision"]
        ctl("open", "name=My song", "--if-revision", str(revision))
        assert project == ctl("project")
        print("Scoped save, process restart, reopen and project equality OK")


def guest():
    from PIL import Image

    assert not any(Path(p).exists() for p in ["/dev/snd", "/dev/dri", "/workspace", "/nix"])
    assert not os.access(APP, os.W_OK)
    Path.home().mkdir(mode=0o700)
    Path(os.environ["XDG_RUNTIME_DIR"]).mkdir(mode=0o700)
    (OUT / "native.log").write_text("")
    print("Network namespace isolated; package read-only; no source, device or host home mounted")
    print(sp.check_output(["getconf", "GNU_LIBC_VERSION"], text=True).strip())
    assert b"Cadence" in sp.check_output([APP, "--help"])
    missing = sp.run([APP], capture_output=True, text=True, timeout=10)
    print("No display:", missing.returncode, missing.stderr.strip()[-400:])
    assert missing.returncode == 1 and "panicked" not in missing.stderr
    desktop(False)
    desktop(True)
    desktop(False, no_driver=True)
    studio()
    sp.run([APP, "--silent", "--size", "1280x800", "--scale", "1", "--snap",
            "Studio shot.png", "--settle"], check=True, timeout=30)
    with Image.open("Studio shot.png") as shot:
        assert shot.size == (1280, 800) and not shot.getcolors(100)
    print("Offscreen render 1280×800 to relative path OK")


if __name__ == "__main__":
    if Path(__file__) == Path("/check.py"):
        guest()
    elif len(sys.argv) == 3:
        sandbox(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
    else:
        sys.exit("Usage: check.py ARCHIVE.tar.gz PROOF_DIRECTORY")
