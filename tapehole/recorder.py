"""Recorder v5: records a program and keeps its jump structure.

The tape used to be a flat list of instructions. A loop appeared as its body
repeated once per iteration, an "if" appeared as the branch that was actually
taken. Whatever was true at the moment of recording stayed true forever, so a
program whose loop count or branch came from a human answer was frozen.

This version keeps the shape of the program. The tape is built from the
program's own jump structure, so a loop is written down once and the number of
times it runs is decided when the program runs:

    JMP <line>    jump to that line, always
    JMPF <line>   jump to that line when the value on top is false
    JMPT <line>   jump to that line when the value on top is true
    UNREC <text>  a branch that was never recorded; running it is an error

What the run still decides is which values depend on what a human typed.
Those values live in slots; everything else is written down as the constant
it is.

Usage:
    python recorder.py --target prog.py --func run --inputs inputs.json \
                       --out tape.txt
"""
import argparse
import builtins
import contextlib
import dis
import io
import json
import re
import sys

UNKNOWN = object()


class RecorderError(Exception):
    pass


class UnsupportedOp(RecorderError):
    def __init__(self, opname, offset):
        RecorderError.__init__(
            self, "cannot translate %s at offset %d" % (opname, offset))
        self.opname = opname
        self.offset = offset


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


# -------------------------------------------------------------------- values
class Slot:
    """One value on the stack, as far as the recorder can tell.

    value  the constant it holds, or UNKNOWN when the recorder cannot say
    dyn    True when the value depends on what a human typed
    src    the line of the INPUT op that produced it, if any
    """

    __slots__ = ("value", "dyn", "src")

    def __init__(self, value=UNKNOWN, dyn=False, src=None):
        self.value = value
        self.dyn = dyn
        self.src = src

    @property
    def known(self):
        return self.value is not UNKNOWN


class TupleVal:
    """A tuple the recorder carries through the program.

    The compiler folds a list of nothing but constants into a tuple when
    the list is only looked in. The recorder takes it apart again.
    """

    __slots__ = ("items",)

    def __init__(self, items):
        self.items = list(items)

    def __repr__(self):
        return "TupleVal(%r)" % (self.items,)


class ListVal:
    """A list the recorder carries through the program.

    A list can change while the program runs, so a variable that holds
    one is never written down as a constant: it lives in a slot.
    """

    __slots__ = ("items",)

    def __init__(self, items):
        self.items = list(items)

    def __repr__(self):
        return "ListVal(%r)" % (self.items,)


def plain_const(v):
    """Whether a value can be written down as a constant."""
    return v is None or isinstance(v, (bool, int, float, str))


def truth_of(v):
    """Whether a value counts as true, the way Python says it."""
    if v is None:
        return False
    if isinstance(v, bool):
        return v
    if isinstance(v, (int, float)):
        return v != 0
    if isinstance(v, str):
        return len(v) > 0
    if isinstance(v, ListVal):
        return len(v.items) > 0
    return True


def fmt_text(v):
    """A value as text, the way Python writes it."""
    if v is None:
        return "None"
    if isinstance(v, bool):
        return "True" if v else "False"
    if isinstance(v, float):
        if v.is_integer() and abs(v) < 1e15:
            return "%.1f" % v
        return repr(v)
    if isinstance(v, str):
        return v
    return str(v)


def holds(container, item):
    """Whether a list holds a thing, or whether a text holds a text."""
    if isinstance(container, (ListVal, TupleVal)):
        return any(v == item for v in container.items)
    if isinstance(container, str) and isinstance(item, str):
        return item in container
    return UNKNOWN


COND_JUMPS = ("POP_JUMP_IF_FALSE", "POP_JUMP_IF_TRUE")
UNCOND_JUMPS = ("JUMP_FORWARD", "JUMP_BACKWARD", "JUMP_ABSOLUTE",
                "JUMP_BACKWARD_NO_INTERRUPT")
LOOP_JUMPS = ("FOR_ITER",)
NO_STACK = ("RESUME", "NOP", "PRECALL", "COPY_FREE_VARS", "CACHE",
            "MAKE_CELL", "END_FOR", "EXTENDED_ARG")
LOAD_FAST_OPS = ("LOAD_FAST", "LOAD_FAST_CHECK")
KNOWN_GLOBALS = ("print", "input", "int", "float", "range", "len",
                 "abs", "round", "min", "max", "sum", "bool", "str", "type",
                 "ord", "chr", "sorted")

# The methods the engine knows, and how many arguments each one takes.
METHODS = {
    "upper": (0, 0),
    "lower": (0, 0),
    "title": (0, 0),
    "capitalize": (0, 0),
    "strip": (0, 1),
    "lstrip": (0, 1),
    "rstrip": (0, 1),
    "split": (0, 1),
    "rsplit": (0, 1),
    "join": (1, 1),
    "replace": (2, 2),
    "find": (1, 1),
    "rfind": (1, 1),
    "count": (1, 1),
    "startswith": (1, 1),
    "endswith": (1, 1),
    "zfill": (1, 1),
    "removeprefix": (1, 1),
    "removesuffix": (1, 1),
    "isdigit": (0, 0),
    "isalpha": (0, 0),
    "isspace": (0, 0),
    "isupper": (0, 0),
    "islower": (0, 0),
    "insert": (2, 2),
    "pop": (0, 1),
    "remove": (1, 1),
    "clear": (0, 0),
    "extend": (1, 1),
    "index": (1, 1),
    "reverse": (0, 0),
    "sort": (0, 0),
    "copy": (0, 0),
    "append": (1, 1),
}

# The functions the engine knows, and how many arguments each one takes.
BUILTINS = {
    "abs": (1, 1),
    "round": (1, 2),
    "min": (1, 8),
    "max": (1, 8),
    "sum": (1, 1),
    "bool": (1, 1),
    "str": (1, 1),
    "type": (1, 1),
    "ord": (1, 1),
    "chr": (1, 1),
    "sorted": (1, 1),
}


def is_cond(op):
    return op in COND_JUMPS


def is_uncond(op):
    return op in UNCOND_JUMPS


def is_branch(op):
    return op in COND_JUMPS or op in UNCOND_JUMPS or op in LOOP_JUMPS


def is_num(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def binary_op(op, a, b):
    """The result of an arithmetic operation on two known constants."""
    if op == "+":
        if is_num(a) and is_num(b):
            return a + b
        if isinstance(a, str) and isinstance(b, str):
            return a + b
        return UNKNOWN
    if not (is_num(a) and is_num(b)):
        return UNKNOWN
    if op == "-":
        return a - b
    if op == "*":
        return a * b
    if op == "/":
        return UNKNOWN if b == 0 else a / b
    if op == "//":
        return UNKNOWN if b == 0 else a // b
    if op == "%":
        return UNKNOWN if b == 0 else a % b
    return UNKNOWN


def compare_op(op, a, b):
    """The result of a comparison on two known constants."""
    if not (is_num(a) and is_num(b)) and not (isinstance(a, str)
                                              and isinstance(b, str)):
        return UNKNOWN
    try:
        if op == "<":
            return a < b
        if op == ">":
            return a > b
        if op == "<=":
            return a <= b
        if op == ">=":
            return a >= b
        if op == "==":
            return a == b
        if op == "!=":
            return a != b
    except TypeError:
        return UNKNOWN
    return UNKNOWN


def merge_stack(a, b):
    """Put two stacks together.

    Where the two ways bring the same thing, that thing stays. Where they
    do not, nothing is known about it any more.
    """
    if len(a) != len(b):
        return list(a)
    out = []
    for x, y in zip(a, b):
        if (x.known and y.known and not isinstance(x.value, ListVal)
                and x.value == y.value):
            out.append(Slot(x.value, x.dyn or y.dyn))
        else:
            out.append(Slot(UNKNOWN, True))
    return out


def merge_vars(av, aa, bv, ba):
    """Put the values two ways bring for the variables together."""
    out = []
    outass = []
    for i in range(len(av)):
        x, xa = av[i], aa[i]
        y, ya = bv[i], ba[i]
        if not xa and not ya:
            out.append(UNKNOWN)
            outass.append(False)
            continue
        if x is UNKNOWN or y is UNKNOWN or x != y:
            out.append(UNKNOWN)
        else:
            out.append(x)
        outass.append(True)
    return out, outass


def merge_modes(a, b):
    """Two ways may have loaded different things to call.

    The ways meet at the same place in the program, so they normally have
    loaded the same thing. When they have not, the one with more on it is
    the one that is kept.
    """
    if len(a) == len(b):
        for x, y in zip(a, b):
            if x != y:
                return list(b)
        return list(a)
    return list(a) if len(a) > len(b) else list(b)


def same_stack(a, b):
    """Whether two stacks hold the same things."""
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if x.dyn != y.dyn or x.known != y.known:
            return False
        if x.known and x.value != y.value:
            return False
    return True


def same_values(a, b):
    """Whether two lists of values hold the same things."""
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if x is UNKNOWN or y is UNKNOWN:
            if x is not y:
                return False
        elif x != y:
            return False
    return True


# -------------------------------------------------------------------- blocks
class Block:
    """A straight run of instructions with no jump in the middle."""

    def __init__(self, bid, instrs):
        self.id = bid
        self.instrs = instrs
        self.start = instrs[0].offset
        self.end = instrs[-1].offset
        self.kind = "fall"        # fall | cond | jump | ret
        self.target = None        # where a jump goes
        self.fall = None          # where a fall-through goes
        self.entry = []           # the stack when the block starts
        self.modes = []           # the calls waiting to be made
        self.lines = []           # the tape lines of the block
        self.cond_dyn = False     # the branch depends on the human
        self.cond_taken = False   # the branch is taken, when it is fixed


class FunctionInfo:
    """One function of the recorded program.

    Every function gets its own place in the slot list, so a function can
    use the same slot numbers as the one that called it.
    """

    def __init__(self, name, code, index):
        self.name = name
        self.code = code
        self.index = index
        self.base = 0


class Program:
    """One function of the recorded program, seen as a graph of blocks."""

    def __init__(self, code, globals_, registry=None, base=0, name="run",
                 index=0, entry=True):
        self.code = code
        self.globals = globals_
        self.registry = registry if registry is not None else {}
        self.base = base
        self.name = name
        self.index = index
        self.entry = entry
        self.ins = list(dis.get_instructions(code, show_caches=False))
        if any(i.opname in ("PUSH_EXC_INFO", "CHECK_EXC_MATCH")
               for i in self.ins):
            # a try block, or a with block: the tape has no way of
            # catching something that goes wrong, and a program that
            # quietly does the wrong thing is worse than one that stops
            raise RecorderError(
                "the program catches errors, which this recorder cannot "
                "translate yet")
        self.at = {}
        for i in self.ins:
            self.at[i.offset] = i
        self.list_folds, self.fold_skip = self._find_list_folds()
        self.vnames = list(code.co_varnames)
        self.nvars = len(self.vnames)
        # the arguments come from whoever calls the function
        self.nargs = code.co_argcount
        self.index_of = {}
        for n, i in enumerate(self.ins):
            self.index_of[i.offset] = n
        self.blocks = []
        self.executed = set()
        self.unsupported = set()
        self._analysing = False
        self._track = None
        self.dyn_var = [False] * self.nvars
        self.slot = [False] * self.nvars
        self.const_val = [UNKNOWN] * self.nvars
        self._split()
        self._analyse()

    # ---------------------------------------------------------------- blocks
    def _split(self):
        leaders = set()
        for n, i in enumerate(self.ins):
            if is_branch(i.opname):
                tgt = self.at.get(i.argval)
                if tgt is None:
                    raise RecorderError(
                        "cannot follow the jump at offset %d" % i.offset)
                leaders.add(tgt.offset)
                if n + 1 < len(self.ins):
                    leaders.add(self.ins[n + 1].offset)
        cur = []
        for i in self.ins:
            if i.offset in leaders and cur:
                self._add_block(cur)
                cur = []
            cur.append(i)
            if is_branch(i.opname) or i.opname in ("RETURN_VALUE",
                                                   "RETURN_CONST",
                                                   "RAISE_VARARGS"):
                self._add_block(cur)
                cur = []
        if cur:
            self._add_block(cur)

        starts = {}
        for b in self.blocks:
            starts[b.start] = b
        for b in self.blocks:
            last = b.instrs[-1]
            op = last.opname
            if op in ("RETURN_VALUE", "RETURN_CONST", "RAISE_VARARGS"):
                b.kind = "ret"
            elif is_cond(op) or op in LOOP_JUMPS:
                b.kind = "cond"
                b.target = starts[self.at[last.argval].offset]
            elif is_uncond(op):
                b.kind = "jump"
                b.target = starts[self.at[last.argval].offset]
            else:
                b.kind = "fall"
            if b.kind in ("fall", "cond"):
                nxt = self.index_of[b.end] + 1
                if nxt < len(self.ins):
                    b.fall = starts[self.ins[nxt].offset]

    def _add_block(self, instrs):
        self.blocks.append(Block(len(self.blocks), instrs))

    def _find_list_folds(self):
        """Find the list literals the compiler wrote down as a tuple.

        A list of nothing but constants is folded by the compiler into an
        empty list and a tuple that is added to it. The recorder takes
        that apart again, so the tape holds the list the same way it
        holds every other one.

        Returns the folds, and the instructions that belong to one.
        """
        folds = {}
        skip = set()
        ins = self.ins
        n = 0
        while n < len(ins):
            i = ins[n]
            if i.opname == "BUILD_LIST" and i.arg == 0 and n + 2 < len(ins):
                a = ins[n + 1]
                b = ins[n + 2]
                if (a.opname == "LOAD_CONST" and isinstance(a.argval, tuple)
                        and b.opname == "LIST_EXTEND" and b.arg == 1
                        and all(plain_const(v) for v in a.argval)):
                    folds[i.offset] = a.argval
                    skip.add(a.offset)
                    skip.add(b.offset)
                    n += 3
                    continue
            n += 1
        return folds, skip

    # ----------------------------------------------------------- what is live
    def _analyse(self):
        """Work out which variables depend on the human, and which are fixed."""
        dyn = [False] * self.nvars
        self.dyn_var = dyn
        for _ in range(self.nvars + 2):
            new = self._dyn_pass(dyn)
            if new == dyn:
                break
            dyn = new
            self.dyn_var = dyn
        # an argument belongs to the one that called, so its value is
        # never fixed
        for i in range(min(self.nargs, self.nvars)):
            dyn[i] = True
        sites, vals, entry, entry_modes = self._walk(dyn)
        loop_vars = self._loop_vars()
        list_vars = self._list_vars(vals)
        self.slot = [(len(sites[i]) > 1) or dyn[i] or (i in loop_vars)
                     or (i in list_vars) or self._not_known(vals[i])
                     for i in range(self.nvars)]
        self.const_val = [UNKNOWN] * self.nvars
        for i in range(self.nvars):
            if not self.slot[i] and len(sites[i]) == 1:
                self.const_val[i] = vals[i][0]
        for b in self.blocks:
            b.entry = entry[b.id]
            b.modes = entry_modes[b.id]

    def _not_known(self, vals):
        """Whether the recorder could not work out what a variable holds.

        A value it does not know cannot be written down, so the variable
        lives in a slot and the value is worked out when the program runs.
        """
        for v in vals:
            if v is UNKNOWN:
                return True
        return False

    def _list_vars(self, vals):
        """The variables that hold a list.

        A list is a thing that can change, so it cannot be written down
        as a constant. The variable that holds it lives in a slot.
        """
        names = set()
        for i in range(self.nvars):
            for v in vals[i]:
                if isinstance(v, ListVal):
                    names.add(i)
                    break
        return names

    def _loop_vars(self):
        """The variables that are given a new value inside a loop.

        Such a variable holds a different value on every round, so it has
        to live in a slot instead of being written down as a constant.
        """
        loops = self._loop_blocks()
        names = set()
        for b in self.blocks:
            if b.id not in loops:
                continue
            for ins in b.instrs:
                if ins.opname == "STORE_FAST":
                    names.add(ins.arg)
        return names

    def _loop_blocks(self):
        """The blocks that sit inside a loop."""
        found = set()
        color = {}
        path = []

        def visit(b):
            color[b.id] = 1
            path.append(b)
            for s in self._succs(b):
                if s is None:
                    continue
                c = color.get(s.id, 0)
                if c == 0:
                    visit(s)
                elif c == 1:
                    # a jump back to a block still on the path: a loop
                    i = [x.id for x in path].index(s.id)
                    for x in path[i:]:
                        found.add(x.id)
            path.pop()
            color[b.id] = 2

        visit(self.blocks[0])
        return found

    def _succs(self, b):
        """The blocks that can run after this one."""
        out = []
        if b.kind in ("fall", "cond") and b.fall is not None:
            out.append(b.fall)
        if b.kind in ("cond", "jump") and b.target is not None:
            out.append(b.target)
        return out

    def _dyn_pass(self, dyn):
        sites, _, _, _ = self._walk(dyn)
        return [any(sites[i]) for i in range(self.nvars)]

    def _walk(self, dyn):
        """Work out what every block starts with, and what it leaves behind.

        A program is not one straight line of instructions. A branch means
        two ways into the same block, and the two ways do not always bring
        the same thing with them. So the blocks are walked one at a time,
        and where two ways meet, what they bring is put together: the same
        thing on both sides stays, anything else is left unknown.

        Gives back the values each variable was given, and the stack every
        block starts with.
        """
        n = len(self.blocks)
        entry = [None] * n
        entry_modes = [None] * n
        varval = [None] * n
        varass = [None] * n
        assigns = [None] * n

        # the program starts at the first block, with an empty stack
        entry[0] = []
        entry_modes[0] = []
        varval[0] = [UNKNOWN] * self.nvars
        varass[0] = [False] * self.nvars

        self._analysing = True
        todo = [0]
        steps = 0
        while todo and steps < 10000:
            steps += 1
            bid = todo.pop()
            b = self.blocks[bid]
            stack = list(entry[bid])
            modes = list(entry_modes[bid])
            vals = list(varval[bid])
            ass = list(varass[bid])
            self._track = {"vals": vals, "ass": ass, "found": []}
            try:
                self._run_block(b, stack, modes, None)
            except UnsupportedOp:
                # this block cannot be translated; it is marked later
                assigns[bid] = []
                continue
            assigns[bid] = self._track["found"]
            for sid, st in self._exits(b, stack):
                if entry[sid] is None:
                    entry[sid] = st
                    entry_modes[sid] = list(modes)
                    varval[sid] = list(vals)
                    varass[sid] = list(ass)
                    todo.append(sid)
                    continue
                newstack = merge_stack(entry[sid], st)
                newmodes = merge_modes(entry_modes[sid], modes)
                newvals, newass = merge_vars(varval[sid], varass[sid],
                                             vals, ass)
                if (not same_stack(entry[sid], newstack)
                        or entry_modes[sid] != newmodes
                        or not same_values(varval[sid], newvals)
                        or varass[sid] != newass):
                    entry[sid] = newstack
                    entry_modes[sid] = newmodes
                    varval[sid] = newvals
                    varass[sid] = newass
                    todo.append(sid)
        self._analysing = False

        # a block that no way reaches starts with nothing on the stack
        for i in range(n):
            if entry[i] is None:
                entry[i] = []
                entry_modes[i] = []
                varval[i] = [UNKNOWN] * self.nvars
                varass[i] = [False] * self.nvars
                assigns[i] = []

        # the values the variables were given, block by block
        sites = [[] for _ in range(self.nvars)]
        vals = [[] for _ in range(self.nvars)]
        for b in self.blocks:
            for (i, d, v) in assigns[b.id]:
                sites[i].append(d)
                vals[i].append(v)
        return sites, vals, entry, entry_modes

    def _exits(self, b, stack):
        """The stacks a block hands to the blocks that can follow it."""
        out = []
        if b.kind == "fall":
            if b.fall is not None:
                out.append((b.fall.id, list(stack)))
        elif b.kind == "jump":
            if b.target is not None:
                out.append((b.target.id, list(stack)))
        elif b.kind == "cond":
            if b.instrs[-1].opname == "FOR_ITER":
                # when the iterator has no values left, it is dropped and
                # None is left behind
                done = list(stack[:-2]) + [Slot(None, False)]
                if b.fall is not None:
                    out.append((b.fall.id, list(stack)))
                if b.target is not None:
                    out.append((b.target.id, done))
                return out
            if b.fall is not None:
                out.append((b.fall.id, list(stack)))
            if b.target is not None:
                out.append((b.target.id, list(stack)))
        return out

    def _list_items(self, ins, stack):
        """The values a list literal is made of, taken off the stack."""
        vals = []
        for _ in range(ins.arg):
            vals.append(stack.pop() if stack else Slot())
        vals.reverse()
        return ([s.value for s in vals],
                any(s.dyn for s in vals))

    def _read_fast(self, i, dyn, cur_val, assigned):
        if dyn[i]:
            return Slot(UNKNOWN, True)
        return Slot(cur_val[i] if assigned[i] else UNKNOWN, False)

    def _global(self, ins):
        name = ins.argval
        info = self.registry.get(name)
        if info is not None:
            # a function of the program itself
            return info
        if name in KNOWN_GLOBALS:
            return name
        if name not in self.globals:
            # a builtin the engine does not know: nothing to bake in
            raise UnsupportedOp("the builtin " + str(name), ins.offset)
        val = self.globals[name]
        if isinstance(val, (int, float, str, bool)) or val is None:
            return ("const", name, val)
        raise UnsupportedOp("the global " + str(name), ins.offset)

    def _attr(self, ins):
        """A method on an object."""
        name = ins.argval
        if name not in METHODS:
            raise UnsupportedOp("the attribute " + str(name), ins.offset)
        if ins.opname == "LOAD_METHOD":
            # 3.12 and older: the method is loaded on its own
            return ("method", name)
        if "self" in (ins.argrepr or ""):
            # 3.13: the method takes the object as its first argument,
            # which is how a call to it arrives here
            return ("method", name)
        raise UnsupportedOp("the attribute " + str(name), ins.offset)

    def _result(self, mode, args):
        if mode == "print":
            return Slot(None, False)
        if mode == "input":
            return Slot(UNKNOWN, True)
        if mode == "int":
            a = args[0] if args else Slot()
            if a.known and is_num(a.value):
                return Slot(int(a.value), a.dyn)
            return Slot(UNKNOWN, a.dyn)
        if mode == "float":
            a = args[0] if args else Slot()
            if a.known and is_num(a.value):
                return Slot(float(a.value), a.dyn)
            return Slot(UNKNOWN, a.dyn)
        if mode == "range":
            # how many times the loop runs is only known at run time
            return Slot(UNKNOWN, any(a.dyn for a in args))
        if mode == "len":
            # how long the list is depends on what the program does
            return Slot(UNKNOWN, True)
        if mode in BUILTINS:
            # the engine works this out when the program runs
            return Slot(UNKNOWN, any(a.dyn for a in args))
        if isinstance(mode, tuple) and mode[0] == "const":
            return Slot(mode[2], False)
        return Slot(UNKNOWN, False)

    # ------------------------------------------------------------ the layout
    def _layout(self):
        """Put the blocks in the order they will sit in the tape."""
        order = []
        laid = set()

        def succs(b):
            if b.kind == "cond":
                if b.cond_dyn:
                    return [b.fall, b.target]
                if b.cond_taken:
                    return [b.target]
                return [b.fall]
            if b.kind == "jump":
                return [b.target]
            if b.kind == "fall":
                return [b.fall]
            return []

        def visit(b):
            if b is None or b.id in laid:
                return
            laid.add(b.id)
            order.append(b)
            for s in succs(b):
                visit(s)

        visit(self.blocks[0])
        return order

    # ------------------------------------------------------------- the tape
    def prepare(self):
        """Work out the blocks of this function and the lines they make."""
        # first pass: work out every branch, so the layout can be planned
        for b in self.blocks:
            try:
                self._run_block(b, list(b.entry), list(b.modes), None)
            except UnsupportedOp:
                pass
        order = self._layout()

        prepared = []
        for n, b in enumerate(order):
            lines = []
            try:
                self._run_block(b, list(b.entry), list(b.modes), lines)
            except UnsupportedOp as e:
                if any(ins.offset in self.executed for ins in b.instrs):
                    raise RecorderError(
                        "the program needs %s, which this recorder cannot "
                        "translate yet (offset %d)" % (e.opname, e.offset))
                lines = ["UNREC %s at offset %d" % (e.opname, e.offset)]
                b.kind = "ret"
            # when the fall-through is not the next block, say where to go
            expect = self._fall_target(b)
            if expect is not None:
                nxt = order[n + 1] if n + 1 < len(order) else None
                if nxt is None or nxt.id != expect.id:
                    lines.append("JMP @%d" % expect.id)
            prepared.append((b, peephole(lines)))

        prepared = self._fold_counter(prepared)
        prepared = self._fold_loop_back(prepared)
        return order, prepared

    def build(self):
        """Write the tape. Returns the text and a few facts about it."""
        return build_tape([self])


    def _fold_counter(self, prepared):
        """Fold a counter and the comparison that follows it.

        A loop that counts does two things at the end of every round: it
        goes up by one, and it looks at the counter to decide whether to
        go round again. The engine can do both in one instruction, so
        every round of such a loop is one instruction.
        """
        # how many places point at each block
        refs = {}
        for b in self.blocks:
            for other in (b.target, b.fall):
                if other is not None:
                    refs[other.id] = refs.get(other.id, 0) + 1

        out = []
        i = 0
        while i < len(prepared):
            b, lines = prepared[i]
            folded = None
            if i + 1 < len(prepared) and len(lines) >= 2:
                nxt_lines = prepared[i + 1][1]
                back = None
                if len(nxt_lines) == 1:
                    parts = nxt_lines[0].split()
                    if len(parts) == 2 and parts[0] == "JMP":
                        back = parts[1]
                check = lines[-1].split()
                counter = lines[-2].split()
                # a counter goes up by a whole number, then the loop looks
                # at that same counter to decide whether to go round again
                if (back is not None and len(check) == 5
                        and check[0] in ("JMPF2", "JMPT2", "JMPF2C",
                                         "JMPT2C")
                        and len(counter) == 5 and counter[0] == "CONSTOP"
                        and counter[1] == "+" and counter[2] == counter[3]
                        and check[2] == counter[2]
                        and refs.get(prepared[i + 1][0].id, 0) == 1):
                    slot = counter[2]
                    step = counter[4]
                    if check[0] == "JMPF2":
                        folded = "INCRJMP %s %s %s %s %s %s" % (
                            check[1], slot, check[3], step, back, check[4])
                    elif check[0] == "JMPT2":
                        folded = "INCRJMP %s %s %s %s %s %s" % (
                            check[1], slot, check[3], step, check[4], back)
                    elif check[0] == "JMPF2C":
                        folded = "INCRJMPC %s %s %s %s %s %s" % (
                            check[1], slot, step, check[3], back, check[4])
                    elif check[0] == "JMPT2C":
                        folded = "INCRJMPC %s %s %s %s %s %s" % (
                            check[1], slot, step, check[3], check[4], back)
            if folded is not None:
                out.append((b, lines[:-2] + [folded]))
                i += 2
                continue
            out.append((b, lines))
            i += 1
        return out

    def _fold_loop_back(self, prepared):
        """Fold the jump at the end of a loop into the check before it.

        A loop ends with a check and a jump back to the top. The engine can
        do both in one instruction, so the jump is written into the check
        and the block that held nothing else is dropped. Every round of the
        loop is one instruction shorter.
        """
        # how many places point at each block
        refs = {}
        for b in self.blocks:
            for other in (b.target, b.fall):
                if other is not None:
                    refs[other.id] = refs.get(other.id, 0) + 1

        out = []
        i = 0
        while i < len(prepared):
            b, lines = prepared[i]
            folded = None
            if i + 1 < len(prepared):
                nb, nlines = prepared[i + 1]
                if (len(lines) and len(nlines) == 1
                        and nlines[0].startswith("JMP @")
                        and nb.kind == "jump"
                        and refs.get(nb.id, 0) == 1):
                    back = nlines[0].split()[1]
                    last = lines[-1].split()
                    # a check that jumps when the answer is false, or true
                    if last[0] in ("JMPF2", "JMPT2") and len(last) == 5:
                        if last[0] == "JMPF2":
                            folded = "JMP2 %s %s %s %s %s" % (
                                last[1], last[2], last[3], back, last[4])
                        else:
                            folded = "JMP2 %s %s %s %s %s" % (
                                last[1], last[2], last[3], last[4], back)
                    elif last[0] in ("JMPF2C", "JMPT2C") and len(last) == 5:
                        if last[0] == "JMPF2C":
                            folded = "JMP2C %s %s %s %s %s" % (
                                last[1], last[2], last[3], back, last[4])
                        else:
                            folded = "JMP2C %s %s %s %s %s" % (
                                last[1], last[2], last[3], last[4], back)
            if folded is not None:
                out.append((b, lines[:-1] + [folded]))
                i += 2
                continue
            # the next number of a range goes straight into its slot, so
            # the value never has to travel through the stack
            if (i + 1 < len(prepared) and len(lines) == 1
                    and lines[0].startswith("FORITER ")
                    and len(prepared[i + 1][1]) >= 1
                    and prepared[i + 1][1][0].startswith("STORED")):
                nb, nlines = prepared[i + 1]
                slot = nlines[0].split()[1]
                out.append((b, ["FORISTORE %s %s" % (slot, lines[0].split()[1])]))
                out.append((nb, nlines[1:]))
                i += 2
                continue
            out.append((b, lines))
            i += 1
        return out

    def _fall_target(self, b):
        """The block that runs next when nothing jumps."""
        if b.kind == "fall":
            return b.fall
        if b.kind == "cond":
            if b.cond_dyn or not b.cond_taken:
                return b.fall
        return None

    def _run_block(self, b, stack, modes, out):
        """Walk one block. out=None means: only work out the branch."""
        for ins in b.instrs:
            op = ins.opname
            if ins.offset in self.fold_skip:
                # the list is built in one go, further down
                continue
            if op == "LOAD_CONST":
                if isinstance(ins.argval, tuple):
                    # a list of constants that is only looked in is
                    # folded into a tuple by the compiler
                    at = self.index_of[ins.offset] + 1
                    nxt = self.ins[at] if at < len(self.ins) else None
                    if nxt is None or nxt.opname != "CONTAINS_OP":
                        raise UnsupportedOp("a tuple", ins.offset)
                    stack.append(Slot(TupleVal(ins.argval), False))
                    if out is not None:
                        for v in ins.argval:
                            out.append(const_line(v))
                        out.append("LIST %d" % len(ins.argval))
                else:
                    stack.append(Slot(ins.argval, False))
                    if out is not None:
                        out.append(const_line(ins.argval))
            elif op == "BUILD_LIST":
                fold = self.list_folds.get(ins.offset)
                if fold is not None:
                    stack.append(Slot(ListVal(fold), False))
                    if out is not None:
                        for v in fold:
                            out.append(const_line(v))
                        out.append("LIST %d" % len(fold))
                else:
                    items, moved = self._list_items(ins, stack)
                    for v in items:
                        if isinstance(v, ListVal):
                            raise UnsupportedOp("a list inside a list",
                                                ins.offset)
                    stack.append(Slot(ListVal(items), moved))
                    if out is not None:
                        out.append("LIST %d" % len(items))
            elif op == "BINARY_SUBSCR":
                if stack:
                    stack.pop()
                if stack:
                    stack.pop()
                # what a list holds is only known when the program runs
                stack.append(Slot(UNKNOWN, True))
                if out is not None:
                    out.append("SUBSCR")
            elif op == "STORE_SUBSCR":
                if stack:
                    stack.pop()
                if stack:
                    stack.pop()
                if stack:
                    stack.pop()
                if out is not None:
                    out.append("STORESUBSCR")
            elif op == "LOAD_ATTR":
                modes.append(self._attr(ins))
            elif op in LOAD_FAST_OPS:
                i = ins.arg
                stack.append(self._fast_slot(i))
                if out is not None:
                    out.extend(self._fast_lines(i))
            elif op == "LOAD_FAST_LOAD_FAST":
                for nm in ins.argval:
                    i = self.vnames.index(nm)
                    stack.append(self._fast_slot(i))
                    if out is not None:
                        out.extend(self._fast_lines(i))
            elif op == "STORE_FAST":
                v = stack.pop() if stack else Slot()
                if self._analysing:
                    # remember what the variable was given, so the places
                    # where two ways meet can put the two together
                    self._track["found"].append((ins.arg, v.dyn, v.value))
                    self._track["vals"][ins.arg] = v.value
                    self._track["ass"][ins.arg] = True
                if out is not None:
                    out.append("STORED %d" % (self.base + ins.arg))
            elif op == "BINARY_OP":
                bb = stack.pop() if stack else Slot()
                aa = stack.pop() if stack else Slot()
                res = UNKNOWN
                if aa.known and bb.known:
                    res = binary_op(ins.argrepr, aa.value, bb.value)
                stack.append(Slot(res, aa.dyn or bb.dyn))
                if out is not None:
                    out.append("OP %s" % ins.argrepr)
            elif op == "COMPARE_OP":
                bb = stack.pop() if stack else Slot()
                aa = stack.pop() if stack else Slot()
                res = UNKNOWN
                if aa.known and bb.known:
                    res = compare_op(ins.argval, aa.value, bb.value)
                stack.append(Slot(res, aa.dyn or bb.dyn))
                if out is not None:
                    out.append("CMP %s" % ins.argval)
            elif op == "COPY":
                # the value on top of the stack is copied
                n = ins.arg or 1
                if n > 0 and len(stack) >= n:
                    stack.extend(stack[-n:])
                if out is not None:
                    out.append("DUP %d" % n)
            elif op == "TO_BOOL":
                v = stack.pop() if stack else Slot()
                res = UNKNOWN
                if v.known:
                    res = truth_of(v.value)
                stack.append(Slot(res, v.dyn))
                if out is not None:
                    out.append("TOBOOL")
            elif op == "UNARY_NEGATIVE":
                v = stack.pop() if stack else Slot()
                res = UNKNOWN
                if v.known and is_num(v.value):
                    res = -v.value
                stack.append(Slot(res, v.dyn))
                if out is not None:
                    out.append("NEG")
            elif op == "UNARY_POSITIVE":
                # the sign is already there
                pass
            elif op == "UNARY_NOT":
                v = stack.pop() if stack else Slot()
                res = UNKNOWN
                if v.known:
                    res = not truth_of(v.value)
                stack.append(Slot(res, v.dyn))
                if out is not None:
                    out.append("NOT")
            elif op == "FORMAT_VALUE":
                # 3.12 and older: a piece of text with a value in it
                if ins.arg:
                    # a value written another way, or with a shape given
                    # to it: the recorder cannot do that yet
                    raise UnsupportedOp("a text with a value in it",
                                        ins.offset)
                v = stack.pop() if stack else Slot()
                res = UNKNOWN
                if v.known and plain_const(v.value):
                    res = fmt_text(v.value)
                stack.append(Slot(res, v.dyn))
                if out is not None:
                    out.append("FORMAT")
            elif op == "FORMAT_SIMPLE":
                # a piece of text with a value written into it
                v = stack.pop() if stack else Slot()
                res = UNKNOWN
                if v.known and plain_const(v.value):
                    res = fmt_text(v.value)
                stack.append(Slot(res, v.dyn))
                if out is not None:
                    out.append("FORMAT")
            elif op == "BUILD_STRING":
                # the pieces of a piece of text, joined together
                n = ins.arg
                parts = []
                whole = True
                dyn = False
                for _ in range(n):
                    piece = stack.pop() if stack else Slot()
                    dyn = dyn or piece.dyn
                    if piece.known and isinstance(piece.value, str):
                        parts.append(piece.value)
                    else:
                        whole = False
                parts.reverse()
                stack.append(Slot("".join(parts) if whole else UNKNOWN, dyn))
                if out is not None:
                    out.append("CONCAT %d" % n)
            elif op == "CONTAINS_OP":
                container = stack.pop() if stack else Slot()
                item = stack.pop() if stack else Slot()
                res = UNKNOWN
                if container.known and item.known:
                    res = holds(container.value, item.value)
                if ins.arg == 1 and res is not UNKNOWN:
                    res = not res
                stack.append(Slot(res, container.dyn or item.dyn))
                if out is not None:
                    out.append("CONTAINS")
                    if ins.arg == 1:
                        out.append("NOT")
            elif op in LOOP_JUMPS:
                # the iterator stays on the stack; the next value goes on top
                it = stack[-1] if stack else Slot()
                stack.append(Slot(UNKNOWN, it.dyn))
                # how many times the loop runs is decided when it runs
                b.cond_dyn = True
                b.cond_taken = False
                if out is not None:
                    out.append("FORITER @%d" % b.target.id)
            elif op == "GET_ITER":
                v = stack.pop() if stack else Slot()
                stack.append(Slot(UNKNOWN, v.dyn))
                if out is not None:
                    out.append("ITER")
            elif op in COND_JUMPS:
                v = stack.pop() if stack else Slot()
                taken = None
                if v.dyn or not v.known:
                    b.cond_dyn = True
                else:
                    b.cond_dyn = False
                    taken = bool(v.value) if op == "POP_JUMP_IF_TRUE" \
                        else (not v.value)
                b.cond_taken = bool(taken)
                if out is not None:
                    if b.cond_dyn:
                        name = "JMPT" if op == "POP_JUMP_IF_TRUE" else "JMPF"
                        out.append("%s @%d" % (name, b.target.id))
                    elif taken:
                        out.append("JMP @%d" % b.target.id)
            elif op in UNCOND_JUMPS:
                if out is not None:
                    out.append("JMP @%d" % b.target.id)
            elif op == "LOAD_GLOBAL":
                modes.append(self._global(ins))
            elif op == "CALL":
                n = ins.arg
                args = []
                for _ in range(n):
                    args.append(stack.pop() if stack else Slot())
                mode = modes.pop() if modes else None
                if isinstance(mode, FunctionInfo):
                    # the arguments stay on the stack: the call takes them
                    for a in reversed(args):
                        stack.append(a)
                    res = Slot(UNKNOWN, any(a.dyn for a in args))
                    stack.append(res)
                    if out is not None:
                        out.append("CALL @p%d %d %d"
                                   % (mode.index, mode.base, n))
                elif isinstance(mode, tuple) and mode[0] == "method":
                    name = mode[1]
                    low, high = METHODS[name]
                    if n < low or n > high:
                        raise UnsupportedOp("%s with %d arguments" % (name, n),
                                            ins.offset)
                    # the object the method belongs to sits under the
                    # arguments
                    recv = stack.pop() if stack else Slot()
                    if name == "append":
                        # the call leaves None behind
                        stack.append(Slot(None, False))
                        if out is not None:
                            out.append("APPEND")
                    else:
                        stack.append(Slot(UNKNOWN, recv.dyn
                                          or any(a.dyn for a in args)))
                        if out is not None:
                            out.append("METHOD %s %d" % (name, n))
                else:
                    res = self._result(mode, args)
                    stack.append(res)
                    if out is not None:
                        self._emit_call(mode, n, args, res, out, ins.offset)
                        if mode == "input":
                            # remember which hole produced this value, so a
                            # later int() or float() can name the type
                            stack[-1].src = len(out) - 1
            elif op == "POP_TOP":
                if stack:
                    stack.pop()
                if out is not None:
                    out.append("P")
            elif op == "RETURN_VALUE":
                if self.entry:
                    if stack:
                        stack.pop()
                    if out is not None:
                        out.append("P")
                        out.append("RET")
                elif out is not None:
                    # the result stays on the stack for the one that called
                    out.append("RET")
            elif op == "RETURN_CONST":
                if self.entry:
                    if out is not None:
                        out.append("RET")
                else:
                    # the result stays on the stack for the one that called
                    stack.append(Slot(ins.argval, False))
                    if out is not None:
                        out.append(const_line(ins.argval))
                        out.append("RET")
            elif op in NO_STACK:
                pass
            else:
                raise UnsupportedOp(op, ins.offset)

    def _emit_call(self, mode, n, args, res, out, offset):
        if mode == "print":
            out.append("PRINT %d" % n)
        elif mode == "input":
            out.append("INPUT")
        elif mode == "int":
            src = args[0].src if args else None
            if src is not None:
                out[src] = "INPUT int"
            else:
                out.append("TOINT")
        elif mode == "float":
            src = args[0].src if args else None
            if src is not None:
                out[src] = "INPUT float"
            else:
                out.append("TOFLOAT")
        elif mode == "range":
            if n not in (1, 2, 3):
                raise UnsupportedOp("range with %d arguments" % n, offset)
            out.append("RANGE %d" % n)
        elif mode == "len":
            if n != 1:
                raise UnsupportedOp("len with %d arguments" % n, offset)
            out.append("LEN")
        elif mode in BUILTINS:
            low, high = BUILTINS[mode]
            if n < low or n > high:
                raise UnsupportedOp("%s with %d arguments" % (mode, n),
                                    offset)
            out.append("CALLFN %s %d" % (mode, n))
        elif isinstance(mode, tuple) and mode[0] == "const":
            raise UnsupportedOp("a call to " + str(mode[1]), offset)
        else:
            raise UnsupportedOp("a call this recorder cannot translate",
                                offset)

    def _fast_slot(self, i):
        if self._analysing:
            # while the program is being read, a variable holds what it
            # was given on the way to this place
            if self._track["ass"][i]:
                return Slot(self._track["vals"][i], self.dyn_var[i])
            return Slot(UNKNOWN, self.dyn_var[i])
        if self.slot[i]:
            return Slot(UNKNOWN, True)
        return Slot(self.const_val[i], False)

    def _fast_lines(self, i):
        if self.slot[i]:
            return ["LOADD %d" % (self.base + i)]
        return [const_line(self.const_val[i])]




def build_tape(programs):
    """Put every function of the program into one tape.

    Each function keeps its own blocks, in the order they were laid out,
    and its own slots. A call says which function it is going to.
    """
    groups = [prog.prepare() for prog in programs]

    # where each block lands in the tape
    starts = {}
    entries = {}
    total = 0
    for prog, (order, prepared) in zip(programs, groups):
        start = {}
        for b, lines in prepared:
            start[b.id] = total + 2        # line 1 is the SLOTS header
            total += len(lines)
        starts[prog.index] = start
        entries[prog.index] = start[0]    # the first block is the way in

    out = []
    for prog, (order, prepared) in zip(programs, groups):
        start = starts[prog.index]

        def patch(m, start=start):
            return str(start[int(m.group(1))])

        def patch_call(m, entries=entries):
            return str(entries[int(m.group(1))])

        for b, lines in prepared:
            for ln in lines:
                ln = re.sub(r"@p(\d+)", patch_call, ln)
                out.append(re.sub(r"@(\d+)", patch, ln))

    head = "SLOTS %d" % sum(p.nvars for p in programs)
    text = head + "\n" + "\n".join(out) + "\n"
    return text, [g[0] for g in groups], out


# Instructions that write a slot and can carry a jump with them. A loop
# that ends with one of these does not need a separate jump instruction.
JUMPABLE = {
    "SLOTOP": "SLOTOPJ",
    "CONSTOP": "CONSTOPJ",
    "MOVE": "MOVEJ",
    "SET": "SETJ",
    "STORED": "STOREDJ",
}


def peephole(lines):
    """Fuse common sequences into single instructions.

    A loop body like "total = total + k" is four instructions in the tape.
    As one instruction it is four times less work for the engine, and the
    engine is what decides how quick the finished program is.
    """
    out = []
    i = 0
    n = len(lines)
    while i < n:
        ln = lines[i]
        # a jump straight after an instruction that writes a slot: the two
        # are one instruction, so a loop that ends this way is one shorter
        if ln.startswith("JMP ") and out:
            prev = out[-1].split()
            if prev[0] in JUMPABLE:
                out[-1] = "%s %s %s" % (
                    JUMPABLE[prev[0]], " ".join(prev[1:]), ln.split()[1])
                i += 1
                continue
        # slot = slot <op> slot
        if (i + 3 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("LOADD ")
                and lines[i + 2].startswith("OP ")
                and lines[i + 3].startswith("STORED ")):
            out.append("SLOTOP %s %s %s %s" % (
                lines[i + 2].split()[1], lines[i + 3].split()[1],
                ln.split()[1], lines[i + 1].split()[1]))
            i += 4
            continue
        # slot = slot <op> a whole number
        if (i + 3 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("C i ")
                and lines[i + 2].startswith("OP ")
                and lines[i + 3].startswith("STORED ")):
            out.append("CONSTOP %s %s %s %s" % (
                lines[i + 2].split()[1], lines[i + 3].split()[1],
                ln.split()[1], lines[i + 1].split()[2]))
            i += 4
            continue
        # a comparison between a slot and a whole number
        if (i + 2 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("C i ")
                and lines[i + 2].startswith("CMP ")):
            cmp_op = lines[i + 2].split()[1]
            slot = ln.split()[1]
            k = lines[i + 1].split()[2]
            if (i + 3 < n and (lines[i + 3].startswith("JMPF ")
                               or lines[i + 3].startswith("JMPT "))):
                kind = lines[i + 3].split()[0]
                out.append("%s2C %s %s %s %s" % (
                    kind, cmp_op, slot, k, lines[i + 3].split()[1]))
                i += 4
                continue
            out.append("CMP2C %s %s %s" % (cmp_op, slot, k))
            i += 3
            continue
        # a comparison between two slots, and the answer decides a jump
        if (i + 2 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("LOADD ")
                and lines[i + 2].startswith("CMP ")):
            cmp_op = lines[i + 2].split()[1]
            first = ln.split()[1]
            second = lines[i + 1].split()[1]
            if (i + 3 < n and (lines[i + 3].startswith("JMPF ")
                               or lines[i + 3].startswith("JMPT "))):
                # the comparison and the jump in one instruction
                kind = lines[i + 3].split()[0]
                out.append("%s2 %s %s %s %s" % (
                    kind, cmp_op, first, second, lines[i + 3].split()[1]))
                i += 4
                continue
            out.append("CMP2 %s %s %s" % (cmp_op, first, second))
            i += 3
            continue
        # slot = slot, a plain move
        if (i + 1 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("STORED ")):
            dst = lines[i + 1].split()[1]
            src = ln.split()[1]
            if dst != src:
                out.append("MOVE %s %s" % (dst, src))
            i += 2
            continue
        # slot = a whole number
        if (i + 1 < n and ln.startswith("C i ")
                and lines[i + 1].startswith("STORED ")):
            out.append("SET %s %s" % (lines[i + 1].split()[1],
                                      ln.split()[2]))
            i += 2
            continue
        # a print, and the None it leaves behind
        if (i + 1 < n and ln.startswith("PRINT ")
                and lines[i + 1] == "P"):
            out.append("PRINTD %s" % ln.split()[1])
            i += 2
            continue
        # the return value, thrown away
        if (i + 1 < n and ln == "P" and lines[i + 1] == "RET"):
            out.append("RET")
            i += 2
            continue
        # a value loaded for a return nobody reads
        if (i + 1 < n and ln.startswith("LOADD ")
                and lines[i + 1] == "P" and i + 2 < n
                and lines[i + 2] == "RET"):
            out.append("RET")
            i += 3
            continue
        # slot <op> slot, the result left on the stack
        if (i + 2 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("LOADD ")
                and lines[i + 2].startswith("OP ")):
            out.append("OP2 %s %s %s" % (
                lines[i + 2].split()[1], ln.split()[1],
                lines[i + 1].split()[1]))
            i += 3
            continue
        # slot <op> a whole number, and then compared with a whole number
        if (i + 4 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("C i ")
                and lines[i + 2].startswith("OP ")
                and lines[i + 3].startswith("C i ")
                and lines[i + 4].startswith("CMP ")):
            out.append("OP1CCMP %s %s %s %s %s" % (
                lines[i + 2].split()[1], lines[i + 4].split()[1],
                ln.split()[1], lines[i + 1].split()[2],
                lines[i + 3].split()[2]))
            i += 5
            continue
        # slot <op> a whole number, the result left on the stack
        if (i + 2 < n and ln.startswith("LOADD ")
                and lines[i + 1].startswith("C i ")
                and lines[i + 2].startswith("OP ")):
            out.append("OP1C %s %s %s" % (
                lines[i + 2].split()[1], ln.split()[1],
                lines[i + 1].split()[2]))
            i += 3
            continue
        out.append(ln)
        i += 1
    return out


def const_line(v):
    """One tape line for a constant."""
    if isinstance(v, ListVal):
        # a list can change, so it never becomes a constant
        raise RecorderError("a list cannot be written down as a constant")
    if isinstance(v, bool):
        return "C b %d" % (1 if v else 0)
    if isinstance(v, int):
        return "C i %d" % v
    if isinstance(v, float):
        return "C f %r" % v
    if isinstance(v, str):
        return "C s %s" % v.encode("utf-8").hex()
    return "C n"


def load_namespace(path):
    """Load the target module without running its top-level code."""
    with open(path, "r", encoding="utf-8-sig") as f:
        source = f.read()
    ns = {"__name__": "__recorded_target__", "__file__": path}
    exec(compile(source, path, "exec"), ns)
    return ns


def load_target(path, func_name):
    ns = load_namespace(path)
    if func_name not in ns:
        raise SystemExit("no function %r in %s" % (func_name, path))
    return ns[func_name]


def find_calls(code):
    """The names a function looks up in the module.

    One of them may be another function of the same file, and then that
    one has to go into the tape as well.
    """
    names = []
    for ins in dis.get_instructions(code, show_caches=False):
        if ins.opname == "LOAD_GLOBAL":
            names.append(ins.argval)
    return names


def run_once(funcs, samples):
    """Run the program once, to see which parts of it are really used.

    Every function of the file is watched, and what ran is kept apart per
    function: two functions can have an instruction at the same place.
    """
    if not isinstance(funcs, (list, tuple)):
        funcs = [funcs]
    feed = InputFeed(samples)
    real_input = builtins.input
    builtins.input = lambda prompt="": feed.take(prompt).lstrip("\ufeff")
    executed = {}
    note = ""
    mon = sys.monitoring
    tool = 2
    try:
        mon.use_tool_id(tool, "tapehole-recorder")
    except ValueError:
        tool = None

    def on_instr(codeobj, offset):
        executed.setdefault(codeobj, set()).add(offset)

    if tool is not None:
        mon.register_callback(tool, mon.events.INSTRUCTION, on_instr)
        for f in funcs:
            mon.set_local_events(tool, f.__code__, mon.events.INSTRUCTION)
    try:
        with contextlib.redirect_stdout(io.StringIO()):
            funcs[0]()
    except Exception as e:                       # noqa: BLE001
        note = "%s: %s" % (type(e).__name__, e)
    finally:
        if tool is not None:
            for f in funcs:
                mon.set_local_events(tool, f.__code__, 0)
        builtins.input = real_input
    return executed, note


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--target", required=True)
    ap.add_argument("--func", default="run")
    ap.add_argument("--inputs", required=True,
                    help="json file with the sample values for the recording")
    ap.add_argument("--out", default="tape.txt")
    ap.add_argument("--no-run", action="store_true",
                    help="do not run the program; build the tape from the "
                         "program's own code only")
    args = ap.parse_args()

    with open(args.inputs, "r", encoding="utf-8-sig") as f:
        samples = json.load(f)

    ns = load_namespace(args.target)
    if args.func not in ns:
        raise SystemExit("no function %r in %s" % (args.func, args.target))
    func = ns[args.func]

    # the function that was asked for, and every function of the file that
    # it calls
    registry = {}

    def register(name, code):
        info = FunctionInfo(name, code, len(registry))
        registry[name] = info
        return info

    register(args.func, func.__code__)
    todo = [args.func]
    while todo:
        name = todo.pop()
        for other in find_calls(registry[name].code):
            if other in registry:
                continue
            val = ns.get(other)
            if callable(val) and hasattr(val, "__code__"):
                register(other, val.__code__)
                todo.append(other)

    # every function gets a stretch of slots of its own
    base = 0
    for info in registry.values():
        info.base = base
        base += len(info.code.co_varnames)

    executed = {}
    note = ""
    if not args.no_run:
        executed, note = run_once([ns[n] for n in registry], samples)

    try:
        programs = []
        for info in registry.values():
            prog = Program(info.code,
                           getattr(ns[info.name], "__globals__", ns),
                           registry, base=info.base, name=info.name,
                           index=info.index, entry=(info.name == args.func))
            prog.executed = executed.get(info.code, set())
            programs.append(prog)
        text, order, ops = build_tape(programs)
    except RecorderError as e:
        sys.stderr.write("[recorder] %s\n" % e)
        raise SystemExit(1)

    with open(args.out, "w", encoding="utf-8") as f:
        f.write(text)

    holes = sum(1 for ln in ops if ln.split(" ")[0] == "INPUT")
    jumps = sum(1 for ln in ops if ln.split(" ")[0] in ("JMP", "JMPF", "JMPT"))
    def count(n, word):
        return "%d %s%s" % (n, word, "" if n == 1 else "s")

    msg = ("[recorder] %s, %s, %s, %s, %s, %s"
           % (count(len(ops), "instruction"),
              count(holes, "hole"),
              count(jumps, "jump"),
              count(sum(len(o) for o in order), "block"),
              count(len(programs), "function"),
              count(sum(p.nvars for p in programs), "slot")))
    if note:
        msg += "\n[recorder] the sample run stopped early (%s)" % note
    sys.stderr.write(msg + "\n")


if __name__ == "__main__":
    main()
