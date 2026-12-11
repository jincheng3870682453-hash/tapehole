#!/usr/bin/env python3
"""Build a self-contained tapehole executable.

Usage:
    python scripts/build.py --target examples/demo.py --inputs examples/demo.inputs.json

The script records the target program, embeds the recording into the Rust
engine and produces a single executable that carries its own program inside.
"""
import argparse
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.path.join(ROOT, "engine")


def run(cmd, cwd=None, env=None, check=True):
    proc = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True)
    if check and proc.returncode != 0:
        sys.stderr.write(proc.stdout or "")
        sys.stderr.write(proc.stderr or "")
        raise SystemExit("command failed: %s" % " ".join(cmd))
    return proc


def short_path(path):
    """A path to show the reader. A path on another drive has no relative
    form, so the file name is used instead."""
    try:
        return os.path.relpath(path, ROOT)
    except ValueError:
        return os.path.basename(path)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--target", required=True)
    ap.add_argument("--inputs", required=True)
    ap.add_argument("--func", default="run")
    ap.add_argument("--out", default=None, help="output executable path")
    ap.add_argument("--no-build", action="store_true",
                    help="only record, do not compile")
    args = ap.parse_args()

    target = os.path.abspath(args.target)
    inputs = os.path.abspath(args.inputs)
    tape = os.path.join(ROOT, "tape.txt")

    print("1/3 recording %s" % short_path(target))
    proc = run([sys.executable,
                os.path.join(ROOT, "tapehole", "recorder.py"),
                "--target", target,
                "--func", args.func,
                "--inputs", inputs,
                "--out", tape])
    sys.stderr.write(proc.stderr)

    if args.no_build:
        print("recorded -> %s" % tape)
        return

    print("2/3 compiling the native engine")
    env = dict(os.environ)
    env["TAPEHOLDER_TAPE"] = tape
    env.setdefault("CARGO_NET_OFFLINE", "true")
    run(["cargo", "build", "--release", "--offline"], cwd=ENGINE, env=env)

    built = os.path.join(ENGINE, "target", "release", "tapehole")
    if sys.platform == "win32":
        built += ".exe"
    if not os.path.exists(built):
        raise SystemExit("the compiler did not produce %s" % built)

    out = args.out or os.path.join(ROOT, "dist", "tapehole")
    if sys.platform == "win32" and not out.endswith(".exe"):
        out += ".exe"
    os.makedirs(os.path.dirname(out), exist_ok=True)
    shutil.copy2(built, out)

    size = os.path.getsize(out)
    print("3/3 done")
    print("    %s  (%d KB)" % (short_path(out), round(size / 1024)))


if __name__ == "__main__":
    main()
