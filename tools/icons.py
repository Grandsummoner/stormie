#!/usr/bin/env python3
"""Make the icons of the bottom bar's tabs, proto/src/ui/fonts/icons.font. Needs Pillow.

  tools/icons.py

They are the ones of the drawn screens, docs/shokado/canvas/, on their grid of 24 by 24. The
file is a font (see tools/font.py) with the icons in place of the letters from "a" on, so
that the screens draw them as they draw text.
"""

import math
import struct

from PIL import Image, ImageDraw

from font import CHARACTERS, OUT

SIZE = 20
LINE = 2
FINER = 8
STEPS = 24


def line(*points):
    """Straight from each point to the next."""
    return list(points)


def curve(start, first, second, end):
    """A cubic Bezier curve as points."""
    points = []
    for step in range(STEPS + 1):
        along = step / STEPS
        weights = ((1 - along) ** 3, 3 * along * (1 - along) ** 2, 3 * along**2 * (1 - along), along**3)
        controls = (start, first, second, end)
        points.append(tuple(sum(weight * at[n] for weight, at in zip(weights, controls)) for n in (0, 1)))
    return points


def circle(x, y, radius):
    turns = [math.tau * step / STEPS for step in range(STEPS + 1)]
    return [(x + radius * math.cos(turn), y + radius * math.sin(turn)) for turn in turns]


def dot(x, y):
    return [(x, y), (x, y)]


# In the order of TABS in proto/src/ui/bar.rs.
ICONS = [
    # Sample: a waveform.
    [line((x, top), (x, 24 - top)) for x, top in ((3, 10), (7, 6), (11, 3), (15, 8), (19, 11))],
    # Grain.
    [dot(x, y) for x, y in ((5, 7), (12, 5), (18, 9), (8, 13), (15, 14), (6, 18), (12, 19), (19, 18))],
    # Envelope.
    [line((3, 20), (8, 4), (12, 12), (17, 12), (21, 20))],
    # Filter.
    [line((3, 8), (12, 8)) + curve((12, 8), (16, 8), (17, 11), (21, 20))],
    # Play: keys.
    [line((4, 6), (20, 6), (20, 18), (4, 18), (4, 6)), line((9, 6), (9, 13)), line((15, 6), (15, 13))],
    # Presets: a folder.
    [line((3, 6), (9, 6), (11, 9), (21, 9), (21, 19), (3, 19), (3, 6))],
    # Tracks: faders.
    [
        *(line((x, 3), (x, 21)) for x in (6, 12, 18)),
        line((4, 9), (8, 9)),
        line((10, 15), (14, 15)),
        line((16, 7), (20, 7)),
    ],
    # Sends: an arrow.
    [line((4, 12), (18, 12)), line((13, 6), (19, 12), (13, 18))],
    # Project: a page.
    [line((6, 3), (14, 3), (18, 7), (18, 21), (6, 21), (6, 3)), line((14, 3), (14, 7), (18, 7))],
    # System: two sliders.
    [line((4, 7), (20, 7)), line((4, 17), (20, 17)), line((9, 4), (9, 10)), line((15, 14), (15, 20))],
    # Track: its two inserts.
    [line((4, 8), (20, 8)), line((4, 16), (20, 16))],
    # Master: a knob.
    [circle(12, 12, 9), line((12, 12), (12, 6))],
]


def pixels(strokes):
    """4 bits a pixel, high half first."""
    scale = SIZE * FINER / 24
    wide = round(LINE * scale)
    big = Image.new("L", (SIZE * FINER, SIZE * FINER))
    draw = ImageDraw.Draw(big)
    for stroke in strokes:
        points = [(x * scale, y * scale) for x, y in stroke]
        draw.line(points, fill=255, width=wide, joint="curve")
        for x, y in points:
            draw.ellipse((x - wide / 2, y - wide / 2, x + wide / 2, y + wide / 2), fill=255)
    small = big.resize((SIZE, SIZE), Image.Resampling.BOX)
    half = [(small.getpixel((x, y)) * 15 + 127) // 255 for y in range(SIZE) for x in range(SIZE)]
    return bytes(half[n] << 4 | half[n + 1] for n in range(0, len(half), 2))


def main():
    first = CHARACTERS.index("a")
    table, data = bytearray(), bytearray()
    for number in range(len(CHARACTERS)):
        icon = number - first
        size = SIZE if 0 <= icon < len(ICONS) else 0
        table += struct.pack("<BbbBB", size, 0, 0, size, size) + len(data).to_bytes(3, "little")
        if size:
            data += pixels(ICONS[icon])
    font = bytes([SIZE]) + table + data
    (OUT / "icons.font").write_bytes(font)
    print(f"icons.font: {len(font)} bytes")


if __name__ == "__main__":
    main()
