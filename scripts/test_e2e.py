#!/usr/bin/env python3
"""End-to-end test: record a program, build it, run it, compare with Python.

The point of this test is the promise tapehole makes:
  * one executable, no interpreter runtime needed
  * the same executable accepts different input
  * the output matches the original program byte for byte
  * bad input is stopped by the gate in front of the input hole
  * the type at a hole can be changed without recording again
"""
import json
import os
import subprocess
import sys
import tempfile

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

# Small programs that use lists, one thing at a time.
LIST_CONSTANTS = """def run():
    x = [1, 2, 3]
    print(x)
    print(x[0])
    print(len(x))
    x.append(4)
    print(x)
    total = 0
    for v in x:
        total = total + v
    print(total)
    return total


if __name__ == "__main__":
    run()
"""

LIST_TYPED = """def run():
    n = int(input("n = "))
    x = [n, n * 2]
    print(x)
    print(x[0])
    print(len(x))
    total = 0
    for v in x:
        total = total + v
    print(total)
    return total


if __name__ == "__main__":
    run()
"""

LIST_ITEM = """def run():
    n = int(input("n = "))
    i = int(input("i = "))
    x = [1, 2, 3]
    x[i] = n
    print(x)
    print(x[i])
    print(len(x))
    return x


if __name__ == "__main__":
    run()
"""


BRANCH_MERGE = """def run():
    n = int(input("n = "))
    if n > 0:
        x = 5
    else:
        x = 7
    y = x + 1
    print(y)


if __name__ == "__main__":
    run()
"""

COND_VALUE = """def run():
    n = int(input("n = "))
    x = 1 if n > 0 else 2
    print(x)


if __name__ == "__main__":
    run()
"""


LANGUAGE = """def run():
    name = input("name = ")
    n = int(input("n = "))
    print(f"hello {name}, you said {n}")
    print(name.upper())
    print(not n)
    print(n > 0 and n < 100)
    print(abs(-n))
    print("yes" if n > 0 else "no")
    print(sorted([3, 1, 2]))
    print(n in [1, 2, 3])
    print(name.replace("a", "A"))
    return name


if __name__ == "__main__":
    run()
"""


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, **kw)


def run_exe(exe, stdin_text, cwd, extra_args=()):
    """Run the executable with exact bytes on stdin (no shell, no BOM)."""
    data = stdin_text.encode("utf-8")
    proc = subprocess.run([exe] + list(extra_args), input=data,
                          capture_output=True, cwd=cwd)
    return proc.returncode, proc.stdout, proc.stderr


def run_python(script, stdin_text, cwd):
    data = stdin_text.encode("utf-8")
    proc = subprocess.run([sys.executable, script], input=data, capture_output=True, cwd=cwd)
    return proc.returncode, proc.stdout, proc.stderr


def build_program(source, name, samples):
    """Write a small program and build an executable out of it."""
    work = tempfile.mkdtemp(prefix="tapehole-e2e-")
    path = os.path.join(work, name + ".py")
    with open(path, "w", encoding="utf-8") as f:
        f.write(source)
    inputs = os.path.join(work, name + ".inputs.json")
    with open(inputs, "w", encoding="utf-8") as f:
        f.write(json.dumps(samples))
    proc = sh([sys.executable, os.path.join(ROOT, "scripts", "build.py"),
               "--target", path,
               "--inputs", inputs,
               "--out", os.path.join(ROOT, "dist", "tapehole_" + name)],
              cwd=ROOT)
    exe = os.path.join(ROOT, "dist", "tapehole_" + name)
    if sys.platform == "win32":
        exe += ".exe"
    return path, exe, proc


def check_same(exe, script, stdin_text, label, failures):
    """The executable has to say exactly what the original program says."""
    ec, eo, _ = run_exe(exe, stdin_text, ROOT)
    pc, po, _ = run_python(script, stdin_text, ROOT)
    if ec != pc or eo != po:
        failures.append("%s: exe=%r py=%r" % (label, eo, po))
        print("    FAIL %s" % label)
        return False
    shown = eo.decode("utf-8", "replace").strip().replace("\n", " | ")
    print("    ok   %s -> %s" % (label, shown))
    return True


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
            failures.append("case %s: the gate did not report the block" % label)
            print("    FAIL %s (no gate message)" % label)
        else:
            print("    ok   %s blocked (exit 2)" % label)

    print("checking the hole types are listed")
    ec, eo, _ = run_exe(exe, "", ROOT, extra_args=["--show-types"])
    listing = eo.decode("utf-8", "replace")
    if ec != 0 or "hole 1: int" not in listing:
        failures.append("--show-types did not report the holes: %r" % listing)
        print("    FAIL --show-types -> %r" % listing)
    else:
        print("    ok   holes listed")

    print("checking that a hole type can be changed without recording again")
    table = os.path.join(ROOT, "dist", "types_test.txt")
    with open(table, "w", encoding="utf-8") as f:
        f.write("# make hole 1 a float instead of an int\n1 float\n")
    # the same executable, a different type at hole 1, no re-recording
    ec, eo, err = run_exe(exe, "bob\n2.5\n1.5\n", ROOT, extra_args=["--types", table])
    if ec != 0:
        failures.append("the type override did not run: exit=%d err=%r" % (ec, err))
        print("    FAIL type override exit=%d" % ec)
    elif b"7.5" not in eo:
        failures.append("the type override produced %r, expected 7.5" % eo)
        print("    FAIL type override -> %r" % eo)
    else:
        print("    ok   hole 1 accepted a decimal after the override")
    os.remove(table)

    print("checking that a branch and a loop follow the answer")
    # The same executable, a different answer at the hole: which branch the
    # program takes and how many times the loop runs must follow the answer.
    branch = os.path.join(ROOT, "examples", "branch.py")
    proc = sh([sys.executable, os.path.join(ROOT, "scripts", "build.py"),
               "--target", branch,
               "--inputs", os.path.join(ROOT, "examples", "branch.inputs.json"),
               "--out", os.path.join(ROOT, "dist", "tapehole_branch")],
              cwd=ROOT)
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout.decode("utf-8", "replace"))
        sys.stderr.write(proc.stderr.decode("utf-8", "replace"))
        raise SystemExit("the build of the branch example failed")

    bexe = os.path.join(ROOT, "dist", "tapehole_branch")
    if sys.platform == "win32":
        bexe += ".exe"

    for n in ["0", "1", "3", "10", "11", "25"]:
        stdin_text = n + "\n"
        ec, eo, _ = run_exe(bexe, stdin_text, ROOT)
        pc, po, _ = run_python(branch, stdin_text, ROOT)
        label = "n=%s" % n
        if ec != pc or eo != po:
            failures.append("branch %s: exe=%r py=%r" % (label, eo, po))
            print("    FAIL %s" % label)
        else:
            shown = eo.decode("utf-8", "replace").strip().replace("\n", " | ")
            print("    ok   %s -> %s" % (label, shown))

    print("checking that a for loop follows the answer")
    # A for loop over a range: the number of rounds is decided when it runs.
    forloop = os.path.join(ROOT, "examples", "forloop.py")
    proc = sh([sys.executable, os.path.join(ROOT, "scripts", "build.py"),
               "--target", forloop,
               "--inputs", os.path.join(ROOT, "examples", "forloop.inputs.json"),
               "--out", os.path.join(ROOT, "dist", "tapehole_forloop")],
              cwd=ROOT)
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout.decode("utf-8", "replace"))
        sys.stderr.write(proc.stderr.decode("utf-8", "replace"))
        raise SystemExit("the build of the for loop example failed")

    fexe = os.path.join(ROOT, "dist", "tapehole_forloop")
    if sys.platform == "win32":
        fexe += ".exe"

    for n in ["0", "1", "3", "7", "25"]:
        stdin_text = n + "\n"
        ec, eo, _ = run_exe(fexe, stdin_text, ROOT)
        pc, po, _ = run_python(forloop, stdin_text, ROOT)
        label = "n=%s" % n
        if ec != pc or eo != po:
            failures.append("for loop %s: exe=%r py=%r" % (label, eo, po))
            print("    FAIL %s" % label)
        else:
            shown = eo.decode("utf-8", "replace").strip().replace("\n", " | ")
            print("    ok   %s -> %s" % (label, shown))

    print("checking that a program with functions follows the answer")
    # A program that calls a function, and one that calls itself.
    funcs = os.path.join(ROOT, "examples", "functions.py")
    proc = sh([sys.executable, os.path.join(ROOT, "scripts", "build.py"),
               "--target", funcs,
               "--inputs", os.path.join(ROOT, "examples", "functions.inputs.json"),
               "--out", os.path.join(ROOT, "dist", "tapehole_functions")],
              cwd=ROOT)
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout.decode("utf-8", "replace"))
        sys.stderr.write(proc.stderr.decode("utf-8", "replace"))
        raise SystemExit("the build of the functions example failed")

    fexe2 = os.path.join(ROOT, "dist", "tapehole_functions")
    if sys.platform == "win32":
        fexe2 += ".exe"

    for n in ["0", "1", "5", "10"]:
        stdin_text = n + "\n"
        ec, eo, _ = run_exe(fexe2, stdin_text, ROOT)
        pc, po, _ = run_python(funcs, stdin_text, ROOT)
        label = "n=%s" % n
        if ec != pc or eo != po:
            failures.append("functions %s: exe=%r py=%r" % (label, eo, po))
            print("    FAIL %s" % label)
        else:
            shown = eo.decode("utf-8", "replace").strip().replace("\n", " | ")
            print("    ok   %s -> %s" % (label, shown))

    print("checking that a program with lists follows the answer")
    # A list of constants, a list made from what the human typed, an item
    # written and read back, the length of a list, an item added to the end,
    # and a loop over a list.
    lists = os.path.join(ROOT, "examples", "lists.py")
    proc = sh([sys.executable, os.path.join(ROOT, "scripts", "build.py"),
               "--target", lists,
               "--inputs", os.path.join(ROOT, "examples", "lists.inputs.json"),
               "--out", os.path.join(ROOT, "dist", "tapehole_lists")],
              cwd=ROOT)
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout.decode("utf-8", "replace"))
        sys.stderr.write(proc.stderr.decode("utf-8", "replace"))
        raise SystemExit("the build of the lists example failed")

    lexe = os.path.join(ROOT, "dist", "tapehole_lists")
    if sys.platform == "win32":
        lexe += ".exe"

    for n in ["0", "3", "7", "-4"]:
        check_same(lexe, lists, n + "\n", "lists n=%s" % n, failures)

    print("checking a list of constants")
    # A list that is written down once: read it back, take its length,
    # add to it, and walk over it.
    path, exe, proc = build_program(LIST_CONSTANTS, "list_consts", [])
    if proc.returncode != 0:
        failures.append("a program with a list of constants could not be recorded")
        print("    FAIL a list of constants could not be recorded")
    else:
        check_same(exe, path, "", "list of constants", failures)

    print("checking a list made from what the human typed")
    # The same executable, a different answer at the hole: the list and
    # everything that comes out of it have to follow the answer.
    path, exe, proc = build_program(LIST_TYPED, "list_typed", ["3"])
    if proc.returncode != 0:
        failures.append("a program with a list of typed values could not be recorded")
        print("    FAIL a list of typed values could not be recorded")
    else:
        for n in ["0", "3", "7", "-4"]:
            check_same(exe, path, n + "\n", "typed list n=%s" % n, failures)

    print("checking an item written into a list and read back")
    # x[i] = v, and then x[i] again: the value that was written has to
    # be the one that is read.
    path, exe, proc = build_program(LIST_ITEM, "list_item", ["3", "1"])
    if proc.returncode != 0:
        failures.append("a program that writes into a list could not be recorded")
        print("    FAIL writing into a list could not be recorded")
    else:
        for case in [("3", "1"), ("5", "0"), ("7", "2")]:
            stdin_text = "\n".join(case) + "\n"
            check_same(exe, path, stdin_text,
                       "item %s at %s" % (case[0], case[1]), failures)

    print("checking that a value from a branch follows the answer")
    # A variable that is given one value on one side of a branch and
    # another value on the other side: the value that comes out of it
    # has to be the one the branch that ran gave it.
    path, exe, proc = build_program(BRANCH_MERGE, "branch_merge", ["3"])
    if proc.returncode != 0:
        failures.append("a program with a branch could not be recorded")
        print("    FAIL a program with a branch could not be recorded")
    else:
        for n in ["-4", "0", "3", "9"]:
            check_same(exe, path, n + chr(10), "branch n=%s" % n, failures)

    print("checking that a value chosen by a condition follows the answer")
    # The same executable, a different answer at the hole: which value
    # the condition picks has to follow the answer.
    path, exe, proc = build_program(COND_VALUE, "cond_value", ["3"])
    if proc.returncode != 0:
        failures.append("a program with a condition could not be recorded")
        print("    FAIL a program with a condition could not be recorded")
    else:
        for n in ["-4", "0", "3", "9"]:
            check_same(exe, path, n + chr(10), "condition n=%s" % n, failures)

    print("checking that the words of a program follow the answer")
    # Text, f-strings, not, and, a condition that picks a value, a
    # method on a text, a few functions, and looking in a list.
    path, exe, proc = build_program(LANGUAGE, "language", ["bob", "3"])
    if proc.returncode != 0:
        failures.append("a program with words in it could not be recorded")
        print("    FAIL a program with words in it could not be recorded")
    else:
        for case in [("bob", "3"), ("amy", "-1"), ("zed", "100")]:
            stdin_text = chr(10).join(case) + chr(10)
            check_same(exe, path, stdin_text,
                       "words %s/%s" % (case[0], case[1]), failures)

    print("checking a program with a lot of constants")
    # A program with more than 255 different constants needs the
    # EXTENDED_ARG instruction. The recorder has to see past it, or the
    # program cannot be recorded at all.
    work = tempfile.mkdtemp(prefix="tapehole-e2e-")
    big = os.path.join(work, "big.py")
    nothing = os.path.join(work, "nothing.json")
    with open(nothing, "w", encoding="utf-8") as f:
        f.write("[]")
    lines = ["def run():", "    total = 0"]
    for i in range(300):
        lines.append("    total = total + %d" % (i + 1))
    lines.append('    print("total =", total)')
    lines.append("    return total")
    lines.append("")
    lines.append('if __name__ == "__main__":')
    lines.append("    run()")
    with open(big, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    proc = sh([sys.executable, os.path.join(ROOT, "scripts", "build.py"),
               "--target", big,
               "--inputs", nothing,
               "--out", os.path.join(ROOT, "dist", "tapehole_bigconsts")],
              cwd=ROOT)
    if proc.returncode != 0:
        failures.append("a program with 300 constants could not be recorded")
        print("    FAIL 300 constants could not be recorded")
    else:
        bigexe = os.path.join(ROOT, "dist", "tapehole_bigconsts")
        if sys.platform == "win32":
            bigexe += ".exe"
        ec, eo, _ = run_exe(bigexe, "", ROOT)
        pc, po, _ = run_python(big, "", ROOT)
        if ec != pc or eo != po:
            failures.append("300 constants: exe=%r py=%r" % (eo, po))
            print("    FAIL 300 constants gave a different answer")
        else:
            print("    ok   300 constants -> %s"
                  % eo.decode("utf-8", "replace").strip())

    print("checking the command line")
    proc = sh([sys.executable, "-m", "tapehole", "analyze",
               os.path.join(ROOT, "examples", "demo.py")], cwd=ROOT)
    report = proc.stdout.decode("utf-8", "replace")
    if proc.returncode != 0:
        failures.append("tapehole analyze failed")
        print("    FAIL analyze")
    elif "the tape that comes out is" not in report:
        failures.append("tapehole analyze did not report: %r" % report)
        print("    FAIL analyze said nothing useful")
    else:
        print("    ok   analyze reports what was thrown away")

    print("checking that the executable carries no interpreter runtime")
    for name in (exe, bexe, fexe):
        with open(name, "rb") as f:
            blob = f.read()
        for needle in FORBIDDEN:
            if needle in blob:
                failures.append("%s contains %r" % (name, needle))
                print("    FAIL %s contains %r" % (name, needle))
            else:
                print("    ok   %s has no %r" % (os.path.basename(name), needle))

    print("")
    if failures:
        print("%d FAILURE(S)" % len(failures))
        for f in failures:
            print("  - %s" % f)
        raise SystemExit(1)
    print("all end-to-end checks passed")


if __name__ == "__main__":
    main()
