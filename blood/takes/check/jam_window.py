#!/usr/bin/env python3
"""Check the packaged Jam transport with real key and pointer events on Xvfb."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


def exercise(app, root):
    song = root / "song.cadence"
    shutil.copyfile(app.parent / "catalog/apricot-radio.cadence", song)
    alsa = root / "alsa.conf"
    alsa.write_text('pcm.!default { type file slave.pcm { type null } file "/dev/null" format "raw" }\n')
    env = dict(os.environ, HOME=str(root), XDG_RUNTIME_DIR=str(root), CADENCE_HOME=str(root / "profile"),
               CADENCE_SOCKET=str(root / "studio.sock"), ALSA_CONFIG_PATH=str(alsa), LP_NUM_THREADS="2")
    env.pop("WAYLAND_DISPLAY", None)
    env.pop("WAYLAND_SOCKET", None)

    def x(*args):
        return subprocess.check_output(["xdotool", *args], env=env, text=True, timeout=15).strip()

    def read(op):
        return json.loads(subprocess.check_output([app, "ctl", op], env=env, timeout=10))["data"]

    def wait(check):
        end = time.monotonic() + 10
        while time.monotonic() < end:
            if check():
                return
            time.sleep(0.04)
        raise AssertionError((read("launcher").get("phase"), read("versions")))

    def phase(name):
        wait(lambda: read("launcher").get("phase") == name)
        time.sleep(0.3)

    def unchanged():
        assert read("project") == project
        assert read("versions") == versions

    window = subprocess.Popen([app, song], env=env)
    try:
        handle = x("search", "--sync", "--onlyvisible", "--name", "Apricot Radio").splitlines()[0]
        x("windowfocus", handle)
        project, versions = read("project"), read("versions")
        assert read("inspect")["length"] == 224
        x("key", "j")
        phase("ready")
        x("mousemove", "250", "76", "click", "1")
        phase("performing")
        wait(lambda: read("launcher")["beat"] > 0.1)
        for target in ("review", "performing", "review", "performing"):
            x("key", "space")
            phase(target)
            unchanged()
        x("mousemove", "285", "213", "click", "1")
        x("key", "space")
        phase("review")
        unchanged()
        x("key", "Escape")
        phase(None)
        x("mousemove", "236", "213", "click", "1")
        wait(lambda: read("inspect")["selection"]["track"] != 1)
        x("key", "space")
        wait(lambda: read("inspect")["transport"]["beat"] > 0.3)
        x("key", "space")
        wait(lambda: not read("inspect")["transport"]["playing"])
        unchanged()
        x("key", "j")
        phase("ready")
        x("key", "1")
        phase("performing")
        x("key", "1")
        phase("review")
        x("key", "ctrl+shift+j")
        unchanged()
        x("key", "ctrl+shift+j")
        phase(None)
        wait(lambda: read("versions")["total"] == versions["total"] + 1)
        assert read("project") != project
        x("mousemove", "1180", "76", "click", "1")
        wait(lambda: read("versions")["current"] == versions["current"])
        assert read("project") == project
        print("Apricot Radio: Space, pad, scene, Escape, clip, explicit write and one-click return passed")
    finally:
        window.terminate()
        window.wait(timeout=10)


if __name__ == "__main__":
    os.umask(0o077)
    if len(sys.argv) == 2:
        subprocess.run(["xvfb-run", "-a", "-s", "-screen 0 1600x1000x24 -nolisten tcp",
                        sys.executable, __file__, sys.argv[1], "--nested"], check=True)
    else:
        with tempfile.TemporaryDirectory() as tmp:
            exercise(Path(sys.argv[1]).resolve(), Path(tmp))
