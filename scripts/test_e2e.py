#!/usr/bin/env python3
"""End-to-end test: record a program, build it, run it, compare with Python.

The point of this test is the promise tapehole makes:
  * one executable, no interpreter runtime needed
  * the same executable accepts different input
  * the output matches the original program byte for byte
  * bad input is stopped by the interceptor
"""
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# Strings that would betray an embedded interpreter runtime.
FORBIDDEN = (
    b"python",
    b"Python",
    b"PYTHONHOME",
    b"PYTHONPATH",
    b"libpython",
    b"python3",
    b"site-packages",
    b"cpython",
)


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, **kw)


def run_exe(exe, stdin_text, cwd):
    """Run the executable with exact bytes on stdin (no shell, no BOM)."""
    data = stdin_text.encode("utf-8")
    proc = subprocess.run([exe], input=data, capture_output=True, cwd=cwd)
    return proc.returncode, proc.stdout, proc.stderr


def run_python(script, stdin_text, cwd):
    data = stdin_text.encode("utf-8")
    proc = subprocess.run([sys.executable, script], input=data, capture_output=True, cwd=cwd)
    return proc.returncode, proc.stdout, proc.stderr


def main():
    failures = []

    print("building the demo executable")
    proc = sh([sys.executable, os.path.join(ROOT, "scripts", "build.py"),
               "--target", os.path.join(ROOT, "examples", "demo.py"),
               "--inputs", os.path.join(ROOT, "examples", "demo.inputs.json"),
               "--out", os.path.join(ROOT, "dist", "tapehole")],
              cwd=ROOT)
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout.decode("utf-8", "replace"))
        sys.stderr.write(proc.stderr.decode("utf-8", "replace"))
        raise SystemExit("the build failed")

    exe = os.path.join(ROOT, "dist", "tapehole")
    if sys.platform == "win32":
        exe += ".exe"
    demo = os.path.join(ROOT, "examples", "demo.py")

    cases = [
        ("bob", "3", "1.5"),
        ("amy", "7", "2.25"),
        ("zed", "1", "0.5"),
        ("Li Lei", "4", "10.0"),
    ]

    print("checking that one executable gives the same result as the original")
    for case in cases:
        stdin_text = "\n".join(case) + "\n"
        ec, eo, _ = run_exe(exe, stdin_text, ROOT)
        pc, po, _ = run_python(demo, stdin_text, ROOT)
        label = "/".join(case)
        if ec != pc or eo != po:
            failures.append("case %s: exe=%r py=%r" % (label, eo, po))
            print("    FAIL %s" % label)
        else:
            shown = eo.decode("utf-8", "replace").strip().replace("\n", " | ")
            print("    ok   %s -> %s" % (label, shown))

    print("checking that the interceptor stops bad input")
    bad = [("bob", "3", "abc"), ("bob", "x", "1.5"), ("bob", "3", "2.5.7")]
    for case in bad:
        stdin_text = "\n".join(case) + "\n"
        ec, _, err = run_exe(exe, stdin_text, ROOT)
        label = "/".join(case)
        if ec != 2:
            failures.append("case %s: expected exit 2, got %d" % (label, ec))
            print("    FAIL %s (exit %d)" % (label, ec))
        elif b"interceptor" not in err:
            failures.append("case %s: the interceptor did not report the block" % label)
            print("    FAIL %s (no interceptor message)" % label)
        else:
            print("    ok   %s blocked (exit 2)" % label)

    print("checking that the executable carries no interpreter runtime")
    with open(exe, "rb") as f:
        blob = f.read()
    for needle in FORBIDDEN:
        if needle in blob:
            failures.append("the executable contains %r" % needle)
            print("    FAIL contains %r" % needle)
        else:
            print("    ok   no %r" % needle)

    print("")
    if failures:
        print("%d FAILURE(S)" % len(failures))
        for f in failures:
            print("  - %s" % f)
        raise SystemExit(1)
    print("all end-to-end checks passed")


if __name__ == "__main__":
    main()
