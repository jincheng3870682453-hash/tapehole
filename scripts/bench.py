#!/usr/bin/env python3
"""Measure the finished executable against the original Python.

Three loads, because they come out differently and all matter:

  small    a script that asks a question and does a little work. Starting
           up and talking to the person dominate.
  tight    a while loop with millions of rounds. The instructions dominate.
  forloop  a for loop with millions of rounds. It is written down in a
           different shape, so it is measured on its own.

Usage:
    python scripts/bench.py
"""
import os
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.path.join(ROOT, "engine", "target", "release", "tapehole")
if sys.platform == "win32":
    ENGINE += ".exe"

WHILE_PROGRAM = """
def run():
    n = int(input("n = "))
    total = 0
    k = 0
    while k < n:
        total = total + k
        k = k + 1
    print("sum =", total)
    return total


if __name__ == "__main__":
    run()
"""

FOR_PROGRAM = """
def run():
    n = int(input("n = "))
    total = 0
    for i in range(n):
        total = total + i
    print("sum =", total)
    return total


if __name__ == "__main__":
    run()
"""

LOADS = [
    ("small", WHILE_PROGRAM, 2000),
    ("tight", WHILE_PROGRAM, 20000000),
    ("forloop", FOR_PROGRAM, 20000000),
]


def best(cmd, data, reps=3):
    """The quickest of a few runs."""
    times = []
    out = ""
    for _ in range(reps):
        start = time.perf_counter()
        proc = subprocess.run(cmd, input=data, capture_output=True)
        times.append(time.perf_counter() - start)
        out = proc.stdout.decode("utf-8", "replace").strip()
    return min(times), out


def main():
    if not os.path.exists(ENGINE):
        print("build the engine first: cargo build --release in engine/")
        raise SystemExit(1)
    work = tempfile.mkdtemp(prefix="tapehole-bench-")
    source = os.path.join(work, "bench.py")
    tape = os.path.join(work, "bench.tape.txt")
    samples = os.path.join(work, "bench.inputs.json")

    print("%-7s %-11s %10s %10s %8s  %s" % ("load", "rounds", "python",
                                           "tapehole", "faster", "same answer"))
    for name, program, rounds in LOADS:
        with open(source, "w", encoding="utf-8") as f:
            f.write(program)
        with open(samples, "w", encoding="utf-8") as f:
            f.write("[\"%d\"]" % rounds)
        subprocess.run([sys.executable, os.path.join(ROOT, "tapehole", "recorder.py"),
                        "--target", source, "--inputs", samples, "--out", tape],
                       cwd=ROOT, capture_output=True, check=True)
        data = ("%d\n" % rounds).encode("utf-8")
        py_time, py_out = best([sys.executable, source], data)
        ex_time, ex_out = best([ENGINE, tape], data)
        print("%-7s %-11d %9.3fs %9.3fs %7.2fx  %s" % (
            name, rounds, py_time, ex_time, py_time / ex_time,
            "yes" if py_out == ex_out else "NO"))


if __name__ == "__main__":
    main()
