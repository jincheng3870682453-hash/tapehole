"""tapehole: turn a Python program into a standalone executable.

    python -m tapehole build app.py           build the executable
    python -m tapehole analyze app.py         show what was thrown away
    python -m tapehole run app.py             record it and run it here

"""
import argparse
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.path.join(ROOT, "engine")

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import style               # noqa: E402


def inputs_for(target, given):
    """The sample values for the recording run."""
    if given:
        return given
    guess = os.path.splitext(target)[0] + ".inputs.json"
    if os.path.exists(guess):
        return guess
    raise SystemExit(
        "no sample values found. Put them in %s or pass --inputs."
        % os.path.basename(guess))


def cmd_build(args):
    cmd = [sys.executable, os.path.join(ROOT, "scripts", "build.py"),
           "--target", args.target,
           "--inputs", inputs_for(args.target, args.inputs),
           "--func", args.func]
    if args.out:
        cmd += ["--out", args.out]
    return subprocess.call(cmd, cwd=ROOT)


def cmd_analyze(args):
    cmd = [sys.executable, os.path.join(ROOT, "tapehole", "analyze.py"),
           "--target", args.target,
           "--func", args.func,
           "--inputs", inputs_for(args.target, args.inputs)]
    return subprocess.call(cmd, cwd=ROOT)


def cmd_run(args):
    """Record the program and run it here, without building anything."""
    tape = os.path.join(ROOT, "tape.txt")
    cmd = [sys.executable, os.path.join(ROOT, "tapehole", "recorder.py"),
           "--target", args.target,
           "--func", args.func,
           "--inputs", inputs_for(args.target, args.inputs),
           "--out", tape]
    if subprocess.call(cmd, cwd=ROOT) != 0:
        return 1
    built = os.path.join(ENGINE, "target", "release", "tapehole")
    if sys.platform == "win32":
        built += ".exe"
    if not os.path.exists(built):
        style.bad("the engine is not built yet")
        style.under("run: cargo build --release in engine/")
        return 1
    return subprocess.call([built, tape])


def main(argv=None):
    ap = argparse.ArgumentParser(
        prog="tapehole",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        description="Turn a Python program into a standalone executable.",
        epilog=(
            "The sample values for the recording run go in a file next to\n"
            "the program, named after it: demo.py needs demo.inputs.json.\n"
            "They do not limit what the finished executable accepts.\n"
        ))
    sub = ap.add_subparsers(dest="what")

    for name, fn, helptext in [
            ("build", cmd_build, "build a standalone executable"),
            ("analyze", cmd_analyze, "show what was thrown away"),
            ("run", cmd_run, "record the program and run it here")]:
        p = sub.add_parser(name, help=helptext)
        p.add_argument("target", help="the Python file")
        p.add_argument("--func", default="run", help="the function to record")
        p.add_argument("--inputs", default=None,
                       help="sample values for the recording run")
        p.add_argument("--out", default=None, help="where to put the executable")
        p.set_defaults(fn=fn)

    args = ap.parse_args(argv)
    if not getattr(args, "fn", None):
        ap.print_help()
        return 1
    return args.fn(args) or 0


if __name__ == "__main__":
    raise SystemExit(main())
