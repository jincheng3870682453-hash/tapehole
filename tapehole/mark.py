"""The tapehole mark, drawn with plain characters.

No images, no fonts, no colour. The same shape shows up in the terminal,
in the README, and on the end card of the video.
"""

# The tape, with its sprocket holes along the top, and the hole that the
# program leaves for the human to fill in.
_TAPE = [
    "+-----------------------------------------+",
    "|  o | o | o | o | o | o | o | o | o | o  |",
    "+-----------------------------------------+",
    "|                  ( o )                  |",
    "+-----------------------------------------+",
]

WIDTH = len(_TAPE[0])

MARK = "\n".join(_TAPE)


def with_name(name="tapehole", indent="  "):
    """The mark with the name underneath, centred."""
    pad = WIDTH - len(name)
    line = indent + " " * (pad // 2) + name + " " * (pad - pad // 2)
    body = indent + MARK.replace("\n", "\n" + indent)
    return body + "\n" + line
