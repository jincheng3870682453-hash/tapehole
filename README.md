<div align="center">

# tapehole

**Turn a running Python program into a standalone native executable — with the input points left open and type-checked.**

[English](README.md) · [中文](README.zh-CN.md)

[![CI](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml/badge.svg)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/engine-Rust-000000.svg)](engine/)
[![Python](https://img.shields.io/badge/recorder-Python-3776AB.svg)](tapehole/recorder.py)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-lightgrey.svg)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)

</div>

---

## The problem

You have a Python program. It works. Now you want to hand it to someone else:

- they do not have Python installed
- they do not want to touch the source code
- you do not want to ship a 40 MB bundle with an entire interpreter inside

```bash
pyinstaller --onefile your_tool.py   # 40 MB, embeds CPython
nuitka your_tool.py                  # 20 MB, still needs the CPython API
```

Both need the **source code**, and both drag the whole Python runtime along.

## The idea

**Record what the program actually did, instead of translating what it says.**

Run the program once. The recorder watches every instruction and writes down what
happened. Where the program asked a human for something, it does *not* write the
answer down — it leaves a **hole**. Anything that depends on that answer is kept
as a slot rather than frozen into a constant.

That recording is then embedded into a small Rust engine. The result is one
executable that:

- carries its program inside itself — **no Python runtime, no side-car files**
- still asks the human for input, exactly where the original did
- **checks the type of what was typed** before letting the program continue

```
$ ./tapehole
name = zoe
n = 6
rate = 2.5
hello zoe
total = 30.0
```

Give it different input, get a different answer — same executable:

| input | output |
|---|---|
| `bob / 3 / 1.5` | `total = 9.0` |
| `amy / 7 / 2.25` | `total = 31.5` |
| `李雷 / 4 / 10.0` | `total = 80.0` |

## The control flow follows the answer

The tape keeps the program's own jump structure. A `while` or `for` loop is
written down **once**, and the tape says where to jump — so how many times the
loop runs, and which branch an `if` takes, are decided when the program runs,
not when it was recorded.

```python
n = int(input("n = "))
total = 0
k = 0
while k < n:
    total = total + k
    k = k + 1
print("out =", total)
```

| input | output |
|---|---|
| `3` | `out = 3` |
| `7` | `out = 21` |
| `25` | `out = 300` |

One executable, one recording. The loop is not unrolled.

## How it works

```
   target.py                     tape.txt                    tapehole.exe
   ┌──────────────┐              ┌──────────────┐             ┌──────────────┐
   │  input("n") │──record──▶   │ INPUT int    │──embed──▶   │ Rust engine  │
   │              │              │ STORED 0     │             │      │       │
   │  n = int(..) │              │ LOADD 0      │             │  ┌───▼────┐  │
   │              │              │              │             │  │  gate   │  │
   └──────────────┘              └──────────────┘             │  │  type   │  │
                                    the hole                   │  │  check  │  │
                                                                 │  └───┬────┘  │
                                                                 │      ▼       │
                                                                 │  typed value │
                                                                 └──────────────┘
```

1. **Record** (`tapehole/recorder.py`) — watches the program run, then writes
   down its own jump structure. Values that came from a human are stored in
   numbered slots, not baked in as constants. Each hole records the type the
   program wanted.
2. **Embed** (`engine/build.rs`) — the tape is compiled into the binary with
   `include_str!`, so the executable stands alone.
3. **Replay** (`engine/src/main.rs`) — the Rust engine executes the tape. At
   every `INPUT` it reads a line, runs it through the gate, and pushes a typed
   value. The gate refuses anything that does not fit the hole's type and stops
   the program with exit code 2.

### The tape

A tape is plain text. This is a real excerpt from `examples/branch.py`:

```
SLOTS 3
C s 6e203d20           <- "n = "
INPUT int              <- the hole: an integer, checked by the gate
STORED 0
...
LOADD 0                <- the answer, read back
C i 10
CMP >
JMPF 42                <- the "small" branch, when the answer says so
...
LOADD 1                <- the body of the loop, written down once
LOADD 2
OP +
STORED 1
...
JMP 13                 <- and back to the top of the body
```

Two things make it work. `LOADD` instead of a constant: instead of the number
`4`, the tape says "slot 0", so the same executable can be handed `7`
tomorrow. And the jumps: the body of the loop is written down **once**, and
the tape says where to go.

## Quick start

Requires Python 3.12+ and a Rust toolchain.

```bash
git clone https://github.com/jincheng3870682453-hash/tapehole
cd tapehole

# record examples/demo.py and compile it into a standalone executable
python scripts/build.py --target examples/demo.py --inputs examples/demo.inputs.json

# run it
./dist/tapehole            # Windows: dist\tapehole.exe
```

The inputs file holds the sample values used **during the recording run**:

```json
["bob", "3", "1.5"]
```

They are only a template for the recording. They do not limit what the finished
executable accepts.

## The gate in front of the hole

Every input hole has a type. The recorder writes down what type the original
program was going to convert to, and the engine checks it in native code before
the program continues:

```
$ ./dist/tapehole --show-types
hole 0: str
hole 1: int
hole 2: float
```

```
$ ./dist/tapehole
name = zoe
n = 6
rate = abc
[interceptor] not a valid decimal number: "abc" (this hole wants a float)
[interceptor] blocked here, the program did not continue
$ echo $?
2
```

Python would print a traceback here. The executable prints two lines and stops
cleanly, with exit code `2`.

### Changing a type without recording again

The type at a hole does not have to be baked in. A small text file overrides
it, so one executable can be handed around and told what to accept:

```
# types.txt
1 float
```

```
$ ./dist/tapehole --types types.txt
name = zoe
n = 2.5
rate = 1.5
hello zoe
total = 7.5
```

No re-recording, no rebuild. The same binary, a different type at one hole.

## What is measured

Numbers taken from this repository's own CI run:

| | |
|---|---|
| Executable size | **about 208 KB** |
| `python` / `PYTHONHOME` / `libpython` in the binary | **0 occurrences** |
| Output vs. the original program | **byte-identical** (line endings and UTF-8 included) |
| Runs with `PATH` reduced to `C:\Windows\System32` | **yes** |
| Runs from an unrelated working directory | **yes** |
| Bad input | blocked, exit code `2` |
| Loop count and branch follow the answer | **yes** |
| Tape size when the loop runs longer | **stays the same** |

The line endings follow the platform, exactly like Python's own `print`: CRLF on
Windows, LF on Linux and macOS. That is why the executable is byte-identical to
the original program everywhere, not just on one operating system.

## Limitations

Read this before you rely on it.

**1. Not everything is in the tape yet.** The control flow that `while`,
`for` and `if`/`else` need is in there, so the number of times a loop runs
and which branch an `if` takes follow the answer. What is still missing:
function calls other than `print`/`input`/`int`/`float`/`range`, lists,
dictionaries, classes, exceptions, and `for` loops over anything but a
range. The recorder stops with a clear error rather than producing something
wrong.

A branch whose condition cannot change — say `if 3 > 5` — is written down as
the one way it can go. That is not a guess: the condition is fixed, so the
answer never changes.

**2. A branch that was never taken.** If a branch needs code the recorder
cannot translate, and the sample run never went down that road, the tape marks
it. Reaching it stops the program with a clear message instead of running
something wrong.

**3. One function.** The recorder traces a single function, named with
`--func`.

## Related work

The mechanism is not new; the combination is.

- **Partial evaluation** (Ershov 1971, Futamura 1971, Jones/Sestoft/Søndergaard
  1985) — "specialise the part you know, leave a residual program for the rest".
  The tape is a residual program.
- **Tracing JITs** (PyPy) — record a path, bake the control flow, keep dynamic
  values in boxes, guard them at runtime.
- **`torch.jit.trace`** (PyTorch) — has exactly limitation #1 above, for the
  same reason.
- **PyInstaller / Nuitka / Cython** — ship Python as an executable, but need the
  source and carry the interpreter.

As far as we could find, nobody does all four at once: **no source code, no
Python runtime, input points left open, and a type check at the boundary.**
The pieces all exist; the combination is what is new. If you know of a tool
that does this, please open an issue — we would rather learn about it than
miss it.

## License

MIT — see [LICENSE](LICENSE).

## Contributing

Issues and pull requests are welcome. Run the full check locally with:

```bash
python scripts/test_e2e.py
```
