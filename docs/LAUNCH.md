# Launch kit for tapehole

Everything you need to publish this yourself. Nothing here has been posted; the wording is ready and the links are filled in.

Repository: https://github.com/jincheng3870682453-hash/tapehole

---

## 0. The clip

There are three files that go with the posts:

| file | what it is |
|---|---|
| `docs/media/demo-en.mp4` | 78 seconds, with the English narration |
| `docs/media/demo-zh.mp4` | 88 seconds, with the Chinese narration |
| `docs/media/demo.gif` | the same session without the sound, for the places that take a picture |

The video is the build, the questions, and the moment the gate stops a
decimal that is not a decimal. Everything in it is a real run: the numbers
came out of the recorder and out of the finished executable.

The narration is in `docs/media/narration.en.txt` and
`docs/media/narration.zh.txt`, and `scripts/make_video.py` puts the video
back together from the pictures and the recording.

---

## 1. Hacker News

The title has to start with "Show HN". Keep the body short and specific. People here punish marketing and reward a man page.

### Title

```
Show HN: tapehole - turn a running Python program into a standalone executable
```

### Body

```text
tapehole turns a Python program into a standalone executable by recording what
the program does instead of translating what the source says.

It runs your program once. A recorder watches it with sys.monitoring and writes
down every instruction, including the jumps. Where the program asked a human
for something, the recording leaves a hole rather than the answer. Values
that depend on that answer are kept in slots instead of constants, so the same
recording still works when someone types something different.

That recording is compiled into a small Rust engine. The result is one
binary that carries its program inside itself:

  * no source code needed, only the ability to run it once
  * no Python runtime bundled, about 260 KB
  * it asks for input where the original did
  * it checks the type before letting the program continue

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

The same binary gives different answers for different input, and the output is
byte-identical to the original Python program, line endings and UTF-8
included. CI checks that on Windows, Linux and macOS.

It is also quicker than the Python it came from, which I did not expect:

  a small script   0.043 s against 0.007 s
  a tight loop     0.737 s against 0.176 s
  a for loop       0.515 s against 0.149 s

The control flow is not frozen either. A while loop is written down once and
the recording says where to jump, so the number of rounds and the branch
taken are decided while the program runs. That is the part I had to build
twice.

Functions of the program's own come along too, recursion included, and so do
lists: a literal, a place in it, len(), append(), and a for loop over one.

What is missing: dictionaries, classes, exceptions, comprehensions. The
recorder stops with an error on those rather than producing something wrong.

PyInstaller and Nuitka ship Python as an executable but need the source and
bundle the whole interpreter. torch.jit.trace bakes in the control flow it
saw. Partial evaluation (Ershov 1971) is the theory this sits on.

The combination is what I could not find anywhere else: no source, no runtime,
input points left open, and a type check at the boundary.

Source and instructions: https://github.com/jincheng3870682453-hash/tapehole
```

### Notes for posting

- Post as yourself and answer every comment. Undisclosed self-promotion gets
  removed fast.
- Say what is missing in the first comment. That is what this crowd respects.
- Weekday, US Eastern, roughly 8am to 10am.

---

## 2. Reddit

Check the sidebar before posting. Each sub has its own rules about
self-promotion, and disclose that you are the author.

### r/Python

Title:

```
I made a tool that turns a running Python program into a standalone
executable, with the input points left open and type-checked
```

Body:

```text
I wanted to hand a small Python tool to a colleague who does not have Python
installed, without shipping 40 MB of interpreter. PyInstaller and Nuitka both
need the source and bundle the whole runtime.

So I built tapehole, which takes a different route. It records what the
program did.

Run the program once, and a recorder watches it with sys.monitoring and writes
down every instruction. Where the program asked for input, the recording
leaves a hole instead of the answer. Anything derived from that answer lives
in a slot, so the same recording still works when the human types something
different. The recording is then compiled into a small Rust engine.

The result is one ~260 KB binary with no Python runtime inside. It still asks
for input where the original did, and it type-checks the input before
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

The part I did not expect to be hard was control flow. The first version
froze it, so a loop was written out once per iteration. The tape keeps the
jumps now, so a loop is written down once and the number of rounds follows
the answer.

Functions of the program's own come along too, recursion included, and so do
lists: a literal, a place in it, len(), append(), and a for loop over one.

What is missing: dictionaries, classes, exceptions, comprehensions. The
recorder stops with an error on those instead of quietly producing something
wrong.

This is a first release and the Rust engine is still small. I would especially
like to hear what people would actually want to record this way. That is the
part I am least sure about.

Repo: https://github.com/jincheng3870682453-hash/tapehole
```

### r/rust

Same body, but open with the Rust side:

```text
The engine is a small, dependency-free Rust program. It walks a plain-text
tape of instructions with a program counter, so a jump in the tape is a jump
in the program rather than a loop written out again and again. At each INPUT
instruction it reads a line, converts and checks it against the hole's
declared or overridden type in native code, and exits with code 2 when it
does not fit.

The recording is embedded into the binary with include_str! and a build.rs, so
the produced executable needs nothing beside it. cargo test covers the
arithmetic, the comparisons, the jumps and the type checks.
```

---

## 3. Short announcement

```text
tapehole: turn a running Python program into a standalone executable.

No source needed, no Python runtime bundled (~260 KB), and the input points
stay open with a type check in front of them. Functions and lists come along.

https://github.com/jincheng3870682453-hash/tapehole
```

---

## 4. One paragraph

```text
tapehole records a running Python program and compiles it into a standalone
executable. The recording leaves the places where a human types open, and
keeps the values derived from them in slots, so one executable handles
different input, including how many times a loop runs and which branch an if
takes. A Rust engine checks the type at each hole and blocks bad input before
the program continues. No source code, no Python runtime.
```

---

## 5. Where to post, in order

1. **GitHub**: done. Description and topics are set, CI runs on three
   platforms.
2. **Hacker News**: highest ceiling, prepare for hard questions about what
   is missing. Put the limitations in the first comment.
3. **Reddit**: r/Python first, then r/rust.
4. **X / Bluesky / Mastodon**: the short announcement, plus a short clip of
   the input hole rejecting a bad value.
5. **Dev.to / blog**: a longer write-up of how the recorder decides what is
   dynamic and how it keeps the jumps. Worth writing even if the thread dies.
6. **Awesome lists**: a pull request to an "awesome-python" or "awesome-rust"
   list. Small but steady traffic.
7. **Product Hunt**: only if you also make a hosted demo. It rewards polish
   and a landing page, and this project does not need either yet.
