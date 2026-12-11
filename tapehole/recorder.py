"""Recorder v4: records any target program and leaves its input holes open.

Design (the "Rust interceptor" idea):
  * the value a human types is NOT baked into the tape
  * the tape keeps an INPUT opcode exactly where the program asked the human
  * a variable that depends on that input is kept in a numbered slot
    (LOADD / STORED) instead of being frozen into a constant
  * the native engine (Rust) intercepts at the hole, checks the type,
    converts the value and only then lets the program continue

Usage:
    python recorder.py --target prog.py --func run --inputs inputs.json \
                       --out tape.txt

inputs.json holds the sample values used for the recording run, e.g.
    ["bob", "3", "1.5"]
The sample values are fed to input() from a queue, so recording never
depends on how the shell encodes stdin.
"""
import argparse
import builtins
import dis
import json
import sys


# ---------------------------------------------------------------- input feed
class InputFeed:
    """Feeds input() from a fixed list of sample values."""

    def __init__(self, values):
        self.values = list(values)
        self.pos = 0

    def take(self, prompt=""):
        sys.stdout.write(prompt)
        sys.stdout.flush()
        if self.pos >= len(self.values):
            raise RuntimeError(
                "recorder ran out of sample inputs (needed more than %d)"
                % len(self.values))
        v = self.values[self.pos]
        self.pos += 1
        return v


# ------------------------------------------------------------------ tracing
class Tape:
    def __init__(self, code):
        self.code = code
        self.vnames = list(code.co_varnames)
        self.ins = {i.offset: i for i in dis.get_instructions(code)}
        self.ops = []
        self.dyn = set()
        self.flag = []
        self.modes = []

    def emit(self, op, *args):
        if args:
            self.ops.append(op + " " + " ".join(str(a) for a in args))
        else:
            self.ops.append(op)

    def push_const(self, v):
        if isinstance(v, bool):
            self.emit("C b", 1 if v else 0)
        elif isinstance(v, int):
            self.emit("C i", v)
        elif isinstance(v, float):
            self.emit("C f", repr(v))
        elif isinstance(v, str):
            self.emit("C s", v.encode("utf-8").hex())
        else:
            self.emit("C n")
        self.flag.append(False)

    def push_slot(self, i, loc):
        if i in self.dyn:
            self.emit("LOADD", i)
            self.flag.append(True)
        else:
            self.push_const(loc.get(self.vnames[i]))

    def last_was_input(self):
        """True when the instruction just before was the input hole itself."""
        return bool(self.ops) and self.ops[-1].split(" ")[0] == "INPUT"

    def upgrade_last_input(self, kind):
        """Rewrite the hole to declare the type the program converts to."""
        if self.ops:
            self.ops[-1] = "INPUT " + kind

    def on_instr(self, code, offset):
        ins = self.ins.get(offset)
        if ins is None:
            return
        frame = sys._getframe(1)
        loc = frame.f_locals
        op = ins.opname

        if op == "LOAD_CONST":
            self.push_const(ins.argval)
        elif op == "LOAD_FAST":
            self.push_slot(ins.arg, loc)
        elif op == "LOAD_FAST_LOAD_FAST":
            for nm in ins.argval:
                self.push_slot(self.vnames.index(nm), loc)
        elif op == "STORE_FAST":
            i = ins.arg
            flag = self.flag.pop()
            # Always write the slot, even for a constant value: if this
            # variable turns dynamic later, LOADD must not read a stale value.
            self.emit("STORED", i)
            if flag:
                self.dyn.add(i)
        elif op == "BINARY_OP":
            b = self.flag.pop()
            a = self.flag.pop()
            self.emit("OP", ins.argrepr)
            self.flag.append(a or b)
        elif op == "COMPARE_OP":
            b = self.flag.pop()
            a = self.flag.pop()
            self.emit("CMP", ins.argval)
            self.flag.append(a or b)
        elif op in ("POP_JUMP_IF_FALSE", "POP_JUMP_IF_TRUE"):
            # the jump eats the comparison result; keep both books in step
            self.emit("P")
            self.flag.pop()
        elif op == "LOAD_GLOBAL":
            name = ins.argval
            if name in ("print", "input", "int", "float"):
                self.modes.append(name)
            else:
                val = frame.f_globals.get(name)
                if isinstance(val, (int, float, str, bool)) or val is None:
                    self.push_const(val)
                else:
                    raise RuntimeError("unsupported global: %r" % (name,))
        elif op == "CALL":
            mode = self.modes.pop() if self.modes else None
            n = ins.arg
            if mode == "print":
                self.emit("PRINT", n)
                for _ in range(n):
                    self.flag.pop()
                self.flag.append(False)      # print() returns None
            elif mode == "input":
                # The hole. What type it wants is decided by the conversion
                # the program applies to the result, which we see on the next
                # call. Until then it is text.
                self.emit("INPUT")
                self.flag.pop()              # the prompt
                self.flag.append(True)       # what the human typed
            elif mode == "int":
                # int() applied to the value that was just typed: the hole
                # itself wants an integer.
                if self.last_was_input():
                    self.upgrade_last_input("int")
                else:
                    self.emit("TOINT")
                self.flag.pop()
                self.flag.append(True)
            elif mode == "float":
                if self.last_was_input():
                    self.upgrade_last_input("float")
                else:
                    self.emit("TOFLOAT")
                self.flag.pop()
                self.flag.append(True)
            else:
                raise RuntimeError("unsupported call: %r" % (mode,))
        elif op == "RETURN_VALUE":
            self.flag.pop()
            self.emit("P")
            self.emit("RET")
        elif op == "POP_TOP":
            self.flag.pop()
            self.emit("P")
        elif op in ("RESUME", "NOP", "CACHE", "JUMP_BACKWARD", "JUMP_FORWARD",
                    "JUMP_ABSOLUTE", "PRECALL", "COPY_FREE_VARS"):
            pass
        else:
            raise RuntimeError("unsupported opcode: %s" % op)


def load_target(path, func_name):
    """Load the target module without running its top-level code."""
    with open(path, "r", encoding="utf-8-sig") as f:
        source = f.read()
    ns = {"__name__": "__recorded_target__", "__file__": path}
    exec(compile(source, path, "exec"), ns)
    if func_name not in ns:
        raise SystemExit("no function %r in %s" % (func_name, path))
    return ns[func_name]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--target", required=True)
    ap.add_argument("--func", default="run")
    ap.add_argument("--inputs", required=True,
                    help="json file with the sample values for the recording")
    ap.add_argument("--out", default="tape.txt")
    args = ap.parse_args()

    with open(args.inputs, "r", encoding="utf-8-sig") as f:
        samples = json.load(f)

    feed = InputFeed(samples)
    real_input = builtins.input
    builtins.input = lambda prompt="": feed.take(prompt).lstrip("\ufeff")

    func = load_target(args.target, args.func)
    code = func.__code__

    tape = Tape(code)
    mon = sys.monitoring
    tool = 2
    mon.use_tool_id(tool, "recorder")
    mon.register_callback(tool, mon.events.INSTRUCTION, tape.on_instr)
    mon.set_local_events(tool, code, mon.events.INSTRUCTION)
    try:
        result = func()
    finally:
        mon.set_local_events(tool, code, 0)
        builtins.input = real_input

    with open(args.out, "w", encoding="utf-8") as f:
        f.write("SLOTS %d\n" % len(tape.vnames))
        f.write("\n".join(tape.ops) + "\n")

    sys.stderr.write(
        "[recorder] %d ops, %d dynamic slots=%s, recorded result=%r\n"
        % (len(tape.ops), len(tape.dyn), sorted(tape.dyn), result))


if __name__ == "__main__":
    main()
