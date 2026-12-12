"""Look at a program and say what was thrown away.

The recorder reads the bytecode of the program and writes down only the
instructions that do something. This tool shows the difference: what the
program holds, what really ran, and what did nothing at all.

Usage:
    python tapehole/analyze.py --target prog.py --inputs inputs.json
"""
import argparse
import builtins
import collections
import dis
import io
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mark                 # noqa: E402
import recorder            # noqa: E402
import style               # noqa: E402

# Instructions that do nothing at all. They are there for the interpreter,
# not for the program.
NOTHING = ("RESUME", "PRECALL", "NOP", "COPY_FREE_VARS", "MAKE_CELL")


def trace_run(func, samples):
    """Run the program once and note which instructions really ran."""
    feed = recorder.InputFeed(samples)
    real_input = builtins.input
    builtins.input = lambda prompt="": feed.take(prompt).lstrip("\ufeff")
    ran = collections.Counter()
    mon = sys.monitoring
    tool = 2
    try:
        mon.use_tool_id(tool, "tapehole-analyze")
    except ValueError:
        tool = None

    def on_instr(codeobj, offset):
        ran[offset] += 1

    if tool is not None:
        mon.register_callback(tool, mon.events.INSTRUCTION, on_instr)
        mon.set_local_events(tool, func.__code__, mon.events.INSTRUCTION)
    note = ""
    try:
        with __import__("contextlib").redirect_stdout(io.StringIO()):
            func()
    except Exception as e:                   # noqa: BLE001
        note = "%s: %s" % (type(e).__name__, e)
    finally:
        if tool is not None:
            mon.set_local_events(tool, func.__code__, 0)
        builtins.input = real_input
    return ran, note


def analyze(target, func_name, samples):
    func = recorder.load_target(target, func_name)
    code = func.__code__

    everything = list(dis.get_instructions(code, show_caches=True))
    real = [i for i in everything if i.opname != "CACHE"]
    # every instruction is two bytes; the rest of the bytecode is inline
    # cache, which the interpreter never even looks at
    cache_bytes = len(code.co_code) - 2 * len(real)

    ran, note = trace_run(func, samples)

    reached = set(ran)
    # RESUME marks where a call starts and does not raise an event of its own
    reached |= set(i.offset for i in real if i.opname == "RESUME")
    never = [i for i in real if i.offset not in reached]
    did_nothing = collections.Counter()
    did_something = 0
    for ins in real:
        if ins.offset not in reached:
            continue
        if ins.opname in NOTHING:
            did_nothing[ins.opname] += 1
        else:
            did_something += 1

    prog = recorder.Program(code, getattr(func, "__globals__", {}))
    prog.executed = reached
    try:
        _, _, ops = prog.build()
        tape_ops = len(ops)
    except recorder.RecorderError as e:
        tape_ops = 0
        note = note or str(e)

    return {
        "bytes": len(code.co_code),
        "real": len(real),
        "cache": cache_bytes,
        "reached": len(reached),
        "ran_times": sum(ran.values()),
        "did_something": did_something,
        "did_nothing": did_nothing,
        "never": never,
        "tape_ops": tape_ops,
        "note": note,
    }


def report(path, func_name, info):
    style.plain(mark.with_name())
    print()
    style.heading("%s  (%s)" % (os.path.basename(path), func_name))
    print()
    print("  the program is %d bytes of bytecode" % info["bytes"])
    style.under("%d instructions" % info["real"])
    style.under("%d bytes of inline cache the interpreter never looks at"
                % info["cache"])
    print()
    print("  the recording ran %d of them, %d times over"
          % (info["reached"], info["ran_times"]))
    style.under("%d did something" % info["did_something"])
    if info["did_nothing"]:
        detail = ", ".join("%s %d" % (k, v)
                           for k, v in sorted(info["did_nothing"].items()))
        style.under("%d did nothing at all   (%s)"
                    % (sum(info["did_nothing"].values()), detail))
    if info["never"]:
        style.under("%d were never reached, and they stay in the tape:"
                    % len(info["never"]))
        style.under("a different answer may take them")
    print()
    print("  the tape that comes out is %d instructions" % info["tape_ops"])
    dropped = sum(info["did_nothing"].values()) + info["cache"]
    if dropped:
        style.under("%d bytes and instructions were thrown away on the way"
                    % dropped)
    if info["note"]:
        print()
        style.under("note: %s" % info["note"])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--target", required=True)
    ap.add_argument("--func", default="run")
    ap.add_argument("--inputs", required=True)
    args = ap.parse_args()

    with open(args.inputs, "r", encoding="utf-8-sig") as f:
        samples = json.load(f)

    info = analyze(os.path.abspath(args.target), args.func, samples)
    report(args.target, args.func, info)


if __name__ == "__main__":
    main()
