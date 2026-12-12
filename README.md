# tapehole

<div align="center">

<pre>
  +-----------------------------------------+
  |  o | o | o | o | o | o | o | o | o | o  |
  +-----------------------------------------+
  |                  ( o )                  |
  +-----------------------------------------+
                   tapehole                  
</pre>

[English](README.md) | [中文](README.zh-CN.md)

[![CI](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml/badge.svg)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)
[![Release](https://img.shields.io/badge/release-v0.1.0-4D6BFE)](https://github.com/jincheng3870682453-hash/tapehole/releases/tag/v0.1.0)
[![License](https://img.shields.io/badge/License-MIT-4D6BFE)](LICENSE)
[![Engine](https://img.shields.io/badge/engine-Rust-4D6BFE)](engine/)
[![Recorder](https://img.shields.io/badge/recorder-Python-4D6BFE)](tapehole/recorder.py)
[![Platforms](https://img.shields.io/badge/Windows%20%7C%20Linux%20%7C%20macOS-4D6BFE)](https://github.com/jincheng3870682453-hash/tapehole/actions/workflows/ci.yml)

</div>

---

## What it is

Short answer: a Python compiler. Give it a Python program, it gives you back
an executable that runs on a machine with no Python installed.

Python is an interpreted language, so that sentence needs unpacking before
it means anything.

**How Python runs.** You have `tool.py`. You run it. CPython opens the file,
reads it a piece at a time, and carries out one instruction after another.
Nothing is translated ahead of time. The source stays on disk, and the same
work happens again every single time you run the program.

**How a compiler runs.** You have `tool.c`. The compiler reads it once and
writes `tool.exe`, a file the operating system can start on its own. The
two things Python has that come closest to a compiler are PyInstaller and
Nuitka, and what they really ship is a copy of Python with your program
attached. That is why the file is 20 to 40 megabytes.

**What tapehole does.** It runs your program once, with a recorder watching
from the side, and writes down the instructions that ran and the jumps
between them. Where your program asked a human for something, the recording
leaves a hole instead of the answer. The recording is then compiled into a
Rust engine, and the result is one file.

So the source is not needed to run it, and the result does not need Python.
But it is not a source-to-machine-code compiler. It compiles behavior: what
the program did, not what it says. That is the whole limit of the thing, and
it is worth saying plainly. It works for programs whose shape does not change
and whose answers do.

| | PyInstaller / Nuitka | tapehole |
|---|---|---|
| Needs your source code | yes | no |
| Ships Python inside | yes | no |
| Size of the result | 20 to 40 MB | about 260 KB |
| Still asks for input | yes | yes, and checks the type |
| Runs on a machine with no Python | yes | yes |
| Works when the logic changes | yes | no |

---

## What it does

It runs your program once and records what it did. Where the script asked for
something, the recording leaves a hole rather than the answer, and the values
that depend on that answer are kept in slots, so the same binary still works
when someone types something different.

It still asks where the original asked:

```
$ ./tapehole
name = zoe
n = 6
rate = 2.5
hello zoe
total = 30.0
```

And it refuses input of the wrong type, without a traceback:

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

![the finished executable asking for input, and refusing a bad value](docs/media/demo.gif)

---

## The loops follow the answer

The first version froze the control flow at recording time. A loop was
written out once per iteration, so a program recorded with `n=3` kept adding
three numbers no matter what you typed afterwards.

The tape keeps the jumps now. A loop is written down once, and the recording
says where to jump, so the number of rounds and the branch taken are worked
out while the program runs.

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

Same executable, same recording. The tape does not get bigger when the loop
runs longer.

---

## Functions and lists come along

A program that calls a function of its own is recorded too. The function goes
into the tape with its own stretch of slots, and the call says which function
it is going to.

```python
def fact(n):
    if n <= 1:
        return 1
    return n * fact(n - 1)


def run():
    n = int(input("n = "))
    print("fact", fact(n))
    return 0
```

```
$ ./dist/tapehole
n = 10
fact 3628800
```

A function that calls itself works, because the engine keeps the list of
places to come back to, and it grows and shrinks with the calls.

Lists work too. A literal, a place in it, `len()`, `append()`, and a
`for` loop over one:

```python
prices = [10, 20, 30]
prices[0] = prices[0] + n
prices.append(n)
for p in prices:
    total = total + p
```

The words people write work as well. A piece of text with a name written
into it, `not`, `and`, `or`, a condition that picks one value or the other,
the methods on a text, the methods on a list, a few functions, and looking
inside a text or a list:

```python
name = input("name = ")
print(f"hello {name}")
print(name.upper())
print("long enough" if len(name) > 3 else "short")
print(abs(-n), max(1, 2), sorted([3, 1, 2]))
print("a" in name)
```

---

## Try it

Needs Python 3.12+ and a Rust toolchain.

```bash
git clone https://github.com/jincheng3870682453-hash/tapehole
cd tapehole

python -m tapehole build examples/demo.py      # build the executable
python -m tapehole run examples/demo.py        # record it and run it here
./dist/tapehole                                # Windows: dist\tapehole.exe
```

The sample values for the recording run go next to the program, in
`demo.inputs.json` for `demo.py`:

```json
["bob", "3", "1.5"]
```

They do not limit what the finished executable accepts. Put them somewhere
else and pass `--inputs` if you prefer.

---

## What gets thrown away

The recorder reads the bytecode and writes down only the instructions that do
something. `analyze` shows the difference:

```
$ python -m tapehole analyze examples/demo.py
demo.py  (run)

  the program is 262 bytes of bytecode
    67 instructions
    128 bytes of inline cache the interpreter never looks at

  the recording ran 67 of them, 148 times over
    66 did something
    1 did nothing at all   (RESUME 1)

  the tape that comes out is 35 instructions
    129 bytes and instructions were thrown away on the way
```

Instructions that do nothing at all, such as `RESUME`, are there for the
interpreter and never reach the tape. The inline cache that sits between the
instructions is dropped with them.

A branch that never ran stays in the tape, because a different answer may
take it.

---

## Inside

The recording is a plain text file, and it is worth opening. This is the whole
35-instruction tape recorded from `examples/demo.py`:

```
SLOTS 5
C s 6e616d65203d20
INPUT
STORED 0
C s 6e203d20
INPUT int
STORED 1
C s 72617465203d20
INPUT float
STORED 2
C f 0.0
STORED 3
SET 4 0
JMPF2C < 4 5 24
OP1CCMP % == 4 2 0
JMPF 31
LOADD 3
OP2 * 4 2
LOADD 1
OP *
OP +
STOREDJ 3 23
INCRJMPC < 4 1 5 15 24
C s 68656c6c6f
LOADD 0
PRINTD 2
C s 746f74616c203d
LOADD 3
PRINTD 2
RET
LOADD 3
OP2 * 4 2
LOADD 1
OP *
OP -
STOREDJ 3 23
```

The holes and the jumps make that work. `LOADD 0` reads the name from slot 0
rather than baking in the sample answer, and `INPUT int` leaves a checked hole
for `n`. The jumps keep the loop and its other branch in the same executable,
so different numbers produce different answers.

The recorder also joins up what belongs together. `JMPF2C` compares the loop
counter with 5 and jumps when the loop is over. `OP1CCMP` works out
`k % 2 == 0` in one instruction. `STOREDJ` stores the new total and carries
the jump to the next test, while `INCRJMPC` counts up and decides whether to
go round again.

Three files do the work:

- `tapehole/recorder.py` runs the program, watches it with
  `sys.monitoring`, and writes down its own jump structure. Values that
  came from a human go into numbered slots.
- `engine/build.rs` compiles the recording into the binary with
  `include_str!`, so nothing has to sit next to it.
- `engine/src/main.rs` is the engine. It walks the recording with a program
  counter. At every `INPUT` it reads a line, checks the type, and stops with
  exit code 2 when the type does not fit.

---

## Changing a type later

The type at a hole does not have to be baked in. A small text file overrides
it:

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

No re-recording, no rebuild. `./dist/tapehole --show-types` lists what the
holes currently want.

---

## How quick it is

The finished executable is not slower than the original. It is usually
quicker: it starts in about a millisecond instead of half a second, and
there is no interpreter to warm up.

| load | Python | tapehole | |
|---|---|---|---|
| a small script | 0.043 s | 0.007 s | 5.9x quicker |
| a tight loop, 20 million rounds | 0.737 s | 0.176 s | 4.2x quicker |
| a for loop, 20 million rounds | 0.515 s | 0.149 s | 3.5x quicker |

```bash
python scripts/bench.py
```
runs this on your own machine.

The loop above is two instructions a round: one does the addition, the other
counts up and decides whether to go round again. Neither of them touches the
stack.

---

## Where it stands

Numbers from this repository's own CI:

| | |
|---|---|
| Executable size | about 260 KB |
| `python`, `PYTHONHOME`, `libpython`, `site-packages` in the binary | 0 |
| Output against the original program | byte-identical, line endings and UTF-8 included |
| Runs from an unrelated working directory | yes |
| Runs with `PATH` reduced to `C:\Windows\System32` | yes |
| Bad input | blocked, exit code `2` |
| Loop count and branch follow the answer | yes |
| A function of the program's own | recorded, recursion included |
| Lists | recorded, with `len`, `append`, indexing and `for` |
| `and`, `or`, `not`, a condition that picks a value | recorded |
| f-strings | recorded |
| Methods on text and lists | recorded, the ones listed in the docs |
| `in` | recorded, for text and for lists |
| Speed against the original program | 3x to 6x quicker |
| Tape size when the loop runs longer | unchanged |

Line endings follow the platform the way Python's own `print` does, CRLF on
Windows and LF on Linux and macOS. That is what keeps the output identical
everywhere rather than on one operating system.

---

## What does not work yet

Dictionaries, classes and exception handling. List comprehensions and
slicing. Calling a function that lives in another file. A tuple: the
recorder only takes one apart when the program only looks inside it, the
way the compiler folds a list of constants into a tuple for exactly that
reason. The recorder stops with an error on the rest instead of quietly
producing something wrong.

A branch whose condition cannot change, `if 3 > 5` for instance, is written
down as the one way it can go. The condition is fixed, so the answer never
changes either.

When a branch needs code the recorder cannot translate, and the sample run
never went down that road, the tape marks it `UNREC`. Reaching the mark
stops the program with a message.

---

## Related work

The pieces are all old. Partial evaluation (Ershov 1971) is the theory
underneath: specialise the part you know, leave a residual program for the
rest. PyPy's tracing JIT does something similar and bakes the control flow
in. `torch.jit.trace` freezes control flow for the same reason this used to.

The combination is what I could not find anywhere else: no source code, no
Python runtime, input points left open, and a type check at the boundary. If
you know a tool that does this, please open an issue.

---

## License

MIT, see [LICENSE](LICENSE).

## Contributing

Issues and pull requests welcome. Full check:

```bash
python scripts/test_e2e.py
```
