#!/usr/bin/env python3
import os
import hashlib
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import wave


def inspect(path, captured=False):
    with wave.open(str(path)) as audio:
        frames = audio.getnframes()
        assert audio.getparams()[:3] == (2, 3, 48000)
        assert frames > 0 and path.stat().st_size == 44 + frames * 6
        digest = hashlib.sha256()
        heard = False
        while block := audio.readframes(4096):
            if captured:
                assert block == bytes.fromhex("0000200100a0") * (len(block) // 6)
            heard |= any(block)
            digest.update(block)
        assert heard
        print(f"{path.name}: {frames} frames stereo PCM24 at 48000 Hz, data {digest.hexdigest()}")


out = Path(sys.argv[1]).resolve()
song = Path(sys.argv[2]).resolve()
source = Path(__file__).resolve().with_name("probe.c")
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root / "input.raw").write_bytes(struct.pack("<ff", 0.25, -0.75) * 48000)
    config = root / "asound.conf"
    config.write_text(f'''pcm.monitor {{
        type file
        slave.pcm {{ type null }}
        file "{root}/monitor.raw"
        format "raw"
    }}
    pcm.!default {{
        type file
        slave.pcm {{ type null }}
        file "/dev/null"
        infile "{root}/input.raw"
        format "raw"
    }}
    ''')
    subprocess.run([os.getenv("CC", "cc"), "-O2", "-Wall", "-Wextra", "-I", out, source,
                    "-L", out, "-lcadence_device", "-lcadence_renderer",
                    *sys.argv[3:], "-lasound", "-lm", "-lpthread", "-ldl",
                    "-o", root / "probe"], check=True)
    subprocess.run([root / "probe", song], cwd=root, check=True,
                   env={**os.environ, "ALSA_CONFIG_PATH": str(config)})
    inspect(root / "mix.wav")
    inspect(next(root.glob("take-*.wav")), True)
    with wave.open(str(root / "mix.wav")) as full, wave.open(str(root / "cut.wav")) as cut:
        full.setpos(97)
        assert cut.getnframes() == 557 and full.readframes(557) == cut.readframes(557)
    stream = (root / "monitor.raw").read_bytes()
    peak = 0.0
    for (sample,) in struct.iter_unpack("<f", stream):
        assert math.isfinite(sample) and abs(sample) <= 1
        peak = max(peak, abs(sample))
    assert peak > 0
    print(f"ALSA monitor: {len(stream)//8} stereo frames, peak {peak:.6f}")
