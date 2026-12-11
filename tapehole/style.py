"""How the tool talks in the terminal.

Colours when the terminal can show them, plain words when it cannot. The
NO_COLOR environment variable turns the colours off.
"""
import os
import sys

RESET = "\033[0m"
CYAN = "\033[36m"
GRAY = "\033[90m"
GREEN = "\033[32m"
YELLOW = "\033[33m"
RED = "\033[31m"


def colours():
    """Whether this terminal can show colours."""
    if os.environ.get("NO_COLOR"):
        return False
    if os.environ.get("TERM") == "dumb":
        return False
    try:
        return sys.stdout.isatty()
    except Exception:                       # noqa: BLE001
        return False


def paint(text, colour):
    """Put a colour around the text, when the terminal can show it."""
    if not colours():
        return text
    return colour + text + RESET


def heading(text):
    """The name of the tool and what it is doing."""
    print(paint(text, CYAN))


def step(label):
    """A step of the work, on its own line."""
    print("  %s" % paint(label, GRAY))


def under(text):
    """A detail under a step."""
    print("    %s" % paint(text, GRAY))


def plain(text):
    """Text that says itself, with no colour."""
    print(text)


def good(text):
    print(paint(text, GREEN))


def warn(text):
    print(paint(text, YELLOW))


def bad(text):
    print(paint(text, RED))
