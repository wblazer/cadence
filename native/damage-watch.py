import ctypes as c
import os
import select
import sys
from pathlib import Path

folder = Path(os.environ["XDG_RUNTIME_DIR"])
assert folder.name.startswith("cad-session-")
assert os.environ["XAUTHORITY"] == str(folder / "authority")
assert os.environ["DISPLAY"] == os.environ["CADENCE_TEST_DISPLAY"]
x11 = c.CDLL("libX11.so.6")
damage = c.CDLL("libXdamage.so.1")
P, X, I = c.c_void_p, c.c_ulong, c.c_int


def bind(lib, name, result, *args):
    fun = getattr(lib, name)
    fun.argtypes = args
    fun.restype = result
    return fun


d = bind(x11, "XOpenDisplay", P, c.c_char_p)(None)
assert d
fd = bind(x11, "XConnectionNumber", I, P)(d)
event, error = I(), I()
assert bind(damage, "XDamageQueryExtension", I, P, P, P)(d, c.byref(event), c.byref(error))
ident = bind(damage, "XDamageCreate", X, P, X, I)(d, int(sys.argv[1]), 0)
sync = bind(x11, "XSync", I, P, I)
pending = bind(x11, "XPending", I, P)
read = bind(x11, "XNextEvent", I, P, P)
buf = (c.c_long * 24)()
sync(d, 0)
count = 0
print("ready", flush=True)
while True:
    inputs = select.select([0, fd], [], [])[0]
    if 0 in inputs:
        line = sys.stdin.readline()
        if not line:
            break
        sync(d, 0)
    while pending(d):
        read(d, c.byref(buf))
        count += int(c.cast(buf, c.POINTER(I))[0] == event.value)
    if 0 in inputs:
        print(count, flush=True)
        count = 0
bind(damage, "XDamageDestroy", None, P, X)(d, ident)
bind(x11, "XCloseDisplay", I, P)(d)
