# How to use tapehole

This is the working manual: how to record a program, how to ship it, how to
change what the input holes accept, and what to do next.

---

## 1. Turn a program into an executable

```bash
python -m tapehole build my_tool.py
```

That is the whole thing. The sample values for the recording run are expected
next to the program, in `my_tool.inputs.json`. If you keep them somewhere
else, pass `--inputs`.

The result is `dist/tapehole` (`dist/tapehole.exe` on Windows). It carries
the recording inside itself and needs nothing beside it.

```bash
cd dist
./tapehole
```

The older form still works and takes more arguments:

```bash
python scripts/build.py --target my_tool.py --inputs my_tool.inputs.json
```

- `--target` — the Python file to record. It must have a function called
  `run` (or name another one with `--func`).
- `--inputs` — a JSON list of the sample values used for the recording run,
  one per `input()` call, in order.

Two more things the command line can do:

```bash
python -m tapehole run my_tool.py       # record it and run it here
python -m tapehole analyze my_tool.py   # show what was thrown away
```

---

## 2. Write the input file for the recording

The inputs file is only a template for the recording. It does not limit what
the finished executable accepts.

```json
["bob", "3", "1.5"]
```

One entry per `input()` call, in the order the program asks for them.

---

## 3. Change what a hole accepts, without recording again

Each hole has a type. The recorder writes down the type the original program
was going to convert to, and the engine checks it before the program continues.

```bash
./dist/tapehole --show-types
hole 0: str
hole 1: int
hole 2: float
```

To change one, write a type table:

```
# types.txt
1 float
```

And point the executable at it:

```bash
./dist/tapehole --types types.txt
```

Same binary, different type at that hole. No re-recording, no rebuild. This is
what makes one executable usable for more than one kind of input.

Types: `int`, `float`, `str`, `bool`.

---

## 4. What happens when the input is wrong

The gate in front of the hole refuses it and the program stops with exit
code 2. There is no traceback.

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

---

## 5. Check everything still works

```bash
python scripts/test_e2e.py
```

That records an example program, compiles it, and checks the result against
the original: same output byte for byte, bad input blocked, hole types
listed, a type change taking effect without re-recording, and no interpreter
runtime inside the binary. It is what CI runs on every push.

---

## 6. What the recording looks like

Open `tape.txt` after a recording. It is plain text on purpose.

```
SLOTS 3
C s 6e203d20           <- "n = "
INPUT int              <- the hole; this one wants an integer
STORED 0
...
LOADD 0                <- the answer, read back from the slot
C i 10
CMP >
JMPF 42                <- one branch, when the answer says so
...
LOADD 1                <- the body of the loop, written down once
LOADD 2
OP +
STORED 1
...
JMP 13                 <- and back to the top of the body
```

Two things make it work. `LOADD` is one: the tape says "slot 1", not the
number 4, so the same recording still works when the human types something
else. The jumps are the other: the body of a loop is written down **once**,
and the tape says where to jump. So how many times the loop runs, and which
branch an `if` takes, follow the answer.

---

## 7. What does not work yet

**Dictionaries, classes, exceptions.** The recorder can translate arithmetic,
comparisons, `%`, `print`, `input`, `int()`, `float()`, `range()`,
`len()`, local variables, `while` loops, `for` loops over a range or a
list, lists with `append`, reading and writing a place in a list,
`if`/`else`, and functions of the program's own, recursion included.
Anything else stops the recorder with a clear error instead of quietly
producing something wrong.

**A branch that was never taken.** If a branch needs code the recorder cannot
translate, and the sample run never went down that road, the tape marks it:

```
UNREC FOR_ITER at offset 124
```

Running into that mark stops the program with a clear message. The fix is to
make the sample run cover that branch — or to teach the recorder the missing
piece.

---

## 8. What to work on next

In order of value:

**1. Widen what can be recorded.** The jumps, the functions and the lists are
in the tape, so the next thing is more of the language: dictionaries,
classes, exceptions, and `bool()`. Each one unlocks a new class of programs
that can be shipped this way, and each one also removes a possible `UNREC`
mark.

**2. Let the gate learn from the program.** Right now the hole type comes
from the source code at recording time. Once the engine knows how a value is
used — multiplied, compared, added to a string — it could check that the type
still makes sense and say something useful when it does not.

**3. Give the holes a face.** The program currently asks with plain text
prompts. A form — labels, defaults, ranges, and the accepted type shown next
to the field — is what makes this usable by someone who does not read code.
That is the shape of the product: a tool that was written once and is filled
in many times.

**4. Make it one command.** `tapehole build app.py -o app.exe` should do
the record and the compile without anyone needing to know that Rust is
involved.
