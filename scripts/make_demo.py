#!/usr/bin/env python3
"""Make the pictures that go with the project.

The session that is shown is a real one: the numbers come from running the
recorder and the finished executable, and the mark is the same one the
terminal prints. The frames are drawn with ffmpeg, so the same text is used
for the still and for the video.

Usage:
    python scripts/make_demo.py
"""
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "docs", "media")
TEXT = os.path.join(ROOT, "docs", "media", "text")

sys.path.insert(0, ROOT)
from tapehole import mark                # noqa: E402

WIDTH = 1280
HEIGHT = 720
FPS = 15

FONT = r"C:\Windows\Fonts\consola.ttf"

# The colours of the terminal window.
CMD = "0x8AE7F0"
OUT_C = "0x9AA7B8"
DIM = "0x64748B"
OK = "0x7EE787"
ERR = "0xF472B6"

# The session, as it really happened. Each line says how long it waits
# before it turns up, in frames.
LINES = [
    ("  +-----------------------------------------+", CMD, 0),
    ("  |  o | o | o | o | o | o | o | o | o | o  |", CMD, 2),
    ("  +-----------------------------------------+", CMD, 2),
    ("  |                  ( o )                  |", CMD, 2),
    ("  +-----------------------------------------+", CMD, 2),
    ("                   tapehole                  ", CMD, 6),
    ("", OUT_C, 4),
    ("tapehole  examples\\\\demo.py", CMD, 2),
    ("", OUT_C, 4),
    ("  recording", DIM, 2),
    ("    35 instructions, 3 holes, 1 jump, 7 blocks, "
     "1 function, 5 slots", DIM, 10),
    ("  compiling", DIM, 8),
    ("    the native engine", DIM, 8),
    ("  packaging", DIM, 8),
    ("    dist\\\\tapehole.exe  (260 KB)", OK, 8),
    ("", OUT_C, 4),
    ("done", OK, 6),
    ("$ ./dist/tapehole.exe", CMD, 10),
    ("name = zoe", OUT_C, 6),
    ("n = 6", OUT_C, 4),
    ("rate = 2.5", OUT_C, 4),
    ("hello zoe", OK, 6),
    ("total = 30.0", OK, 8),
    ("$ ./dist/tapehole.exe", CMD, 10),
    ("name = zoe", OUT_C, 6),
    ("n = 6", OUT_C, 4),
    ("rate = abc", OUT_C, 4),
    ('[interceptor] not a valid decimal number: "abc" '
     '(this hole wants a float)', ERR, 8),
    ("[interceptor] blocked here, the program did not continue", ERR, 8),
]

HOLD = 40

# Where the text sits, and how big it is.
TEXT_X = 90
TEXT_Y = 112
TEXT_STEP = 20
TEXT_SIZE = 16


def timings():
    """The frame each line turns up on."""
    out = []
    at = 0
    for _, _, wait in LINES:
        at += wait
        out.append(at)
    return out


def have_ffmpeg():
    return shutil.which("ffmpeg") is not None


def esc(path):
    """Make a path safe to sit inside an ffmpeg filter option.

    A colon ends an option, and a Windows path starts with one, so the
    colon has to be escaped and the whole thing wrapped in quotes.
    """
    text = path.replace("\\", "/")
    text = text.replace(":", "\\:")
    return "'" + text + "'"


def write_text_files():
    if os.path.isdir(TEXT):
        shutil.rmtree(TEXT)
    os.makedirs(TEXT)
    for n, (line, _, _) in enumerate(LINES):
        with open(os.path.join(TEXT, "line%02d.txt" % n), "w",
                  encoding="utf-8") as f:
            f.write(line)


def filters(reveal=True):
    """The filter chain: a background, a window, and the lines of text.

    With reveal on, every line shows up at its own moment, which is what
    the video needs. The still wants them all at once.
    """
    parts = [
        "drawbox=x=56:y=60:w=1168:h=640:color=0x05080F:t=fill",
        "drawbox=x=56:y=60:w=1168:h=44:color=0x121A2B:t=fill",
        "drawtext=fontfile=%s:text='| o |':x=84:y=64:fontsize=22:"
        "fontcolor=0xF472B6" % esc(FONT),
        "drawtext=fontfile=%s:text='tapehole':x=168:y=68:fontsize=20:"
        "fontcolor=0x64748B" % esc(FONT),
    ]
    for n, (_, colour, _) in enumerate(LINES):
        y = TEXT_Y + n * TEXT_STEP
        when = ""
        if reveal:
            when = ":enable='gte(n\\,%d)'" % timings()[n]
        parts.append(
            "drawtext=fontfile=%s:textfile=%s:"
            "x=%d:y=%d:fontsize=%d:fontcolor=%s%s"
            % (esc(FONT), esc(os.path.join(TEXT, "line%02d.txt" % n)),
               TEXT_X, y, TEXT_SIZE, colour, when))
    return ",".join(parts)


def run(args):
    proc = subprocess.run(args, cwd=ROOT, capture_output=True, text=True)
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr[-2000:])
        raise SystemExit("ffmpeg failed")


def main():
    if not have_ffmpeg():
        raise SystemExit("ffmpeg is needed to make the pictures")
    if not os.path.exists(FONT):
        raise SystemExit("%s is needed to make the pictures" % FONT)
    os.makedirs(OUT, exist_ok=True)
    write_text_files()

    total = timings()[-1] + HOLD
    seconds = total / FPS + 1

    # the still
    run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
         "-f", "lavfi", "-i",
         "gradients=s=%dx%d:c0=0x0B1220:c1=0x182236:d=1" % (WIDTH, HEIGHT),
         "-vf", filters(reveal=False), "-frames:v", "1",
         os.path.join(OUT, "demo.png")])

    # the video
    run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
         "-f", "lavfi", "-i",
         "gradients=s=%dx%d:c0=0x0B1220:c1=0x182236:d=%g:r=%d"
         % (WIDTH, HEIGHT, seconds, FPS),
         "-vf", filters(reveal=True), "-frames:v", str(total),
         "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "22",
         os.path.join(OUT, "demo.mp4")])

    # and a small one for the places that like a picture
    run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
         "-i", os.path.join(OUT, "demo.mp4"),
         "-vf", "fps=12,scale=720:-1:flags=lanczos,split[a][b];"
                "[a]palettegen=max_colors=128[p];[b][p]paletteuse=dither=bayer",
         os.path.join(OUT, "demo.gif")])

    for name in ("demo.png", "demo.mp4", "demo.gif"):
        path = os.path.join(OUT, name)
        print("%-10s %6d KB" % (name, os.path.getsize(path) // 1024))


if __name__ == "__main__":
    main()
