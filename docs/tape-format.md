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

## Known limitation

Control flow is frozen. The recorder writes down the instructions in the order
they happened, so a loop appears as its body repeated once per iteration, and
an `if` appears as the branch that was actually taken.

If the value a human types decides how many times a loop runs, or which branch
an `if` takes, a different input produces a wrong answer. Fixing this means
giving the tape a real jump structure: storing "where to jump" instead of
unrolling the jump.
