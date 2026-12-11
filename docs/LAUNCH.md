# Launch kit for tapehole

Everything you need to publish the project yourself. Nothing here has been
posted — the wording is ready, the links are filled in.

Repository: https://github.com/jincheng3870682453-hash/tapehole

---

## 1. Hacker News — Show HN

HN rules: the title must begin with "Show HN". The crowd punishes hype; the
posts that break out read like a man page, not a landing page.

### Title (pick one)

```
Show HN: tapehole – Turn a running Python program into a standalone native executable
```

```
Show HN: tapehole – Record Python at runtime, replay it as a 208 KB native binary with type-checked inputs
```

### Body

```text
tapehole turns a Python program into a standalone native executable by recording
what the program actually did, instead of translating what the source says.

Run the program once. A recorder watches it with sys.monitoring and writes down
every instruction. Where the program asked a human for something, the recording
does not store the answer — it leaves a hole. Values that depend on that answer
are kept in numbered slots rather than frozen into constants.

That recording is embedded into a small Rust engine. The result is one binary
that carries its program inside itself:

  * no source code needed (only the ability to run it once)
  * no Python runtime bundled (the binary is ~208 KB; the strings "python",
    "PYTHONHOME" and "libpython" do not appear in it)
  * it still asks for input, exactly where the original did
  * it type-checks what was typed before letting the program continue

    $ ./tapehole
    name = zoe
    n = 6
    rate = 2.5
    hello zoe
    total = 30.0

    $ ./tapehole
    name = zoe
    n = 6
    rate = abc
    [interceptor] not a valid decimal number: "abc"
    [interceptor] blocked here, the program did not continue
    $ echo $?
    2

The same executable gives different answers for different input, and its output
is byte-identical to the original Python program — line endings and UTF-8
included. CI checks that on Windows, Linux and macOS.

Existing tools do part of this. PyInstaller and Nuitka ship Python as an
executable but need the source and bundle the whole interpreter. torch.jit.trace
bakes in the control flow it saw; this one keeps the jumps, so a loop in the
recording still runs as many times as the answer asks for. Partial evaluation
(Ershov 1971, Futamura 1971) is the theory this sits on.

As far as we could find, nobody does all of it at once: no source, no runtime,
input points left open, and a type check at the boundary. The pieces all exist;
the combination is what is new.

Known limitation, stated up front: the language coverage is small. Arithmetic,
comparisons, print, input, int(), float(), range(), local variables, while
loops, for loops over a range, and if/else work. Function calls, lists and
dictionaries do not yet — the recorder stops with a clear error rather than
producing something wrong.
The jump structure is in the tape, so the number of times a loop runs follows
the answer, and the tape does not grow when the loop runs longer.

Source and instructions: https://github.com/jincheng3870682453-hash/tapehole
```

### Notes for posting

- Post as yourself, answer every comment. Undisclosed self-promotion gets
  removed fast.
- The first comment should say plainly what the limitation is and what you plan
  to build next. That is what this crowd respects.
- Best time: US Eastern, roughly 8am-10am, on a weekday.

---

## 2. Reddit

Posting to r/Python, r/rust or r/programming. Each has its own rules about
self-promotion — check the sidebar before posting, and read the rules of the
specific subreddit. Disclose that you are the author.

### r/Python

Title:

```
I made a tool that turns a running Python program into a standalone native
executable, with the input points left open and type-checked
```

Body:

```text
I wanted to hand a small Python tool to a colleague who does not have Python
installed, without shipping 40 MB of interpreter. PyInstaller and Nuitka both
need the source and bundle the whole runtime.

So I built tapehole, which takes a different route: it records what the program
actually did.

Run the program once, and a recorder (using sys.monitoring) writes down every
instruction. Where the program asked for input, the recording leaves a hole
instead of storing the answer. Anything derived from that answer lives in a
numbered slot, so the same recording still works when the human types something
different. The recording is then embedded in a small Rust engine.

The result is one ~208 KB binary with no Python runtime inside (the strings
"python", "PYTHONHOME" and "libpython" do not appear in it), which still asks
for input where the original did, and which type-checks the input before
continuing:

    $ ./tapehole
    name = zoe
    n = 6
    rate = 2.5
    hello zoe
    total = 30.0

    $ ./tapehole
    name = zoe
    n = 6
    rate = abc
    [interceptor] not a valid decimal number: "abc"
    [interceptor] blocked here, the program did not continue
    $ echo $?
    2

Output is byte-identical to the original program, line endings included. CI
covers Windows, Linux and macOS.

The jump structure is in the tape: how many times a loop runs and which branch
an if takes follow the answer, and the tape does not get bigger when the loop
runs longer. What is missing is language coverage — function calls and lists
are not there yet, and the recorder stops with a clear error instead of
quietly producing something wrong.

This is a first release and the Rust engine is still small. I would especially
like to hear what people would actually want to record this way — that is the
part I am least sure about.

Repo: https://github.com/jincheng3870682453-hash/tapehole
```

### r/rust

Same body, but open with the Rust side:

```text
The engine is about 600 lines of dependency-free Rust. It executes a plain-text
tape of instructions with a program counter, so a jump in the tape is a jump in
the program rather than a loop written out again and again. At the INPUT
instruction it reads a line, while at TOINT / TOFLOAT it parses the value in
native code and exits with code 2 if it does not fit the type.

The recording is embedded into the binary with include_str! and a build.rs, so
the produced executable needs nothing beside it. cargo test covers the
arithmetic, the comparisons, the jumps and the type checks.
```

---

## 3. Short announcement (X / Bluesky / Mastodon / newsletter)

```text
tapehole: turn a running Python program into a standalone native executable.

No source needed, no Python runtime bundled (~208 KB), and the input points
stay open with a native type check in front of them.

https://github.com/jincheng3870682453-hash/tapehole
```

---

## 4. One-paragraph description

```text
tapehole records a running Python program and replays it as a standalone
native executable. The recording keeps the places where a human types as open
holes, and the values derived from them as slots, so one executable handles
different input — including how many times a loop runs and which branch an if
takes. A Rust engine sits at each hole, validates the type, and blocks bad
input before the program continues. No source code and no Python runtime are
needed.
```

---

## 5. Where to post, in order

1. **GitHub** — done. Topics are set, the description is written, CI runs on
   three platforms.
2. **Hacker News** — highest ceiling, prepare for hard questions about the
   limitation. Post the limitation in the first comment.
3. **Reddit** — r/Python first (largest audience that cares), then r/rust.
4. **X / Bluesky / Mastodon** — the short announcement, plus a demo GIF of the
   input hole rejecting a bad value.
5. **Dev.to / blog** — a longer write-up of how the recorder decides what is
   dynamic. This one is worth writing even if the thread dies; it is the
   durable asset.
6. **Awesome lists** — a pull request to an "awesome-python" or
   "awesome-rust" list. Small but steady traffic.
7. **Product Hunt** — only if you also make a hosted demo. It rewards polish
   and a landing page, and this project does not need either yet.
