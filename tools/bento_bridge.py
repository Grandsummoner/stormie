#!/usr/bin/env python3
"""Feed bento_mirror.py from a bento over USB: frame.png and state.json.

    pip install pyserial pillow numpy
    python bento_bridge.py                     writes into .\\bento_dumps
    python bento_bridge.py --port COM5 --watch-dir D:\\somewhere

Each file is written beside the old one and renamed over it, so it is never read half done.
Only one program can use the bento's port at a time.
"""

import argparse
import json
import os
import sys
import time
from pathlib import Path

import numpy as np
import serial
from PIL import Image
from serial.tools import list_ports

HEIGHT = 480


def wait_for(port, start, seconds=5):
    end = time.time() + seconds
    while time.time() < end:
        text = port.readline().decode("ascii", "replace").strip()
        if text.startswith(start):
            return text
    raise TimeoutError(f"no answer to {start!r}")


def find(named):
    for name in [named] if named else [found.device for found in list_ports.comports()]:
        try:
            port = serial.Serial(name, timeout=1, write_timeout=2)
            port.reset_input_buffer()
            port.write(b"\nhello\n")
            wait_for(port, "# hello", 2)
            return port
        except (OSError, TimeoutError, serial.SerialException):
            pass
    sys.exit(
        "No bento found. Is it plugged in, and is no other program using its port?"
    )


PIXELS = 1280 * HEIGHT
BLOCKS = 16


class Screen:
    """The last picture, brought up to date piece by piece."""

    def __init__(self):
        self.pixels = bytearray(PIXELS * 2)
        self.sums = {}

    def update(self, port):
        size = PIXELS // BLOCKS
        for block in range(BLOCKS):
            port.write(b"sum %d\n" % block)
            total = wait_for(port, f"# sum {block} ", 3).split()[-1]
            if self.sums.get(block) != total:
                self.fetch(port, block * size, (block + 1) * size)
                self.sums[block] = total
        return bytes(self.pixels)

    def fetch(self, port, at, end):
        tries = 0
        while at < end:
            port.write(b"part %d %d\n" % (at, end))
            words = wait_for(port, f"# part {at} ", 3).split()
            try:
                upto, packed = int(words[3]), bytes.fromhex(words[4])
                data = b"".join(
                    packed[i + 2 : i + 4] * int.from_bytes(packed[i : i + 2], "little")
                    for i in range(0, len(packed), 4)
                )
                if not at < upto <= end or len(data) != (upto - at) * 2:
                    raise ValueError
            except (ValueError, IndexError):
                # A line that got mixed with another: ask again.
                tries += 1
                if tries > 3:
                    raise ValueError("the screen keeps arriving damaged") from None
                continue
            self.pixels[at * 2 : upto * 2] = data
            at, tries = upto, 0


_screen = Screen()


def shot(port):
    """The screen's pixels. Only the parts that changed are asked for again."""
    return _screen.update(port)


def upright(data):
    """The panel is held sideways: its rows are the columns, the last one first."""
    pixels = np.frombuffer(data, "<u2").reshape(-1, HEIGHT)[::-1].T
    red, green, blue = pixels >> 11, pixels >> 5 & 63, pixels & 31
    parts = (red << 3 | red >> 2, green << 2 | green >> 4, blue << 3 | blue >> 2)
    return Image.fromarray(np.dstack(parts).astype(np.uint8), "RGB")


def pads(port):
    port.write(b"leds\n")
    words = wait_for(port, "# leds").split()[2:]
    # The mirror tints the pads with these: 0 leaves one as it is, and white would not
    # show, so the playhead is its cyan.
    tints = {"000000": 0, "ffffff": 6}
    return [tints.get(word, list(bytes.fromhex(word))) for word in words]


def replace(new, old):
    # Windows refuses while the other program has the old file open.
    for _ in range(50):
        try:
            os.replace(new, old)
            return
        except PermissionError:
            time.sleep(0.01)


def main():
    args = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    args.add_argument("--port")
    args.add_argument("--watch-dir", type=Path, default=Path("bento_dumps"))
    args = args.parse_args()
    args.watch_dir.mkdir(parents=True, exist_ok=True)
    port = find(args.port)
    print(f"Mirroring {port.port} into {args.watch_dir.resolve()}. Ctrl+C stops.")
    last_screen = last_pads = None
    frames, since = 0, time.time()
    while True:
        try:
            lit = pads(port)
            if lit != last_pads:
                new = args.watch_dir / "state.tmp"
                new.write_text(json.dumps({"pads": lit}))
                replace(new, args.watch_dir / "state.json")
                last_pads = lit
            data = shot(port)
            if data != last_screen:
                new = args.watch_dir / "frame.tmp"
                upright(data).save(new, "PNG", compress_level=1)
                replace(new, args.watch_dir / "frame.png")
                last_screen = data
            frames += 1
            if time.time() - since >= 5:
                print(f"{frames / (time.time() - since):.1f} frames a second")
                frames, since = 0, time.time()
        except (ValueError, TimeoutError) as why:
            print(why)
            time.sleep(0.5)
            port.reset_input_buffer()


if __name__ == "__main__":
    main()
