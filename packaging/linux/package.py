#!/usr/bin/env python3
"""Build a relocatable Cadence archive from trusted source on Ubuntu 24.04."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import tarfile
import tempfile


TARGET = "x86_64-unknown-linux-gnu"
HERE = Path(__file__).resolve().parent


def output(*cmd):
    return sp.check_output(cmd, text=True).strip()


def unpack(path, scratch):
    if path.is_dir():
        return path
    root = scratch / "src"
    with tarfile.open(path, "r:gz") as archive:
        for member in archive:
            name = Path(member.name)
            if (name.is_absolute() or ".." in name.parts
                    or not (member.isfile() or member.isdir())):
                raise ValueError(f"Unexpected archive entry: {name}")
            member.mtime = None
        archive.extractall(root, filter="data")
    roots = [p for p in [root, *root.iterdir()] if (p / "Cargo.lock").is_file()]
    if len(roots) != 1:
        raise ValueError("Expected one locked workspace at root or one level down")
    return roots[0]


def notices(packages, dest):
    dest.mkdir()
    docs = Path(output("rustc", "--print", "sysroot")) / "share/doc/rust"
    shutil.copyfile(docs / "COPYRIGHT-library.html", dest / "Rust-library.html")
    dirs = {p["name"]: Path(p["manifest_path"]).parent for p in packages}
    rune = dirs["rune"].parents[1]
    files = [
        "LICENSE", "THIRD_PARTY_NOTICES.md", "crates/rune-a11y/THIRD_PARTY_NOTICES.md",
        "crates/rune-text-fonts/assets/Inter-LICENSE.txt",
        "crates/rune-text-fonts/assets/IBMPlexMono-LICENSE.txt",
        "crates/rune-svg/LICENSE-BSD-3-CLAUSE",
    ]
    parts = ["Third-party components (including build and test dependencies).\n"
             "These notices do not license Cadence itself."]
    interfaces = Path("crates/clap/vst3")
    parts.extend((interfaces / f).read_text().strip()
                 for f in ("README.md", "pluginterfaces/LICENSE.txt"))
    for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
        source = p["source"]
        if not source:
            continue
        name, version = p["name"], p["version"]
        parts.append(f"{name} {version} — {p['license']}")
        if source.startswith("git+https://github.com/anomalyco/rune?"):
            if name == "rune":
                parts.append(source)
            continue
        if not source.startswith("registry+"):
            raise ValueError(f"Review notices for {name}")
        if p["license"] == "MPL-2.0":
            parts.append("Unmodified MPL-2.0 component. Obtain the corresponding source at\n"
                         f"https://crates.io/api/v1/crates/{name}/{version}/download")
        crate = Path(p["manifest_path"]).parent
        texts = sorted(f for f in crate.iterdir() if f.is_file() and re.match(
            r"license|copyright|copying|notice|unlicense", f.name, re.I))
        if name == "midly":
            texts.append(dirs["memchr"] / "UNLICENSE")
        if name == "dasp_sample":
            texts.append(docs / "licenses/Apache-2.0.txt")
        if name == "crc-catalog":
            texts.extend(sorted((crate / "LICENSES").glob("*.txt")))
        if not texts:
            raise ValueError(f"Review missing license text for {name}")
        parts.extend(f.read_text().strip() for f in texts)
    parts.extend(f"Rune: {f}\n\n{(rune / f).read_text().strip()}" for f in files)
    vendor = dirs["cadence-stretch"] / "vendor"
    for name, path in [("Stretch", vendor), ("Linear", vendor / "signalsmith-linear")]:
        parts.append(f"Signalsmith {name}\n\n{(path / 'LICENSE.txt').read_text().strip()}")
    (dest / "Third-party.txt").write_text("\n\n".join(parts) + "\n")


def stage_skill(src, stage):
    src = src.resolve()
    for name in ["SKILL.md", "START.md", "references/five-past.md", "references/extensions.md", "references/arranging.md", "references/scores.md"]:
        relative = Path("skills/cadence") / name
        source = src / relative
        if not source.is_file() or source.resolve() != source:
            raise ValueError(f"Expected a regular file in bundled skill: {relative}")
        dest = stage / relative
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)


def build(args, scratch):
    src = unpack(args.source, scratch)
    os.chdir(src)
    if f"host: {TARGET}" not in output("rustc", "-vV"):
        raise ValueError(f"Use a native {TARGET} build host")
    if not args.source.is_dir():
        cache = Path(os.getenv("XDG_CACHE_HOME", Path.home() / ".cache"))
        os.environ.setdefault("CARGO_TARGET_DIR", str(cache / "cadence-linux"))
    lock = hashlib.sha256(Path("Cargo.lock").read_bytes()).hexdigest()
    sp.run(["cargo", "build", "--locked", "--release", "-p", "cadence"], check=True)
    meta = json.loads(output("cargo", "metadata", "--locked", "--offline",
                             "--format-version", "1", "--filter-platform", TARGET))
    version = next(p["version"] for p in meta["packages"] if p["name"] == "cadence")
    stage = scratch / "Cadence"
    stage.mkdir()
    exe = stage / "cadence"
    shutil.copyfile(Path(meta["target_directory"]) / "release/cadence", exe)
    sp.run(["strip", "--strip-unneeded", exe], check=True)
    exe.chmod(0o755)
    dynamic = output("readelf", "-dW", exe)
    if "RPATH" in dynamic or "RUNPATH" in dynamic:
        raise ValueError("Unexpected runtime search path")
    needed = re.findall(r"Shared library: \[(.*?)\]", dynamic)
    if not needed or any("/" in n for n in needed):
        raise ValueError(f"Check linkage: {needed}")
    versions = re.findall(r"GLIBC_([0-9.]+)", output("readelf", "-VW", exe))
    glibc = max(versions, key=lambda v: tuple(map(int, v.split("."))))
    icon = args.icon or src / "crates/studio/assets/cadence.png"
    if args.icon or icon.is_file():
        if icon.suffix.lower() not in (".png", ".svg"):
            raise ValueError("Supply a PNG or SVG application icon")
        shutil.copyfile(icon, stage / ("Cadence" + icon.suffix.lower()))
    for name in ["LICENSE", "LICENSE.txt", "LICENSE.md", "NOTICE", "NOTICE.md"]:
        if Path(name).is_file():
            shutil.copyfile(name, stage / name)
    stage_skill(src, stage)
    notices(meta["packages"], stage / "Notices")
    info = (f"Cadence {version} · {args.label} · {TARGET}\n"
            f"GLIBC symbols through {glibc} · ELF dependencies: {', '.join(needed)}\n"
            f"{output('rustc', '--version')}\nCargo.lock SHA-256: {lock}\n")
    print(info)
    (stage / "Start Here.txt").write_text((HERE / "start.txt").read_text() + "\n" + info)
    base = f"Cadence-{version}-{args.label}-linux-x86_64.tar.gz"
    args.out.mkdir(exist_ok=True, parents=True)
    package = args.out / base
    with package.open("wb") as f:
        sp.run(["tar", "--sort=name", "--owner=0", "--group=0", "--numeric-owner",
                "--mode=u+rwX,go+rX,go-w", "--mtime=@0", "-czf", "-", "Cadence"],
               cwd=scratch, stdout=f, check=True)
    checksum = f"{hashlib.sha256(package.read_bytes()).hexdigest()}  {base}\n"
    package.with_name(base + ".sha256").write_text(checksum)
    print(checksum, end="")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="trusted workspace directory or .tar.gz")
    parser.add_argument("out", type=Path, help="destination directory")
    parser.add_argument("--label", required=True, help="source revision or build ID")
    parser.add_argument("--icon", type=Path)
    args = parser.parse_args()
    if not re.fullmatch(r"[a-zA-Z0-9._-]+", args.label):
        parser.error("invalid label")
    for key in ("source", "out", "icon"):
        if getattr(args, key):
            setattr(args, key, getattr(args, key).resolve())
    with tempfile.TemporaryDirectory(prefix="cadence-linux-") as temp:
        build(args, Path(temp))
