# The tape format

A tape is a plain-text file. It is deliberately readable: a person can open it
and see exactly what the original program did.

One instruction per line, separated by a newline. The first line is a header.

## Header

```
SLOTS <n>
```

`n` is the number of variable slots. Slot 0 is the first local variable of the
recorded function, slot 1 the second, and so on.

## Instructions

| Instruction | Meaning |
|---|---|
| `C i <v>` | push the integer `v` |
| `C f <v>` | push the float `v` |
| `C b <0|1>` | push a boolean |
| `C s <hex>` | push a string; the bytes are hex-encoded UTF-8 |
| `C n` | push None |
| `LOADD <i>` | push the value of slot `i` |
| `STORED <i>` | pop a value into slot `i` |
| `OP <op>` | pop two, push the result of `op` |
| `CMP <op>` | pop two, push the result of the comparison |
| `P` | pop one value and discard it |
| `PRINT <n>` | pop `n` values and print them, space separated |
| `INPUT [type]` | print the prompt on top of the stack, read a line, check it against `type`, push the typed value |
| `TOINT` | pop a string, parse it as an integer, push the result |
| `TOFLOAT` | pop a string, parse it as a float, push the result |
| `JMP <line>` | jump to that line of the tape |
| `JMPF <line>` | pop a yes/no value; jump to that line when it is false |
| `JMPT <line>` | pop a yes/no value; jump to that line when it is true |
| `RANGE <n>` | pop `n` bounds and push a range of numbers |
| `ITER` | pop a range and push an iterator over it |
| `FORITER <line>` | take the next number of the iterator; jump to that line when there is none |
| `SLOTOP <op> <dst> <a> <b>` | slot `dst` = slot `a` <op> slot `b` |
| `CONSTOP <op> <dst> <a> <k>` | slot `dst` = slot `a` <op> the whole number `k` |
| `CMP2 <cmp> <a> <b>` | push slot `a` <cmp> slot `b` |
| `UNREC <text>` | a branch that was never recorded; running it stops the program |
| `RET` | stop |

Operators for `OP`: `+`, `-`, `*`, `/`, `//`, `%`.
Operators for `CMP`: `<`, `>`, `<=`, `>=`, `==`, `!=`.

## Where the holes are

`INPUT` is the hole. It sits exactly where the original program asked a human
for something. The optional type after it says what the hole accepts:

| Type | Accepts |
|---|---|
| `int` | an integer: `42`, `-3`, `+7` |
| `float` | a decimal number: `1.5`, `2.25`, `10` |
| `str` | any text |
| `bool` | `true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off` |

The recorder writes the type it saw in the original program: a hole followed by
`int(...)` is recorded as `INPUT int`, one followed by `float(...)` as
`INPUT float`, and a bare `input(...)` as `INPUT`.

The gate in front of the hole checks the type and stops the program with exit
code 2 when the text does not fit:

    [interceptor] not a valid integer: "oops" (this hole wants an int)
    [interceptor] blocked here, the program did not continue

## Changing a hole type without recording again

The type table is a small text file, one `hole type` pair per line:

    # make hole 1 a float instead of an int
    1 float

Point the executable at it and the same recording accepts a different type:

    tapehole --types types.txt

`tapehole --show-types` lists what the holes currently want.

## How a dynamic value survives

The recorder decides, for every value, whether it depends on something a human
typed. Values that do are not written into the tape as constants; they are
stored in slots and read back with `LOADD`.

That is the whole trick. A tape that says `C i 4` is frozen. A tape that says
`LOADD 0` still works when the human types something else.

## The jump structure

The tape is not a flat list. It holds the program's own shape, so a loop is
written down once and the number of times it runs is decided when the program
runs.

A line number in a jump is the line of the tape file, counting the `SLOTS`
header as line 1.

| Instruction | What it does |
|---|---|
| `JMP <line>` | always go to that line |
| `JMPF <line>` | go to that line when the yes/no value on top is false |
| `JMPT <line>` | go to that line when the yes/no value on top is true |

Here is the whole of `examples/branch.py` as a tape:

```
SLOTS 3
C s 6e203d20
INPUT int
STORED 0
LOADD 0
C i 10
CMP >
JMPF 42
C s 626967
LOADD 0
PRINT 2
P
JMP 14
C i 0
STORED 1
C i 0
STORED 2
LOADD 2
LOADD 0
CMP <
JMPF 35
LOADD 1
LOADD 2
OP +
STORED 1
LOADD 2
C i 1
OP +
STORED 2
LOADD 2
LOADD 0
CMP <
JMPF 35
JMP 22
C s 6f7574203d
LOADD 1
PRINT 2
P
LOADD 1
P
RET
C s 736d616c6c
LOADD 0
PRINT 2
P
JMP 14
```

Line 22 is the body of the loop, written down once. Line 34 jumps back to it.
The program that reads this tape is the program the original author wrote.

## The fused instructions

A loop body like `total = total + k` is four instructions in plain form:

```
LOADD 1
LOADD 2
OP +
STORED 1
```

The recorder looks for these patterns and writes them down as one instruction
instead, because the engine does less work per round:

```
SLOTOP + 1 1 2
```

Same for a comparison between two slots (`CMP2`) and for adding a whole
number to a slot (`CONSTOP`). It is the same trick a C compiler plays when it
keeps a value in a register instead of pushing it on the stack.

## The for loop

A `for` loop over a `range()` becomes three instructions:

```
LOADD 0          <- the number of rounds
RANGE 1          <- a range of that many numbers
ITER             <- an iterator over it
FORITER 17       <- the next number, or jump to the end when there is none
```

`RANGE 1` takes the stop, `RANGE 2` takes the start and the stop, `RANGE 3`
takes the start, the stop and the step. The number of rounds is worked out
when the program runs, so the same tape walks a different number of numbers
for a different answer.

## When a branch cannot be translated

A branch whose condition cannot change — `if 3 > 5` — is written down as the
one way it can go. That is not a guess: the condition is fixed.

A branch that *can* change keeps both sides, even if the sample run only went
down one of them. If that other side needs code the recorder cannot translate
(so far: `for` loops, function calls, lists), the tape marks it:

```
UNREC FOR_ITER at offset 124
```

Running into that mark stops the program with a clear message instead of
running something wrong.
