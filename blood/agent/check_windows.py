#!/usr/bin/env python3
"""Check exact run-in, range batching and invalidation on a stock mix."""

import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time


def check(exe, root):
    env = dict(os.environ, CADENCE_HOME=str(root), XDG_RUNTIME_DIR=str(root),
               CADENCE_SOCKET=str(root / "studio.sock"))
    (root / "projects").mkdir()
    fixture = Path(__file__).resolve().parents[1] / "catalog/assets/produced-downshift.cadence"
    shutil.copyfile(fixture, root / "projects/test.cadence")

    def call(op, ok=True, **kw):
        cmd = json.dumps(dict(op=op, **kw))
        run = subprocess.run([exe, "ctl", "-"], env=env, input=cmd, text=True,
                             capture_output=True, timeout=120)
        assert run.stdout, run.stderr
        reply = json.loads(run.stdout)
        assert reply["ok"] == ok, str(reply)[:400]
        return reply

    def bounce(a, b, tail="exact", rate=48000):
        result = call("export", name="Test", format="wav", sample_rate=rate, overwrite=True,
                      range="custom", start=a, end=b, tail=tail, if_revision=revision)["data"]
        return Path(result["path"]).read_bytes(), result["bounce"]

    app = subprocess.Popen([exe, "--serve", "--silent", "--blank"], env=env,
                           stdin=subprocess.DEVNULL)
    try:
        for _ in range(200):
            if (root / "studio.sock").exists():
                break
            time.sleep(.05)
        revision = call("open", name="test", if_revision=call("inspect")["revision"])["revision"]
        spans = [dict(start=a, end=b) for a, b in [(32, 38), (38, 44), (53, 57), (62, 66), (69, 75)]]
        for invalid in ([], spans[::-1], [spans[0]] * 2, [dict(start=1, end=200)], [None], [[]]):
            call("listen", False, ranges=invalid)
        for opts in (dict(audio=True), dict(exact=False), dict(start=1), dict(tail="release")):
            call("listen", False, ranges=spans, **opts)
        call("listen", False, max_seconds=601)
        call("listen", False, max_seconds=.000015)
        call("listen", False, max_seconds=17, audio=True)
        multi = call("listen", ranges=spans, section_beats=2)["data"]
        assert multi["resumed_frame"] == 0 and len(multi["analyses"]) == len(spans)
        for spec, analysis in zip(spans, multi["analyses"], strict=True):
            one = call("listen", exact=True, range="custom", section_beats=2, **spec)["data"]
            assert one["analysis"] == analysis and analysis["from_origin"]
            assert 0 < one["resumed_frame"] <= analysis["start_frame"]
        print("Five windows match separate exact passes including strips, sections and gain reduction.")
        release, _ = bounce(50, 56, "release")
        whole, _ = bounce(0, 96)
        excerpt, info = bounce(50, 90)
        i = 44 + info["start_frame"] * 6
        assert excerpt[44:] == whole[i:i + info["frames"] * 6]
        preview = call("listen", start=50, beats=40, exact=True, audio=True, stereo=True,
                       max_seconds=16)["data"]
        assert preview["resumed_frame"] == info["start_frame"]
        assert base64.b64decode(preview["wav_base64"]) == excerpt
        assert not preview["analysis"]["truncated"] and preview["analysis"]["frames"] > 576000
        assert call("listen", start=50, beats=40)["data"]["analysis"]["truncated"]
        bounce(1, 2, rate=44100)
        assert bounce(50, 56, "release")[0] == release
        print("Warm PCM24 and extended preview match the full print. Release agrees after rate change.")
        edit = call("edit", label="Test trim", if_revision=revision,
                    edits=[dict(op="track", track=1, trim_db=-9)])
        revision = edit["revision"]
        cold = call("listen", start=50, beats=4, exact=True)["data"]
        assert cold["resumed_frame"] == 0
        changed, _ = bounce(50, 90)
        assert changed != excerpt
        revision = call("undo", if_revision=revision)["revision"]
        assert bounce(50, 90)[0] == excerpt
        print("Changing trim invalidated the checkpoint. Undo restored the exact excerpt.")
    finally:
        app.terminate()
        app.wait(timeout=10)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp))
