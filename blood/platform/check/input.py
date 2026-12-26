"""Drive one native window with real X11 or Wayland input and compare the host events."""

import os
from pathlib import Path
import subprocess
import sys
import threading
import time

from PIL import Image

tools = Path(sys.argv[1])
out = Path(sys.argv[2])
wayland = "WAYLAND_DISPLAY" in os.environ
events = []
MOVE, DOWN, UP, SCROLL, KEY, TEXT, KEY_UP, BLUR = 3, 4, 5, 6, 7, 8, 18, 12


def launch(title, log=None):
    proc = subprocess.Popen([tools / "window", title], stdout=subprocess.PIPE, text=True,
                            stderr=(out / f"{title}.log").open("w"), env={**os.environ, "WAYLAND_DEBUG": "client"})

    def read():
        for line in proc.stdout:
            if log is not None:
                log.append(tuple(int(v, 0) for v in line.split()))

    threading.Thread(target=read, daemon=True).start()
    return proc


def shot(path):
    if wayland:
        subprocess.run(["grim", path], check=True)
    else:
        size = subprocess.check_output(["xdotool", "getdisplaygeometry"], text=True).split()
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-video_size", "x".join(size),
                        "-i", os.environ["DISPLAY"], "-frames:v", "1", path], check=True)


BUTTONS = {"left": (1, 272), "middle": (2, 274), "right": (3, 273)}
CODES = {"ctrl": 29, "shift": 42, "a": 30, "k": 37, "z": 44, "Up": 103}

if wayland:
    driver = subprocess.Popen([tools / "input"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    assert driver.stdout.readline() == "ready\n"


def act(op, *args):
    if not wayland:
        name = {"move": "mousemove", "down": "mousedown", "up": "mouseup", "press": "keydown", "release": "keyup"}
        if op == "wheel":
            subprocess.run(["xdotool", "click", str(args[0])], check=True)
        else:
            args = [BUTTONS[args[0]][0]] if op in ("down", "up") else args
            subprocess.run(["xdotool", name[op], *map(str, args)], check=True)
        return
    if op == "move":
        line = ("move", *args)
    elif op in ("down", "up"):
        line = ("button", BUTTONS[args[0]][1], int(op == "down"))
    elif op == "wheel":
        line = ("scroll", args[0] // 6, -15 if args[0] % 2 == 0 else 15)
    elif op in ("notch", "finger"):
        line = (op, *args)
    else:
        line = ("key", CODES[args[0]], int(op == "press"))
    driver.stdin.write("%s %s %s\n" % line)
    driver.stdin.flush()
    assert driver.stdout.readline() == "ok\n"


def step(name, *acts, wait=0.25):
    start = len(events)
    for item in acts:
        time.sleep(item) if isinstance(item, (int, float)) else act(*item)
    time.sleep(wait)
    got = events[start:]
    print(name, got, flush=True)
    return got


def until(what, check):
    for _ in range(200):
        if found := check():
            return found
        time.sleep(0.1)
    raise AssertionError(f"{what} never appeared")


def pick(rows, *kinds):
    return [r for r in rows if r[0] in kinds]


window = launch("check", events)
image = out / ("wayland.png" if wayland else "x11.png")
for _ in range(200):
    time.sleep(0.1)
    shot(image)
    r, g, b = Image.open(image).convert("RGB").getpixel((50, 50))
    if r > 200 and g < 40 and b < 40:
        break
else:
    raise AssertionError("quad 65,536 was not drawn")
if wayland:
    tree = subprocess.check_output(["swaymsg", "-t", "get_tree"], text=True)
    assert '"app_id": "window"' in tree, tree
if not wayland:
    wid = subprocess.check_output(["xdotool", "search", "--name", "^check$"], text=True).split()[0]
    subprocess.run(["xdotool", "windowfocus", "--sync", wid], check=True)

got = step("pointer", ("press", "ctrl"), ("press", "shift"), ("move", 240, 235),
           *((op, b) for b in ("left", "middle", "right") for op in ("down", "up")),
           *(("wheel", n) for n in (4, 5, 6, 7)), ("release", "shift"), ("release", "ctrl"))
assert (MOVE, 3, 3840, 3760) in got
assert [r[:2] for r in pick(got, DOWN, UP)] == [(k, 3 | b << 16) for b in (0, 2, 1) for k in (DOWN, UP)]
wheel = pick(got, SCROLL)
assert all(r[1] == 3 for r in wheel) and len(wheel) == 4
sign = [((r[2] > 0) - (r[2] < 0), (r[3] > 0) - (r[3] < 0)) for r in wheel]
assert sign == [(0, 1), (0, -1), (1, 0), (-1, 0)], sign
if wayland:
    scroll = pick(step("notches and precise input", ("notch", 1, 15), ("notch", -1, -10), ("finger", 0, 0.5)), SCROLL)
    assert scroll == [(SCROLL, 0, 0, -384), (SCROLL, 0, 0, 384), (SCROLL, 1 << 22, 0, -8)], scroll
else:
    assert [r[2] or r[3] for r in wheel] == [384, -384, 384, -384]

got = pick(step("hold", ("press", "a"), 1.2, ("release", "a")), KEY, TEXT, KEY_UP)
assert got[0][:2] == (TEXT, 0) and got[0][3] == ord("a")
assert len(got) > 4 and all(r[0] == TEXT and r[1] == 16 for r in got[1:-1]), "auto-repeat leaked a key-up"
assert got[-1][0] == KEY_UP and got[-1][2] == ord("a")

got = pick(step("shifted", ("press", "shift"), ("press", "a"), ("release", "shift"), ("release", "a")), KEY, TEXT, KEY_UP)
assert [(r[0], r[1], r[2] or r[3]) for r in got] == [(TEXT, 2, ord("A")), (KEY_UP, 0, ord("A"))]

got = pick(step("chord", ("press", "ctrl"), ("press", "k"), ("release", "ctrl"), ("release", "k")), KEY, TEXT, KEY_UP)
assert [r[:3] for r in got] == [(KEY, 1, ord("k")), (KEY_UP, 0, ord("k"))]

got = pick(step("two keys", ("press", "Up"), ("press", "a"), ("release", "Up"), ("release", "a")), KEY, TEXT, KEY_UP)
assert [(r[0], r[2] or r[3]) for r in got] == [(KEY, 0xF700), (TEXT, ord("a")), (KEY_UP, 0xF700), (KEY_UP, ord("a"))]

if wayland:
    trace = out / "check.log"
    act("move", 600, 300)
    for i, shape in enumerate(("1", "4", "9", "26", "27")):
        act("move", 64 + 128 * i, 300)
        until(f"cursor shape {shape}", lambda: [line.split(", ")[-1].rstrip(")") for line in
              trace.read_text().splitlines() if "set_shape" in line][-1] == shape)
    print("cursors: compositor asked for all five shapes")
else:
    looks = []
    for i in range(5):
        step(f"cursor {i}", ("move", 64 + 128 * i, 300))
        shot(out / "cursor.png")
        looks.append(Image.open(out / "cursor.png").crop((44 + 128 * i, 280, 84 + 128 * i, 320)).tobytes())
    assert len(set(looks)) == 5, "cursor shapes look the same"

start = len(events)
act("press", "z")
other = launch("other")
if wayland:
    until("second window", lambda: pick(events[start:], BLUR))
else:
    find = ["xdotool", "search", "--name", "^other$"]
    wid = until("second window", lambda: subprocess.run(find, capture_output=True, text=True).stdout.split())[0]
    subprocess.run(["xdotool", "windowfocus", "--sync", wid], check=True)
time.sleep(0.3)
act("release", "z")
time.sleep(0.2)
got = events[start:]
print("focus loss", got)
ups = pick(got, KEY_UP)
assert [r[2] for r in ups] == [ord("z")], ups
assert [r[0] for r in got[-2:]] == [KEY_UP, BLUR]
assert window.poll() is None and other.poll() is None
window.terminate()
other.terminate()
print("Passed:", "Wayland" if wayland else "X11")
