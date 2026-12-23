#!/usr/bin/env python3
"""Package the Blood desktop, Rust engine and notation helper as one relocatable folder."""

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
platform = Path(__file__).resolve().parent
root = platform.parents[1]
spec = importlib.util.spec_from_file_location("rust_package", root / "packaging/linux/package.py")
rust = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rust)

NATIVE = {"wayland-client", "xkbcommon", "xcb", "xcb-randr", "wgpu_native", "harfbuzz", "fontconfig", "freetype"}
# Shipped beside the app. The rest must match the desktop's own display server, fonts and GPU driver.
BUNDLED = ("libharfbuzz.so.0", "libfreetype.so.6", "libgraphite2.so.3", "libpng16.so.16", "libbrotlidec.so.1",
           "libbrotlicommon.so.1", "libbz2.so.1.0", "libglib-2.0.so.0", "libpcre2-8.so.0")
HOST = re.compile(r"(libc|libm|libdl|libpthread|libgcc_s|libstdc\+\+|libz|libasound|libwayland-client|libxkbcommon"
                  r"|libxcb|libxcb-randr|libfontconfig)\.so\.\d+|ld-linux-x86-64\.so\.2")


def dev(*args, **kwargs):
    subprocess.run([platform / "dev", *args], check=True, **kwargs)


def needed(path):
    return re.findall(r"NEEDED.*\[(.*?)\]", rust.output("readelf", "-dW", path))


def copy_libraries(sdk, lib, notices):
    lib.mkdir()
    shutil.copyfile(sdk / "libs/lib/libwgpu_native.so", lib / "libwgpu_native.so")
    versions = ["wgpu-native 29.0.1.1"]
    for name in BUNDLED:
        source = Path("/usr/lib/x86_64-linux-gnu") / name
        shutil.copyfile(source, lib / name)
        owner = subprocess.run(["dpkg", "-S", source.resolve()], capture_output=True, text=True).stdout.split(":")[0]
        if not owner:
            owner = rust.output("dpkg", "-S", source).split(":")[0]
        shutil.copyfile(f"/usr/share/doc/{owner}/copyright", notices / f"{owner}.txt")
        versions.append(rust.output("dpkg-query", "-W", "-f=${Package} ${Version}", f"{owner}:amd64"))
    for path in lib.iterdir():
        path.chmod(0o755)
        dev("exec", "patchelf", "--set-rpath", "$ORIGIN", path)
    return versions


def verify(stage):
    bundled = {p.name for p in (stage / "lib").iterdir()}
    glibc = (0,)
    for path in [*stage.glob("cadence*"), *(stage / "lib").iterdir()]:
        for name in needed(path):
            if name not in bundled and not HOST.fullmatch(name):
                raise ValueError(f"{path.name} needs unexpected library {name}")
        for version in re.findall(r"GLIBC_([0-9.]+)", rust.output("readelf", "-VW", path)):
            glibc = max(glibc, tuple(map(int, version.split("."))))
    linked = {re.sub(r"^lib|\.so.*", "", name) for name in needed(stage / "cadence-blood")}
    if missing := NATIVE - linked:
        raise ValueError(f"Blood compiled a stub without {', '.join(sorted(missing))}")
    return ".".join(map(str, glibc))


def build_engine(meta, dest, sound):
    env, flags = os.environ.copy(), []
    if sound:
        subprocess.run([platform.parent / "sound/build", sound], check=True)
        env["CADENCE_BLOOD_SOUND"] = str(sound)
        flags = ["--features", "cadence-grid/blood-sound"]
    dev("cargo", "build", "--locked", "--release", "-p", "cadence", *flags, env=env)
    shutil.copyfile(Path(meta["target_directory"]) / "release/cadence", dest)
    if ("cadence_grid_tick_v1" in rust.output("nm", dest)) != bool(sound):
        raise ValueError(f"{dest.name} has the wrong Grid audio kernel")


def build(args, scratch):
    os.chdir(root)
    if args.blood_sound:
        os.environ.setdefault("CARGO_TARGET_DIR", str(root / "target/blood-release"))
    subprocess.run(["cargo", "fetch", "--locked", "--target", rust.TARGET], check=True)
    meta = json.loads(rust.output("cargo", "metadata", "--locked", "--offline", "--format-version", "1",
                                  "--filter-platform", rust.TARGET))
    stage = scratch / "Cadence-Blood"
    notices = stage / "Notices"
    stage.mkdir()
    dev("build", "--release", "cadence.main", "-o", stage / "cadence-blood")
    if (platform.parent / "score/package.blood").is_file():
        dev("build", "--release", "notation.main", "-o", stage / "cadence-notation",
            env={**os.environ, "CADENCE_BLOOD_ONLY": "score"})
    example = platform.parent / "score/Example.score"
    if example.is_file():
        (stage / "examples").mkdir()
        shutil.copyfile(example, stage / "examples/Example.score")
    build_engine(meta, stage / "cadence", scratch / "sound" if args.blood_sound else None)
    for path in stage.glob("cadence*"):
        path.chmod(0o755)
        subprocess.run(["strip", "--strip-unneeded", path], check=True)
    dev("exec", "patchelf", "--set-rpath", "$ORIGIN/lib", stage / "cadence-blood")

    sdk = Path(rust.output(platform / "dev", "path")).parent
    rust.notices(meta["packages"], notices)
    versions = copy_libraries(sdk, stage / "lib", notices)
    for name in ("LICENSE", "THIRD-PARTY-NOTICES.md", "UNICODE-LICENSE.txt"):
        shutil.copyfile(sdk / "tool" / name, notices / f"Blood-{name}")
    for path in (sdk / "notices").iterdir():
        shutil.copyfile(path, notices / path.name)
    shutil.copytree(sdk / "fonts", stage / "fonts")
    shutil.copyfile(root / "crates/studio/assets/cadence.png", stage / "Cadence.png")
    rust.stage_skill(root, stage)

    version = next(p["version"] for p in meta["packages"] if p["name"] == "cadence")
    info = (f"Cadence {version} · Blood desktop · {args.label} · {rust.TARGET}\n"
            f"Needs glibc {verify(stage)} or newer.\nBlood 0.0.19 · {rust.output('rustc', '--version')}\n"
            f"Bundled: {', '.join(dict.fromkeys(versions))}\n")
    start = (platform / "start.txt").read_text()
    if example.is_file():
        start += "\n" + (platform / "start-score.txt").read_text()
    if args.blood_sound:
        start += "\n" + (platform / "start-sound.txt").read_text()
    (stage / "Start Here.txt").write_text(start + "\n" + info)
    subprocess.run(["chmod", "-R", "u+rwX,go+rX,go-w", stage], check=True)
    if example.is_file():
        (stage / "examples/Example.score").chmod(0o444)

    args.out.mkdir(parents=True, exist_ok=True)
    package = args.out / f"Cadence-Blood-{version}-{args.label}-linux-x86_64.tar.gz"
    with package.open("wb") as stream:
        subprocess.run(["tar", "--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--mtime=@0", "-czf", "-",
                        stage.name], cwd=scratch, stdout=stream, check=True)
    digest = hashlib.sha256(package.read_bytes()).hexdigest()
    package.with_name(package.name + ".sha256").write_text(f"{digest}  {package.name}\n")
    print(info + f"{package}\n{package.stat().st_size:,} bytes · SHA-256 {digest}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--label", required=True, help="source revision")
    parser.add_argument("--blood-sound", action="store_true",
                        help="play Grid instruments and effects through Blood (needs blood/sound)")
    args = parser.parse_args()
    args.out = args.out.resolve()
    if not re.fullmatch(r"[a-zA-Z0-9._-]+", args.label):
        parser.error("invalid label")
    with tempfile.TemporaryDirectory(prefix="cadence-blood-") as scratch:
        build(args, Path(scratch))
