# Contributing to tapehole

Thanks for looking at this. The project is early, so small focused pull
requests are the easiest to merge.

## Getting set up

You need Python 3.12+ and a Rust toolchain (`rustup`).

```bash
git clone https://github.com/jincheng3870682453-hash/tapehole
cd tapehole
python scripts/test_e2e.py
```

That command records an example program, compiles it and checks the result
against Python. It is the same check CI runs.

## What a good change looks like

- **The end-to-end test still passes.** It is the definition of "working".
- **New Python operations are handled in both places.** If you add support for
  a new opcode, the recorder (`tapehole/recorder.py`) and the engine
  (`engine/src/main.rs`) must agree on it.
- **Keep the tape format readable.** It is plain text on purpose, so a person
  can open it and see what happened. If you add an opcode, document it in
  `docs/tape-format.md`.
- **Rust code is formatted.** `cargo fmt` before you push.

## Known gaps

The current limits are listed in
[What does not work yet](README.md#what-does-not-work-yet). They include
dictionaries, classes, exception handling, comprehensions, slicing, calls to
functions in another file, and general tuple values. The recorder stops with
a clear error on unsupported code instead of quietly producing something
wrong.

## Reporting a bug

Please include:

- the Python program you recorded
- the inputs you used for the recording
- what the executable printed
- what you expected instead

## License

By contributing you agree that your work is licensed under the MIT license.
