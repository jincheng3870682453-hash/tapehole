#!/usr/bin/env python3
"""Make the video that goes with the project.

The narration is read out loud and every line of it sits on the screen
next to a picture that matches it. The pictures are drawn with ffmpeg, so
the same script makes the still frames and the video.

Usage:
    python scripts/make_video.py --lang en --audio %TEMP%/tapehole_audio
"""
import argparse
import os
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MEDIA = os.path.join(ROOT, "docs", "media")

sys.path.insert(0, ROOT)
from tapehole import mark                # noqa: E402

WIDTH = 1280
HEIGHT = 720
FPS = 30
GAP = 0.3

LATIN = r"C:\Windows\Fonts\consola.ttf"
CJK = r"C:\Windows\Fonts\msyh.ttc"

# The colours of the terminal window.
CMD = "0x8AE7F0"
OUT_C = "0x9AA7B8"
DIM = "0x64748B"
OK = "0x7EE787"
ERR = "0xF472B6"
YEL = "0xF5C451"

# The window: where each part sits.
WIN_X = 56
WIN_Y = 96
WIN_W = 1168
WIN_H = 392
TERM_Y = 152
TERM_STEP = 30
TERM_SIZE = 20
BAR_Y = 520
BAR_H = 150


def end_slide():
    """The last picture: the mark, drawn in plain characters."""
    lines = [("", OUT_C)]
    for row in mark.with_name().split("\n"):
        lines.append((row, CMD))
    lines.append(("", OUT_C))
    lines.append(("github.com/jincheng3870682453-hash/tapehole", OK))
    return lines


def slides(lang):
    """The pictures, one for each line of the narration.

    Every slide is a list of terminal lines, each with the colour it is
    drawn in, and the line of narration that goes with it.
    """
    if lang == "zh":
        build = [
            ("$ pyinstaller --onefile your_tool.py", CMD),
            ("  40 MB, ships CPython inside", DIM),
            ("$ nuitka your_tool.py", CMD),
            ("  20 MB, still links the CPython API", DIM),
        ]
        route = [
            ("$ python -m tapehole build examples/demo.py", CMD),
            ("", OUT_C),
            ("tapehole  examples/demo.py", CMD),
        ]
        hole = [
            ("SLOTS 3", DIM),
            ('C s 6e203d20        <- "n = "', OUT_C),
            ("INPUT int           <- the hole", YEL),
            ("STORED 0", OUT_C),
        ]
        slots = [
            ("LOADD 0             <- slot 0, not a constant", OUT_C),
            ("SLOTOP + 1 1 2      <- total = total + k", OUT_C),
            ("INCRJMP < 2 0 1 8 10", OUT_C),
        ]
        rust = [
            ("$ cargo build --release", CMD),
            ("engine/src/main.rs   dependency-free Rust", DIM),
            ('build.rs: include_str!("tape.txt")', OUT_C),
        ]
        size = [
            ("dist\\\\tapehole.exe", CMD),
            ("  260 KB", OK),
            ("  no source code", DIM),
            ("  no Python runtime", DIM),
        ]
        ask = [
            ("$ ./dist/tapehole.exe", CMD),
            ("name = zoe", OUT_C),
        ]
        check = [
            ("n = 6", OUT_C),
            ("rate = 2.5", OUT_C),
        ]
        refuse = [
            ("$ ./dist/tapehole.exe", CMD),
            ("name = zoe", OUT_C),
            ("n = 6", OUT_C),
            ("rate = abc", OUT_C),
            ('[interceptor] not a valid decimal number: "abc"', ERR),
            ("[interceptor] blocked here, the program did not continue", ERR),
            ("$ echo $?", CMD),
            ("2", OUT_C),
        ]
        rounds = [
            ("JMPF2 < 2 0 10      <- is k < n?", OUT_C),
            ("SLOTOP + 1 1 2", OUT_C),
            ("INCRJMP < 2 0 1 8 10  <- k = k + 1; again if k < n", OUT_C),
            ("", OUT_C),
            ("one loop body, any number of rounds", DIM),
        ]
        same = [
            ("$ python examples/demo.py > a.txt", CMD),
            ("$ ./dist/tapehole.exe > b.txt", CMD),
            ("$ cmp a.txt b.txt", CMD),
            ("no differences", OK),
        ]
        missing = [
            ("still to do:", DIM),
            ("  dictionaries", OUT_C),
            ("  classes", OUT_C),
            ("  exceptions", OUT_C),
            ("  comprehensions", OUT_C),
        ]
        stop = [
            ("$ python -m tapehole build dict_demo.py", CMD),
            ("[recorder] cannot translate BUILD_MAP at offset 42", ERR),
            ("", OUT_C),
            ("it stops, it does not guess", DIM),
        ]
        end = end_slide()
    else:
        build = [
            ("$ pyinstaller --onefile your_tool.py", CMD),
            ("  40 MB, ships CPython inside", DIM),
            ("$ nuitka your_tool.py", CMD),
            ("  20 MB, still links the CPython API", DIM),
        ]
        route = [
            ("$ python -m tapehole build examples/demo.py", CMD),
            ("", OUT_C),
            ("tapehole  examples/demo.py", CMD),
        ]
        hole = [
            ("SLOTS 3", DIM),
            ('C s 6e203d20        <- "n = "', OUT_C),
            ("INPUT int           <- the hole", YEL),
            ("STORED 0", OUT_C),
        ]
        slots = [
            ("LOADD 0             <- slot 0, not a constant", OUT_C),
            ("SLOTOP + 1 1 2      <- total = total + k", OUT_C),
            ("INCRJMP < 2 0 1 8 10", OUT_C),
        ]
        rust = [
            ("$ cargo build --release", CMD),
            ("engine/src/main.rs   dependency-free Rust", DIM),
            ('build.rs: include_str!("tape.txt")', OUT_C),
        ]
        size = [
            ("dist\\\\tapehole.exe", CMD),
            ("  260 KB", OK),
            ("  no source code", DIM),
            ("  no Python runtime", DIM),
        ]
        ask = [
            ("$ ./dist/tapehole.exe", CMD),
            ("name = zoe", OUT_C),
        ]
        check = [
            ("n = 6", OUT_C),
            ("rate = 2.5", OUT_C),
        ]
        refuse = [
            ("$ ./dist/tapehole.exe", CMD),
            ("name = zoe", OUT_C),
            ("n = 6", OUT_C),
            ("rate = abc", OUT_C),
            ('[interceptor] not a valid decimal number: "abc"', ERR),
            ("[interceptor] blocked here, the program did not continue", ERR),
            ("$ echo $?", CMD),
            ("2", OUT_C),
        ]
        rounds = [
            ("JMPF2 < 2 0 10      <- is k < n?", OUT_C),
            ("SLOTOP + 1 1 2", OUT_C),
            ("INCRJMP < 2 0 1 8 10  <- k = k + 1; again if k < n", OUT_C),
            ("", OUT_C),
            ("one loop body, any number of rounds", DIM),
        ]
        same = [
            ("$ python examples/demo.py > a.txt", CMD),
            ("$ ./dist/tapehole.exe > b.txt", CMD),
            ("$ cmp a.txt b.txt", CMD),
            ("no differences", OK),
        ]
        missing = [
            ("still to do:", DIM),
            ("  dictionaries", OUT_C),
            ("  classes", OUT_C),
            ("  exceptions", OUT_C),
            ("  comprehensions", OUT_C),
        ]
        stop = [
            ("$ python -m tapehole build dict_demo.py", CMD),
            ("[recorder] cannot translate BUILD_MAP at offset 42", ERR),
            ("", OUT_C),
            ("it stops, it does not guess", DIM),
        ]
        end = end_slide()
    return [build, route, hole, slots, rust, size, ask, check, refuse, rounds,
            same, missing, stop, end]


def esc(path):
    """Make a path safe to sit inside an ffmpeg filter option."""
    text = path.replace("\\", "/").replace(":", "\\:")
    return "'" + text + "'"


def wrap(text, width):
    """Break a line of text into lines that fit the screen."""
    words = text.split(" ")
    lines = []
    cur = ""
    for word in words:
        trial = word if not cur else cur + " " + word
        if len(trial) > width and cur:
            lines.append(cur)
            cur = word
        else:
            cur = trial
    if cur:
        lines.append(cur)
    return lines


def caption_font(text, cjk):
    """A size of text that keeps the caption on two lines."""
    sizes = [30, 27, 25, 23, 21] if not cjk else [30, 28, 26, 24, 22]
    for size in sizes:
        width = int(1100 / (size * (1.0 if cjk else 0.55)))
        if len(text) <= width * 2:
            return size, width
    return sizes[-1], int(1100 / (sizes[-1] * (1.0 if cjk else 0.55)))


def slide_filter(lines, caption, font, work, cjk):
    """The filter chain that draws one slide."""
    parts = [
        "drawbox=x=%d:y=%d:w=%d:h=%d:color=0x05080F:t=fill"
        % (WIN_X, WIN_Y, WIN_W, WIN_H),
        "drawbox=x=%d:y=%d:w=%d:h=40:color=0x121A2B:t=fill"
        % (WIN_X, WIN_Y, WIN_W),
        "drawtext=fontfile=%s:text='| o |':x=84:y=100:fontsize=22:"
        "fontcolor=0xF472B6" % esc(font),
        "drawtext=fontfile=%s:text='tapehole':x=168:y=104:fontsize=20:"
        "fontcolor=0x64748B" % esc(font),
    ]
    for i, (text, colour) in enumerate(lines):
        if not text:
            continue
        path = os.path.join(work, "term%02d.txt" % i)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        parts.append(
            "drawtext=fontfile=%s:textfile=%s:x=90:y=%d:fontsize=%d:"
            "fontcolor=%s" % (esc(font), esc(path), TERM_Y + i * TERM_STEP,
                              TERM_SIZE, colour))
    parts.append("drawbox=x=%d:y=%d:w=%d:h=%d:color=0x0A1020:t=fill"
                 % (WIN_X, BAR_Y, WIN_W, BAR_H))
    size, width = caption_font(caption, cjk)
    cap_path = os.path.join(work, "caption.txt")
    with open(cap_path, "w", encoding="utf-8") as f:
        f.write("\n".join(wrap(caption, width)))
    parts.append(
        "drawtext=fontfile=%s:textfile=%s:x=90:y=%d:fontsize=%d:"
        "fontcolor=0xE6EDF7:line_spacing=10"
        % (esc(font), esc(cap_path), BAR_Y + (BAR_H - size * 3) // 2, size))
    return ",".join(parts)


def run(args):
    proc = subprocess.run(args, cwd=ROOT, capture_output=True, text=True)
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr[-3000:])
        raise SystemExit("ffmpeg failed")


def duration(path):
    proc = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "csv=p=0", path], capture_output=True, text=True)
    return float(proc.stdout.strip())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--lang", default="en", choices=["en", "zh"])
    ap.add_argument("--audio", required=True,
                    help="the folder holding the recorded narration")
    ap.add_argument("--out", default=None)
    args = ap.parse_args()

    if not shutil.which("ffmpeg"):
        raise SystemExit("ffmpeg is needed to make the video")

    cjk = args.lang == "zh"
    font = CJK if cjk else LATIN
    if not os.path.exists(font):
        raise SystemExit("%s is needed to make the video" % font)

    narration = open(os.path.join(MEDIA, "narration.%s.txt" % args.lang),
                     encoding="utf-8").read().strip().split("\n")
    pictures = slides(args.lang)
    if len(narration) != len(pictures):
        raise SystemExit("the narration and the slides do not match")

    work = os.path.join(MEDIA, "work", args.lang)
    if os.path.isdir(work):
        shutil.rmtree(work)
    os.makedirs(work)

    # the recorded lines, and how long each one takes
    clips = []
    for i, line in enumerate(narration):
        path = os.path.join(args.audio,
                            ("n%02d.mp3" if not cjk else "z%02d.mp3")
                            % (i + 1))
        if not os.path.exists(path):
            raise SystemExit("missing %s" % path)
        clips.append(path)

    lengths = [duration(p) for p in clips]
    starts = []
    at = 0.0
    for i, length in enumerate(lengths):
        starts.append(at)
        at += length + GAP
    total = starts[-1] + lengths[-1]

    # one picture per line of the narration
    slides_paths = []
    for i, (lines, caption) in enumerate(zip(pictures, narration)):
        path = os.path.join(work, "slide%02d.png" % (i + 1))
        vf = slide_filter(lines, caption, font, work, cjk)
        run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
             "-f", "lavfi", "-i",
             "gradients=s=%dx%d:c0=0x0B1220:c1=0x182236:d=1" % (WIDTH, HEIGHT),
             "-vf", vf, "-frames:v", "1", path])
        slides_paths.append(path)

    # the narration, with a short pause between the lines
    args_ff = ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error"]
    for path in clips:
        args_ff += ["-i", path]
    chains = []
    labels = []
    for i in range(len(clips)):
        delay = 0 if i == 0 else int(GAP * 1000)
        chains.append("[%d:a]adelay=%d[a%d]" % (i, delay, i))
        labels.append("[a%d]" % i)
    chains.append("%sconcat=n=%d:v=0:a=1[out]" % ("".join(labels), len(clips)))
    audio = os.path.join(work, "narration.mp3")
    run(args_ff + ["-filter_complex", ";".join(chains), "-map", "[out]",
                   "-ar", "44100", audio])

    # the pictures, one after the other
    listing = os.path.join(work, "slides.txt")
    with open(listing, "w", encoding="utf-8") as f:
        for i, path in enumerate(slides_paths):
            f.write("file '%s'\n" % path.replace("\\", "/"))
            f.write("duration %s\n" % (starts[i + 1] - starts[i]
                                        if i + 1 < len(starts) else lengths[i]))
        f.write("file '%s'\n" % slides_paths[-1].replace("\\", "/"))

    out = args.out or os.path.join(MEDIA, "demo-%s.mp4" % args.lang)
    run(["ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
         "-f", "concat", "-safe", "0", "-i", listing,
         "-i", audio,
         "-vf", "fps=%d,format=yuv420p" % FPS,
         "-c:v", "libx264", "-crf", "22", "-preset", "medium",
         "-c:a", "aac", "-b:a", "128k",
         "-shortest", out])
    print("%-16s %6d KB  %.1f s" % (os.path.basename(out),
                                    os.path.getsize(out) // 1024, total))


if __name__ == "__main__":
    main()
