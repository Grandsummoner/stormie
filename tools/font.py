#!/usr/bin/env python3
"""Make the screen's fonts in proto/src/ui/fonts/. Needs Pillow.

  tools/font.py <folder with the .ttf files>

The font is Barlow Semi Condensed (SIL Open Font License, see OFL.txt), as in the drawn
screens: github.com/google/fonts, folder ofl/barlowsemicondensed. Each file holds the
printable ASCII characters and a few more:

  1 byte   line height
  then for every character in CHARACTERS: advance, left (signed), top (signed), width,
           height, 3 bytes offset
  pixels   4 bits each, high half first, every character starting on a new byte
"""

import struct
import sys
from pathlib import Path

from PIL import ImageFont

OUT = Path(__file__).resolve().parent.parent / "proto/src/ui/fonts"
# The order here is the order of EXTRA in canvas.rs.
EXTRA = "›·"
CHARACTERS = [chr(code) for code in range(32, 127)] + list(EXTRA)
# Name, weight and size, and which letters if not all: those of the effects' names (NAMES in
# effects.rs), and for the splash those of Shokado.
FACES = [
    ("14b", "Bold", 14, None),
    ("17m", "Medium", 17, None),
    ("18b", "Bold", 18, None),
    ("19s", "SemiBold", 19, None),
    ("22s", "SemiBold", 22, None),
    ("26b", "Bold", 26, None),
    ("31b", "Bold", 31, None),
    ("41b", "Bold", 41, None),
    ("52b", "Bold", 52, "CDFNRabehilmnoprstuvy"),
    ("148b", "Bold", 148, "Shokad"),
]


def glyph(font, character):
    """(advance, left, top, width, height, packed pixels)"""
    left, top, right, bottom = font.getbbox(character)
    width, height = right - left, bottom - top
    if not (width and height):
        left = top = 0
    pixels = bytearray()
    if width and height:
        mask = font.getmask(character, mode="L")
        width, height = mask.size
        half = [(mask.getpixel((x, y)) * 15 + 127) // 255 for y in range(height) for x in range(width)]
        half += [0] * (len(half) % 2)
        pixels = bytearray(half[i] << 4 | half[i + 1] for i in range(0, len(half), 2))
    return round(font.getlength(character)), left, top, width, height, pixels


def main(folder):
    OUT.mkdir(parents=True, exist_ok=True)
    for name, weight, size, only in FACES:
        font = ImageFont.truetype(folder / f"BarlowSemiCondensed-{weight}.ttf", size)
        table, pixels = bytearray(), bytearray()
        for character in CHARACTERS:
            wanted = only is None or character in only
            advance, left, top, width, height, packed = glyph(font, character if wanted else " ")
            table += struct.pack("<BbbBB", advance, left, top, width, height)
            table += len(pixels).to_bytes(3, "little")
            pixels += packed
        data = bytes([sum(font.getmetrics())]) + table + pixels
        (OUT / f"{name}.font").write_bytes(data)
        print(f"{name}.font: {len(data)} bytes")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
