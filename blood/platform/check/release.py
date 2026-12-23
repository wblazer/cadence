#!/usr/bin/env python3
"""Run a packaged folder on clean distributions: X11, playback, shutdown and score round trip."""

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

IMAGES = {
    "ubuntu:24.04": "apt-get update -qq && apt-get install -qqy --no-install-recommends xvfb xdotool x11-utils"
                    " imagemagick mesa-vulkan-drivers libvulkan1 libasound2t64 libfontconfig1 libxkbcommon0"
                    " libxkbcommon-x11-0 libwayland-client0 libxcb-randr0 xkb-data procps jq >/dev/null",
    "debian:13": "apt-get update -qq && apt-get install -qqy --no-install-recommends xvfb xdotool x11-utils"
                 " imagemagick mesa-vulkan-drivers libvulkan1 libasound2t64 libfontconfig1 libxkbcommon0"
                 " libxkbcommon-x11-0 libwayland-client0 libxcb-randr0 xkb-data procps jq >/dev/null",
    "fedora:43": "dnf -qy install --setopt=install_weak_deps=False xorg-x11-server-Xvfb xdotool xwininfo ImageMagick"
                 " mesa-vulkan-drivers vulkan-loader alsa-lib fontconfig libxkbcommon libxkbcommon-x11"
                 " libwayland-client libxcb procps-ng jq >/dev/null",
}

INSIDE = r"""
set -eu
trap 'if [ "$?" != 0 ]; then tail -40 /tmp/log /tmp/xvfb >&2; fi' EXIT
export HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run DISPLAY=:7 CADENCE_BLOOD_SILENT=1
export VK_DRIVER_FILES=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json)
[ -z "${SONG:-}" ] || export CADENCE_BLOOD_PROJECT="$SONG"
mkdir -p $HOME; mkdir -m 700 $XDG_RUNTIME_DIR; cd /tmp
app="/opt/My Music/Cadence-Blood"
if ldd "$app"/cadence* "$app"/lib/* | grep 'not found'; then exit 1; fi
Xvfb :7 -noreset -nolisten tcp -screen 0 1440x900x24 >/tmp/xvfb 2>&1 &
sleep 1
grids=
! grep -q CADENCE_GRID_DSP "$app/Start Here.txt" || grids="blood rust"
for grid in ${grids:-default}; do
if [ "$grid" = rust ]; then export CADENCE_GRID_DSP=rust; fi
"$app/cadence-blood" 2>/tmp/log &
blood=$!
for i in $(seq 100); do
    kill -0 $blood
    window=$(xdotool search --onlyvisible --name Cadence 2>/dev/null | head -1) && [ -n "$window" ] && break
    sleep .2
done
[ -n "$window" ]
for i in $(seq 100); do
    kill -0 $blood
    "$app/cadence" ctl status >/tmp/status 2>/dev/null && break
    sleep .2
done
jq -er '"Engine: " + .data.name' /tmp/status
engine=$(pgrep -P $blood)
[ "$(readlink /proc/$engine/exe)" = "$app/cadence" ]
image=/proof/$NAME-$grid.png
for i in $(seq 40); do
    kill -0 $blood
    import -window "$window" "$image"
    colors=$(identify -format %k "$image")
    [ "$colors" -gt 60 ] && break
    sleep .5
done
[ "$colors" -gt 60 ] || { echo "window looks blank"; exit 1; }
[ -z "$grids" ] || grep -ai "Grid DSP: $grid" /tmp/log
xdotool windowfocus --sync $window key space
sleep 1.5
jq -e '.data.transport | select(.beat > .3) | "Space played to beat \(.beat)"' <("$app/cadence" ctl status)
import -window "$window" "$image"
xdotool key space
xdotool key ctrl+q
wait $blood
for i in $(seq 50); do kill -0 $engine 2>/dev/null || break; sleep .1; done
if kill -0 $engine 2>/dev/null; then echo "engine outlived the window"; exit 1; fi
echo "Window and engine closed"
done
if [ -e "$app/cadence-notation" ] && [ -n "${SONG:-}" ]; then
    "$app/cadence" score export "$SONG" /tmp/Song.score
    "$app/cadence" score check /tmp/Song.score
    "$app/cadence" score build /tmp/Song.score /tmp/Again.cadence
fi
if [ -e "$app/examples/Example.score" ]; then
    install -m 600 "$app/examples/Example.score" "/tmp/My sketch.score"
    "$app/cadence" score check "/tmp/My sketch.score"
    "$app/cadence" score build "/tmp/My sketch.score" "/tmp/My sketch.cadence"
    test -s "$app/skills/cadence/references/scores.md"
fi
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("proof", type=Path)
    parser.add_argument("--song", type=Path, help="needed, with Grid in it, for a --blood-sound package")
    args = parser.parse_args()
    digest = hashlib.sha256(args.package.read_bytes()).hexdigest()
    assert digest == Path(f"{args.package}.sha256").read_text().split()[0]
    print(f"{args.package.name} · SHA-256 {digest}")
    proof = args.proof.resolve()
    proof.mkdir(parents=True, exist_ok=True)
    failed = []
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(["tar", "-xzf", args.package, "-C", folder], check=True)
        Path(folder).chmod(0o755)
        for image, setup in IMAGES.items():
            name = image.replace(":", "-")
            subprocess.run(["docker", "build", "-q", "-t", f"cadence-check-{name}", "-"], check=True, text=True,
                           stdout=subprocess.DEVNULL, input=f"FROM {image}\nRUN {setup}\n")
            print(f"\n{image}", flush=True)
            mounts = ["-v", f"{folder}:/opt/My Music:ro", "-v", f"{proof}:/proof"]
            if args.song:
                mounts += ["-v", f"{args.song.resolve()}:/song.cadence:ro", "-e", "SONG=/song.cadence"]
            result = subprocess.run(["docker", "run", "--rm", "--init", "--network=none", "--read-only",
                                     f"--user={os.getuid()}:{os.getgid()}",
                                     "--tmpfs=/tmp:exec,mode=1777", "-e", f"NAME={name}", *mounts,
                                     f"cadence-check-{name}", "bash", "-c", INSIDE], timeout=300)
            if result.returncode:
                failed.append(image)
    if failed:
        raise SystemExit(f"Failed: {', '.join(failed)}")
    print("\nPassed on", ", ".join(IMAGES))


if __name__ == "__main__":
    main()
