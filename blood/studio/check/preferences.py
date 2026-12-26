#!/usr/bin/env python3
"""Restart the studio on its private editor connection with isolated profiles."""

import json
import os
from pathlib import Path
import sys
import tempfile

from control import Feed


def launch(root, expected, toggle=None, ok=True):
    desk = Feed(Path(sys.argv[1]).resolve(), root, None)
    try:
        prefs = desk.wait(lambda m: m["kind"] in ("preferences", "snapshot"))
        assert prefs["kind"] == "preferences", "No startup preferences before the song"
        assert prefs["status_hints"] is expected, prefs
        if toggle is not None:
            desk.wait(lambda m: m["kind"] == "snapshot")
            before = desk.command("project")
            generation = desk.generation
            desk.send("status_hints", enabled=toggle, ok=ok)
            assert desk.command("project") == before and desk.generation == generation
    finally:
        desk.close()


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as first, tempfile.TemporaryDirectory() as other:
        root = Path(first)
        path = root / "library/preferences.json"
        launch(root, True, False)
        assert json.loads(path.read_bytes())["status_hints"] is False
        assert path.stat().st_mode & 0o077 == 0
        launch(Path(other), True)
        assert not (Path(other) / "library/preferences.json").exists()
        launch(root, False, True)
        launch(root, True)
        path.write_text('{"status_hints":"false","other":42}')
        launch(root, True, False)
        assert json.loads(path.read_bytes()) == {"status_hints": False, "other": 42}
        path.write_text('{"status_hints":false')
        launch(root, True)
        path.unlink()
        outside = Path(other) / "untouched"
        outside.write_text('{"status_hints":false,"untouched":true}')
        path.symlink_to(outside)
        launch(root, True, True, ok=False)
        assert path.is_symlink() and outside.read_text() == '{"status_hints":false,"untouched":true}'
        print("Status hints survive restart, default On, and stay in the profile")
