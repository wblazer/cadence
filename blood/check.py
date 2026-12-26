#!/usr/bin/env python3
"""Run every packaged check against a build, one at a time, and refuse to forget one.

From the repository root, with OUT built as blood/studio/README.md describes:

    python3 -B blood/check.py OUT --kit KIT --sessions STUDIO-SESSIONS.zip

KIT is an extracted Linux kit, for the check that drives the real window.
Checks whose inputs are not supplied are reported as skipped, by name. Add
names to run only those, or --list to see them. Logs go to OUT/checks.

--lint only compares this list with the tree. It runs before the unit tests
and fails on a check that is neither run here nor part of one that is.
"""

import argparse
import os
from pathlib import Path
import re
import runpy
import shlex
import shutil
import subprocess
import sys
import tempfile
import time

blood = Path(__file__).resolve().parent
low = "{sessions}/Low Tide/Low Tide.cadence"
glass = "{sessions}/Salt Glass/Salt Glass.cadence"
copper = "{sessions}/Printed instruments/Copper Hour.cadence"
apricot = "{catalog}/apricot-radio.cadence"


def shell(script, *args):
    """Several steps with the SDK's compiler and headers. $1 is the build folder."""
    return ["platform/dev", "exec", "sh", "-ec", script, "sh", "{out}", *args]


CHECKS = {
    "agent": ["agent/check.py", "{exe}"],
    "agent-production": ["agent/check.py", "{exe}", "--production"],
    "agent-editor": ["agent/check.py", "{exe}", low, "{sdk}", glass],
    "agent-windows": ["agent/check_windows.py", "{exe}"],
    "agent-transport": ["agent/check_transport.py", "{exe}", "--long"],
    "imports": ["imports/check.py", "{exe}"],
    "imports-movie": ["imports/check_movie.py", "{exe}"],
    "imports-slice": ["imports/check_slice.py", "{exe}", "{zip}", "--large"],
    "imports-stretch": ["imports/check_stretch.py", "{exe}"],
    "imports-relink": ["imports/check_relink.py", "{exe}"],
    "imports-tune": ["imports/check_tune.py", "{exe}", "--agent", "--sessions", "{zip}"],
    "production": ["studio/check/production.py", "{exe}"],
    "stock": ["studio/check/stock.py", "{exe}"],
    "chains": ["studio/check/chains.py", "{exe}"],
    "trim": ["studio/check/trim.py", "{exe}"],
    "lifecycle": ["studio/check/lifecycle.py", "{exe}"],
    "preferences": ["studio/check/preferences.py", "{exe}"],
    "movement": ["studio/check/movement.py", "{exe}"],
    "passage": ["studio/check/passage.py", "{exe}"],
    "control": ["studio/check/control.py", "{exe}", low],
    "sessions": ["studio/check/sessions.py", "{exe}", "{sessions}"],
    "documents": ["studio/check/documents.py", "{exe}", "{sessions}"],
    "missing": ["studio/check/missing.py", "{exe}", "{sessions}"],
    "racks": ["studio/check/racks.py", "{exe}", low],
    "lossless": ["studio/check/lossless.py", "{exe}", low],
    "score-mix": ["studio/check/score_mix.py", "{exe}", low],
    "scale": ["studio/check/scale.py", "{exe}", low],
    "versions": ["studio/check/versions.py", "{exe}", low],
    "version-audio": ["studio/check/version_audio.py", "{exe}"],
    "model": ["model/check/editor.py", "{exe}", low],
    "linked": ["storage/check/linked.py", "{exe}"],
    "linked-sessions": ["storage/check/linked.py", "{exe}", "{songs}"],
    "offline": ["storage/check/offline.py", "{out}", copper],
    "offline-live": ["storage/check/offline.py", "{out}", copper, "--live"],
    "device": shell('CC=clang "$2" -Bu blood/device/check/run.py "$1" "$3"', sys.executable, low),
    "device-monitor": shell('CC=clang blood/device/check/monitor.sh "$1"'),
    "device-recovery": shell(
        'clang -I "$1" -O2 -ffunction-sections -fdata-sections -Wl,--gc-sections'
        ' blood/device/check/quantum.c -o "$1/quantum"; "$1/quantum"; "$1/quantum" 22; "$1/quantum" 5'),
    "device-continuity": ["device/check/continuity.py", "{exe}"],
    "device-match": ["device/check/match.py", "{exe}"],
    "device-interrupt": ["device/check/interrupt.py", "{exe}", apricot],
    "exports": ["exports/check.py", "{exe}", low],
    "exports-mp3": ["exports/check_mp3.py", "{exe}"],
    "exports-natural": ["exports/check_natural.py", "{exe}"],
    "exports-stems": ["exports/check_stems.py", "{exe}"],
    "takes-stack": ["takes/check/stack.py", "{exe}", glass],
    "takes-punch": ["takes/check/punch.py", "{exe}", glass],
    "takes-recovery": ["takes/check/recovery.py", "{exe}", glass],
    "takes-placement": ["takes/check/placement.py", "{exe}"],
    "jam": ["takes/check/jam.py", "{exe}", low, "{sessions}/Switchyard Live/Switchyard.cadence"],
    "jam-window": ["takes/check/jam_window.py", "{kit}/cadence-native"],
    "phrases": ["phrases/check.py", "{exe}", low],
    "phrases-sessions": ["phrases/sessions.py", "{exe}", "{sessions}"],
    "tools": ["tools/check.py", "{exe}", "{catalog}"],
    "ideas": ["ideas/check.py", "{exe}", "{sessions}"],
    "bounces": ["studio/check/bounces.py", "{exe}", "{sessions}", "{catalog}", "{reference}"],
    "midi": shell(
        'test ! -e /dev/snd || { echo "Run this where there are no sound devices"; exit 1; };'
        ' clang -shared -fPIC blood/midi/check/fixture.c -o "$1/midi-fixture.so";'
        ' "$2" -B blood/midi/check/replay.py "$1/cadence-studio" "$3" "$1/midi-fixture.so"',
        sys.executable, "{sessions}/Tide Wheel/Tide Wheel.cadence"),
    "plugins": shell(
        'clang -std=gnu11 -shared -fPIC blood/plugins/check/calibration.c -o "$1/Calibration.clap";'
        ' clang -std=gnu11 blood/plugins/check/worker.c -o "$1/check-worker";'
        ' "$1/check-worker" "$1/Calibration.clap" "$(sha256sum "$1/Calibration.clap" | cut -d" " -f1)"'
        ' > "$1/check-worker.log"; cat "$1/check-worker.log"; mode=guest;'
        ' if grep -q "without Landlock" "$1/check-worker.log"; then mode=unsupported; fi;'
        ' "$2" -B blood/plugins/check/host.py "$1/cadence-studio" "$1/Calibration.clap" "$mode"', sys.executable),
    "grid": shell(
        'blood/sound/build "$1/grid"; clang -O2 -I "$1/grid" blood/sound/abi_test.c "$1/grid/libcadence_sound.a"'
        ' -lm -lpthread -o "$1/grid/abi_test"; "$1/grid/abi_test"'),
    "renderer": shell(
        'blood/renderer/check "$1"; "$1/check" "$2" 48000 -; "$1/check-live" "$2" 1 -', apricot),
    "renderer-notes": ["renderer/build", "{out}", "--test"],
    "renderer-arc": ["renderer/check_arc.py", "{out}", "{out}"],
    "renderer-continue": ["renderer/check_continue.py", "{out}"],
    "renderer-felt": ["renderer/check_felt.py", "{out}"],
    "renderer-reuse": ["renderer/check_reuse.py", "{out}", "{sessions}/Switchyard Live/Switchyard.cadence",
                       "{sessions}/Tide Wheel/Tide Wheel.cadence"],
    "renderer-trim": ["renderer/check_trim.py", "{out}"],
    "renderer-voices": ["renderer/check_voices.py", "{out}"],
    "mixer": ["renderer/mixer/tests/check.py", "{out}"],
    "mixer-motion": ["renderer/mixer/tests/check_motion.py", "{out}"],
    "space": ["renderer/mixer/space/tests/check.py", "{out}"],
    "percussion": ["renderer/percussion/check.py", "{out}"],
    "window-input": ["platform/dev", "input"],
}
PARTS = {
    "catalog/production.py": "studio/build",
    "check.py": "platform/dev",
    "design_lint.py": "platform/dev",
    "device/check/interrupt.c": "device/check/interrupt.py",
    "device/check/monitor.c": "device/check/monitor.sh",
    "device/check/probe.c": "device/check/run.py",
    "platform/check/input.c": "platform/dev",
    "platform/check/input.py": "platform/dev",
    "platform/check/window.c": "platform/dev",
    "plugins/check/events.blood": "renderer/build",
    "renderer/check.c": "renderer/check",
    "renderer/check_live.c": "renderer/check",
    "renderer/check_reuse.c": "renderer/check_reuse.py",
    "renderer/mixer/space/tests/probe.c": "renderer/mixer/space/tests/check.py",
    "storage/check/offline.blood": "storage/check/offline.py",
    "storage/check/roundtrip.blood": "storage/check/offline.py",
    "takes/check/failure.c": "takes/check/recovery.py",
}
NEEDS = {"kit": "--kit", "sdk": "--mcp-sdk", "reference": "--reference"}


def lint():
    found = set()
    for path in blood.rglob("*"):
        rel = path.relative_to(blood)
        if not path.is_file() or "__pycache__" in rel.parts or "worker" in rel.parts[:-1]:
            continue
        named = path.stem == "check" or path.stem.startswith("check_") or path.stem.endswith("_test")
        if path.suffix == ".py" or (path.suffix in ("", ".sh", ".c", ".blood")
                                   and (named or {"check", "tests"} & set(rel.parts[:-1]))):
            found.add(str(rel))
    words = " ".join(word for command in CHECKS.values() for word in command)
    listed = {word.removeprefix("blood/") for word in words.replace(";", " ").split()} & found
    listed |= {command[0] for command in CHECKS.values()} - {"platform/dev", "renderer/build"}
    problems = [f"{name}: not in blood/check.py, so nothing runs it" for name in found - listed - PARTS.keys()]
    problems += [f"{name}: listed in blood/check.py but not in the tree" for name in (listed | PARTS.keys()) - found]
    problems += [f"{part}: needs {owner}, which is gone" for part, owner in PARTS.items() if not (blood / owner).is_file()]
    modules = runpy.run_path(str(blood / "studio/build"))["modules"]
    for path in blood.rglob("*_tests.blood"):
        rel = path.relative_to(blood)
        if len(rel.parts) > 2 or rel.parent.name not in ("", "score", *modules):
            problems.append(f"{rel}: platform/dev test does not reach it")
    print("\n".join(sorted(problems) + [f"check list: {len(problems)} problem(s)"]))
    return bool(problems)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("out", type=Path, nargs="?", help="folder built by studio/build")
    p.add_argument("names", nargs="*", help="run only these")
    p.add_argument("--kit", type=Path, help="extracted Linux kit")
    p.add_argument("--sessions", type=Path, help="Cadence-0.2.0-Studio-Sessions.zip")
    p.add_argument("--mcp-sdk", type=Path, help="Node prefix containing @modelcontextprotocol/sdk")
    p.add_argument("--reference", type=Path, help="reference hashes for studio/check/bounces.py")
    p.add_argument("--lint", action="store_true")
    p.add_argument("--list", action="store_true")
    args = p.parse_args()
    if args.lint:
        return lint()
    if args.list:
        for name, command in CHECKS.items():
            print(f"{name:18} blood/{shlex.join(command)}")
        return 0
    if not args.out:
        p.error("OUT is required")
    if unknown := set(args.names) - CHECKS.keys():
        p.error(f"no such check: {', '.join(sorted(unknown))}")
    if lint():
        return 1
    out = args.out.resolve()
    catalog = blood / "catalog/assets"
    env = {**os.environ, "CADENCE_CATALOG": str(catalog), "PYTHONDONTWRITEBYTECODE": "1"}
    sdk = Path(subprocess.check_output([blood / "platform/dev", "path"], text=True).strip()).parent
    driver = sdk / "libs/usr/share/vulkan/icd.d/lvp_icd.json"
    if driver.is_file():
        env.setdefault("VK_DRIVER_FILES", str(driver))
    logs = out / "checks"
    logs.mkdir(exist_ok=True)
    results = {}
    with tempfile.TemporaryDirectory(prefix="cadence-sessions-") as tmp:
        places = dict(exe=out / "cadence-studio", out=out, catalog=catalog)
        if args.kit:
            places["kit"] = args.kit.resolve()
        if args.mcp_sdk:
            places["sdk"] = args.mcp_sdk.resolve()
        if args.reference:
            places["reference"] = args.reference.resolve()
        songs = []
        if args.sessions:
            shutil.unpack_archive(args.sessions, tmp)
            places.update(zip=args.sessions.resolve(), sessions=Path(tmp) / "Cadence Sessions")
            songs = sorted(map(str, places["sessions"].rglob("*.cadence")))
        for name in args.names or CHECKS:
            script, *rest = CHECKS[name]
            command = [blood / script] if not script.endswith(".py") else [sys.executable, "-Bu", blood / script]
            if name == "jam-window":
                command = [blood / "platform/dev", "exec", *command]
            try:
                for item in rest:
                    if item == "{songs}":
                        places["sessions"]
                        command += songs
                    else:
                        command.append(re.sub(r"\{(\w+)\}", lambda m: str(places[m[1]]), item))
            except KeyError as missing:
                option = NEEDS.get(missing.args[0], "--sessions")
                results[name] = "SKIP"
                print(f"SKIP {name}: needs {option}", flush=True)
                continue
            start = time.monotonic()
            with (logs / f"{name}.log").open("w") as log:
                code = subprocess.run(command, cwd=blood.parent, env=env, stdin=subprocess.DEVNULL,
                                      stdout=log, stderr=subprocess.STDOUT).returncode
            results[name] = "FAIL" if code else "PASS"
            print(f"{results[name]} {name} · {time.monotonic() - start:.0f}s", flush=True)
            if code:
                print("".join((logs / f"{name}.log").read_text().splitlines(True)[-12:]), flush=True)
    count = list(results.values()).count
    print(f"{count('PASS')} passed, {count('FAIL')} failed, {count('SKIP')} skipped · logs in {logs}")
    return bool(count("FAIL"))


if __name__ == "__main__":
    sys.exit(main())
