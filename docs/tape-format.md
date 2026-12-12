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
| `LIST <n>` | pop `n` values and push them as a list |
| `SUBSCR` | pop an index and a list, push the thing at that place |
| `STORESUBSCR` | pop a value, an index and a list, put the value into the list |
| `LEN` | pop a list or text, push how many items or characters it holds |
| `APPEND` | pop a value and a list, add the value to the end of the list |
| `ITER` | pop a range or a list and push an iterator over it |
| `NOT` | pop a value, push whether it is false |
| `NEG` | pop a number, push the number turned around |
| `DUP <n>` | copy the top `n` values |
| `TOBOOL` | pop a value, push whether it is true |
| `FORMAT` | pop a value, push it as text |
| `CONCAT <n>` | pop `n` values, push them joined together as text |
| `CONTAINS` | pop a thing and a list or a text, push whether it is in there |
| `CALLFN <name> <n>` | pop `n` arguments, push the result of the function |
| `METHOD <name> <n>` | pop `n` arguments and the object, push the result of the method |
| `FORITER <line>` | take the next thing from the iterator; jump to that line when there is none |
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

Here is the whole of `examples/loopcount.py` as a tape:

```
SLOTS 3
C s 6e203d20
INPUT int
STORED 0
SET 1 0
SET 2 0
JMPF2 < 2 0 10
SLOTOP + 1 1 2
INCRJMP < 2 0 1 8 10
C s 6f7574203d
LOADD 1
PRINTD 2
RET
```

Line 8 is the body of the loop, written down once. Line 9 jumps back to it.
The program that reads this tape is the program the original author wrote: the
loop runs as many rounds as the number the human typed.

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

The recorder goes a step further and joins the pieces of a loop together. In
the tape above, the whole round of the loop is two instructions: `SLOTOP`
does the addition, and `INCRJMP` counts up and decides whether to go round
again. Neither of them touches the stack, so a round of the loop costs almost
nothing.

### The whole fused set

| Instruction | Meaning |
|---|---|
| `SLOTOP <op> <dst> <a> <b>` | slot `dst` = slot `a` <op> slot `b` |
| `CONSTOP <op> <dst> <a> <k>` | slot `dst` = slot `a` <op> the whole number `k` |
| `OP2 <op> <a> <b>` | push slot `a` <op> slot `b` |
| `OP1C <op> <a> <k>` | push slot `a` <op> the whole number `k` |
| `CMP2 <cmp> <a> <b>` | push slot `a` <cmp> slot `b` |
| `CMP2C <cmp> <a> <k>` | push slot `a` <cmp> the whole number `k` |
| `JMPF2 <cmp> <a> <b> <line>` | jump to `line` when slot `a` <cmp> slot `b` is false |
| `JMPT2 <cmp> <a> <b> <line>` | jump to `line` when slot `a` <cmp> slot `b` is true |
| `JMPF2C <cmp> <a> <k> <line>` | jump to `line` when slot `a` <cmp> the whole number `k` is false |
| `JMPT2C <cmp> <a> <k> <line>` | jump to `line` when slot `a` <cmp> the whole number `k` is true |
| `JMP2 <cmp> <a> <b> <yes> <no>` | go to `yes` when slot `a` <cmp> slot `b` is true, otherwise to `no` |
| `JMP2C <cmp> <a> <k> <yes> <no>` | the same, against a whole number |
| `INCRJMP <cmp> <d> <b> <k> <yes> <no>` | slot `d` += `k`, then compare slot `d` <cmp> slot `b` |
| `INCRJMPC <cmp> <d> <k> <m> <yes> <no>` | slot `d` += `k`, then compare slot `d` <cmp> the whole number `m` |
| `FORISTORE <slot> <line>` | take the next item of the iterator into `slot`; jump to `line` when there is none |
| `MOVE <dst> <src>` | slot `dst` = slot `src` |
| `SET <dst> <k>` | slot `dst` = the whole number `k` |
| `PRINTD <n>` | pop `n` values and print them, space separated, without leaving a None behind |
| `SLOTOPJ <op> <dst> <a> <b> <line>` | slot `dst` = slot `a` <op> slot `b`, then jump to `line` |
| `CONSTOPJ <op> <dst> <a> <k> <line>` | slot `dst` = slot `a` <op> the whole number `k`, then jump to `line` |
| `MOVEJ <dst> <src> <line>` | slot `dst` = slot `src`, then jump to `line` |
| `SETJ <dst> <k> <line>` | slot `dst` = the whole number `k`, then jump to `line` |
| `STOREDJ <slot> <line>` | pop a value into `slot`, then jump to `line` |
| `OP1CCMP <op> <cmp> <a> <k> <m>` | push (slot `a` <op> the whole number `k`) <cmp> the whole number `m` |
| `CALL <line> <base> <n>` | call the function that starts at `line`, putting the `n` arguments into its slots from `base` on |

A jump that names two places replaces a comparison and the two jumps that
followed it. The engine reads the slot once and goes straight to the right
line, so the comparison never has to sit on the stack.

An instruction that ends a loop can carry the jump back with it. The `J`
instructions do the same work and then go straight to the next round, so a
loop that ends with an assignment does not need a jump of its own. That is
one instruction less on every round of the loop.

## Functions

A function of the recorded program gets its own stretch of slots and its own
blocks. A call says which function it is going to:

```
CALL 15 1 1     <- call the function at line 15, one argument, into slot 1
```

The arguments come off the stack and go into the slots of the function, first
one into slot `base`, second into `base + 1`, and so on. The engine keeps
the list of places to come back to, so a function that calls itself works: the
list grows on the way in and shrinks on the way out.

The result comes back on the stack. A function that returns nothing leaves
nothing there.

## Lists

A list is a thing that can change, so it is never written down as a constant.
It lives in a slot, and the slot holds the list itself.

```
C i 10
C i 20
C i 30
LIST 3          <- the three numbers, as a list
STORED 1
```

Reading and writing a place in it are two instructions:

```
LOADD 1         <- the list
C i 0           <- the place
SUBSCR          <- the thing that is there
```

`STORESUBSCR` does the same with a value on top, and puts that value into the
list. `LEN` pushes how many things the list holds, and `APPEND` puts one
more at the end.

A `for` loop over a list is the same three instructions as over a range, with
`ITER` making an iterator over the list:

```
LOADD 1
ITER
FORITER 22
```

The iterator keeps its place in the list, so a loop over a list that grows
while it is walked sees the new things, the way Python does it.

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

When the loop body starts by putting the number into a slot, the two
instructions become one:

```
FORISTORE 1 17  <- the next number goes straight into slot 1
```

Here is the whole of `examples/forloop.py` as a tape. The body of the loop
is two instructions: one takes the next number, the other adds it and goes
round again.

```
SLOTS 3
C s 6e203d20
INPUT int
STORED 0
SET 1 0
LOADD 0
RANGE 1
ITER
FORISTORE 2 11
SLOTOPJ + 1 1 2 9
P
C s 73756d203d
LOADD 1
PRINTD 2
RET
```

## Words

Text, and the things people do with it, are recorded too.

A piece of text with a name written into it, an f-string, is put together
out of its pieces and joined:

```
C s 68656c6c6f20
LOADD 1
FORMAT
CONCAT 2
```

`FORMAT` writes a value the way Python writes it. `CONCAT` joins the pieces
of the text together.

A method on a text or on a list is one instruction. The name says which one:

```
LOADD 1
METHOD upper 0
```

The engine knows these methods:

| On a text | On a list |
|---|---|
| `upper`, `lower`, `title`, `capitalize` | `append`, `insert`, `pop`, `remove` |
| `strip`, `lstrip`, `rstrip` | `clear`, `extend`, `reverse`, `sort` |
| `split`, `rsplit`, `join` | `count`, `index`, `copy` |
| `replace`, `find`, `rfind`, `count` | |
| `startswith`, `endswith` | |
| `zfill`, `removeprefix`, `removesuffix` | |
| `isdigit`, `isalpha`, `isspace`, `isupper`, `islower` | |

And these functions:

`CALLFN <name> <n>` calls one of them: `abs`, `round`, `min`, `max`,
`sum`, `bool`, `str`, `type`, `ord`, `chr`, `sorted`.

`not`, `and` and `or` come out as jumps, the way Python compiles them.
The value that comes out of an `and` or an `or` is whichever side the
program took, and the tape keeps both sides:

```
LOADD 1
DUP 1
TOBOOL
JMPF 14
P
LOADD 2
```

Line 4 jumps to line 14 when the value is false, and the value of the whole
expression is the one that was on the stack.

## When a branch cannot be translated

A branch whose condition cannot change (`if 3 > 5`) is written down as the
one way it can go. That is not a guess: the condition is fixed.

A branch that *can* change keeps both sides, even if the sample run only went
down one of them. If that other side needs code the recorder cannot translate
(so far: dictionaries and classes), the tape marks it:

```
UNREC FOR_ITER at offset 124
```

Running into that mark stops the program with a clear message instead of
running something wrong.
