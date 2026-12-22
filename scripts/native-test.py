#!/usr/bin/env python3
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import secrets
import shutil
import subprocess as sp
import tempfile
import time


def run(args, env, **kwargs):
    return sp.run(args, env=env, check=True, capture_output=True, text=True, timeout=20, **kwargs).stdout


def stop(proc):
    if proc.poll() is not None:
        return
    proc.terminate()
    try:
        proc.wait(timeout=3)
    except sp.TimeoutExpired:
        proc.kill()
        proc.wait()


def wait_for(read, acceptable=bool, seconds=10):
    end = time.monotonic() + seconds
    last = None
    while time.monotonic() < end:
        last = read()
        if acceptable(last):
            return last
        time.sleep(0.035)
    raise RuntimeError(f"Timed out waiting for {read}: {str(last)[:550]}")


def isolated_env(folder):
    env = os.environ.copy()
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "WAYLAND_SOCKET", "SWAYSOCK", "I3SOCK",
                "XDG_SESSION_ID", "DESKTOP_STARTUP_ID", "XDG_ACTIVATION_TOKEN", "AT_SPI_BUS_ADDRESS"):
        env.pop(key, None)
    home = folder / "home"
    home.mkdir(mode=0o700, exist_ok=True)
    env.update(
        HOME=str(home),
        CADENCE_SOCKET=str(folder / "control.sock"),
        CADENCE_HOME=str(folder / "music"),
        XDG_RUNTIME_DIR=str(folder),
        XDG_CONFIG_HOME=str(folder / "config"),
        XDG_CACHE_HOME=str(folder / "cache"),
        XDG_DATA_HOME=str(folder / "data"),
        XDG_STATE_HOME=str(folder / "state"),
        DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(folder / "bus"),
        PULSE_SERVER="unix:" + str(folder / "pulse"),
        PIPEWIRE_REMOTE=str(folder / "pw"),
        LP_NUM_THREADS="2",
        NO_AT_BRIDGE="1",
    )
    icd = Path("/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json")
    if icd.is_file():
        env["VK_ICD_FILENAMES"] = str(icd)
        env["VK_DRIVER_FILES"] = str(icd)
    return env


class Desktop:
    def __init__(self, executable, folder, out, stack, wayland=False):
        self.exe = str(executable.resolve())
        self.folder = folder
        self.out = out
        self.stack = stack
        self.env = isolated_env(folder)
        self.wayland = wayland
        self.log = stack.enter_context((out / "desktop.log").open("a"))
        if wayland:
            self.env.update(WAYLAND_DISPLAY="wayland-test", XDG_SESSION_TYPE="wayland")
            self.server = self.spawn(["weston", "--backend=headless", "--socket=wayland-test",
                                      "--width=1440", "--height=920", "--idle-time=0", "--no-config",
                                      "--renderer=pixman", "--shell=kiosk"])
            wait_for(lambda: (folder / "wayland-test").is_socket())
        else:
            display = ":" + str(5000 + secrets.randbelow(50000))
            auth = folder / "authority"
            auth.touch(mode=0o600)
            self.env.update(DISPLAY=display, XAUTHORITY=str(auth), XDG_SESSION_TYPE="x11")
            cookie = secrets.token_hex(16)
            run(["xauth", "-f", str(auth), "-q"], self.env,
                input=f"add {display} MIT-MAGIC-COOKIE-1 {cookie}\n")
            self.server = self.spawn(["Xvfb", display, "-auth", str(auth), "-nolisten", "tcp",
                                      "-screen", "0", "1920x1200x24", "-dpi", "96", "-noreset"])
            wait_for(lambda: self.x("getdisplaygeometry", optional=True), lambda v: v == "1920 1200")

    def spawn(self, args):
        proc = sp.Popen(args, env=self.env, stdin=sp.DEVNULL, stdout=self.log, stderr=self.log)
        self.stack.callback(stop, proc)
        return proc

    def x(self, *args, optional=False):
        assert not self.wayland and self.server.poll() is None
        try:
            return run(["xdotool", *map(str, args)], self.env).strip()
        except sp.CalledProcessError:
            if not optional:
                raise

    def launch(self, *extra):
        assert self.server.poll() is None
        start = time.monotonic()
        self.app = self.spawn([self.exe, "--silent", *extra])
        if not self.wayland:
            ids = wait_for(lambda: self.x("search", "--onlyvisible", "--name", "Cadence", optional=True))
            self.window = int(ids.splitlines()[-1])
            self.x("windowfocus", "--sync", self.window)
            assert int(self.x("getwindowfocus")) == self.window
            print("Visible window %.0f ms" % ((time.monotonic() - start) * 1000))
            print(self.x("getwindowgeometry", self.window))
        wait_for(lambda: Path(self.env["CADENCE_SOCKET"]).is_socket())
        state = self.status()
        assert state["transport"]["silent"]
        print("Live IPC %.0f ms" % ((time.monotonic() - start) * 1000), state["name"])
        return state

    def query(self, op, revision=None, **args):
        packet = {"command": {"op": op, **args}}
        if revision is not None:
            packet["if_revision"] = revision
        response = json.loads(run([self.exe, "ctl", json.dumps(packet)], self.env))
        assert response["ok"], response.get("error")
        self.revision = response["revision"]
        return response["data"]

    def status(self):
        return self.query("status")

    def wait(self, predicate):
        return wait_for(self.status, predicate, 5)

    def key(self, *keys):
        self.x("key", "--delay", 45, *keys)

    def click(self, x, y, button=1):
        self.x("mousemove", "--window", self.window, x, y, "click", button)

    def drag(self, x, y, end_x, end_y, button=1):
        self.x("mousemove", "--window", self.window, x, y, "mousedown", button)
        for step in range(1, 7):
            self.x("mousemove", "--window", self.window, round(x + (end_x-x)*step/6), round(y + (end_y-y)*step/6))
            time.sleep(0.04)
        self.x("mouseup", button)

    def shot(self, name):
        assert not self.wayland and self.server.poll() is None
        time.sleep(0.38)
        path = self.out / (name + ".png")
        run(["magick", "import", "-silent", "-window", str(self.window), str(path)], self.env)
        return path

    def resize(self, width, height):
        self.x("windowsize", "--sync", self.window, width, height)
        time.sleep(0.15)


def smoke(d):
    d.launch()
    if d.wayland:
        d.query("play")
        d.wait(lambda s: s["transport"]["beat"] > 0.4)
        d.query("stop")
        return
    d.shot("studio")
    d.key("space")
    d.wait(lambda s: s["transport"]["beat"] > 0.4 and s["transport"]["playing"])
    d.shot("playing")
    d.key("space")
    d.wait(lambda s: not s["transport"]["playing"])
    d.key("ctrl+o")
    d.shot("songbook")
    d.key("Escape")
    d.key("ctrl+n")
    d.wait(lambda s: s["name"] == "Untitled")
    d.shot("blank")
    d.resize(720, 560)
    d.shot("narrow")


def main():
    parser = argparse.ArgumentParser(description="Cadence private native desktop verification")
    parser.add_argument("binary", type=Path, nargs="?", default=Path("target/debug/cadence"))
    parser.add_argument("--output", type=Path, default=Path("target/native"))
    parser.add_argument("--wayland", action="store_true")
    args = parser.parse_args()
    assert args.binary.is_file()
    required = ["weston"] if args.wayland else ["Xvfb", "xdotool", "xauth", "magick"]
    for tool in required:
        if not shutil.which(tool):
            raise RuntimeError(f"Install {tool} before running this test")
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="cad-native-") as tmp, ExitStack() as stack:
        desk = Desktop(args.binary, Path(tmp), args.output, stack, args.wayland)
        smoke(desk)
    print("Private native workstation: OK")


if __name__ == "__main__":
    main()
