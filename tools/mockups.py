#!/usr/bin/env python3
"""Draw the mock screens of docs/shokado/ux.md into docs/shokado/ux/. Needs Pillow in .venv. All content is made up."""

import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).resolve().parent.parent / "docs/shokado/ux"
W, H, COL = 1280, 480, 160
BG, PANEL, LINE, TEXT, DIM, ACC = "#0b0d10", "#171b21", "#2c333d", "#eef1f4", "#8a94a3", "#ff8a1f"
TRACKS = ["Drums", "Bass", "Keys", "Pad", "Lead", "Vox", "Perc", "FX"]
COLORS = ["#ff5d5d", "#ffb02e", "#ffe14d", "#5ed16a", "#3fd0c9", "#4da3ff", "#9b7bff", "#ff6fb5"]
SCENES = ["Intro", "Verse", "Build", "Drop", "Break", "Verse 2", "Drop 2", "Outro"]


def text(d, xy, s, size=20, fill=TEXT, anchor="la"):
    d.text(xy, s, font=ImageFont.load_default(size), fill=fill, anchor=anchor)


def box(d, x, y, w, h, fill=PANEL, outline=None, width=2):
    d.rounded_rectangle((x, y, x + w - 1, y + h - 1), 8, fill=fill, outline=outline, width=width)


def button(d, x, y, w, h, label, on=False, size=20):
    box(d, x, y, w, h, ACC if on else PANEL, None if on else LINE)
    text(d, (x + w / 2, y + h / 2), label, size, BG if on else TEXT, "mm")


def page(name, knobs, tabs=()):
    img = Image.new("RGB", (W, H), BG)
    d = ImageDraw.Draw(img)
    d.rectangle((0, 0, W, 47), fill=PANEL)
    text(d, (16, 24), name, 28, ACC, "lm")
    for i, tab in enumerate(tabs):
        button(d, 150 + i * 130, 6, 122, 36, tab, i == 0, 18)
    text(d, (690, 24), "1 Drums  |  Pattern A", 20, TEXT, "lm")
    text(d, (1060, 24), "120.0 BPM", 20, TEXT, "rm")
    text(d, (1264, 24), "> 003.2", 20, "#5ed16a", "rm")
    for i, (label, value, amount) in enumerate(knobs):
        x = i * COL
        box(d, x + 4, 404, COL - 8, 72)
        if label:
            text(d, (x + 16, 412), label, 16, DIM)
            text(d, (x + 16, 434), value, 22)
            d.rectangle((x + 16, 466, x + 144, 469), fill=LINE)
            d.rectangle((x + 16, 466, x + 16 + int(128 * amount), 469), fill=ACC)
    return img, d


VOLS = [(t, f"{v} dB", a) for t, v, a in zip(TRACKS, [-6, -9, -12, -15, -8, -10, -18, -20],
                                             [.8, .72, .62, .52, .75, .68, .4, .35])]
NONE = ("", "", 0)


def meter(d, x, y, h, level, color):
    d.rectangle((x, y, x + 13, y + h), fill=LINE)
    d.rectangle((x, y + int(h * (1 - level)), x + 13, y + h), fill=color)


def tracks():
    img, d = page("Tracks", VOLS)
    for i, name in enumerate(TRACKS):
        x = i * COL + 4
        box(d, x, 56, 152, 340, outline=ACC if i == 0 else None, width=3)
        d.rectangle((x + 12, 68, x + 140, 74), fill=COLORS[i])
        text(d, (x + 12, 84), f"{i + 1} {name}", 24)
        text(d, (x + 12, 116), "Drum kit" if name in ("Drums", "Perc") else "Multisample", 16, DIM)
        meter(d, x + 69, 146, 180, [.8, .6, .4, .5, .7, 0, .3, .2][i], COLORS[i])
        button(d, x + 12, 340, 128, 44, "Mute", i == 5)
    return img


def inst():
    img, d = page("Inst", [("Start", "0.0 %", 0), ("End", "92.4 %", .92), ("Pitch", "0 st", .5),
                           ("Fine", "+4 ct", .54), ("Attack", "2 ms", .05), ("Release", "180 ms", .3),
                           ("Gain", "-3 dB", .7), NONE], ["Sample", "Envelope", "Filter"])
    box(d, 4, 56, 952, 276)
    for x in range(20, 940, 4):
        a = 100 * math.exp(-(x - 20) / 300) * abs(math.sin(x * .37) * math.cos(x * .051)) + 4
        d.line((x, 194 - a, x, 194 + a), fill=COLORS[0], width=2)
    for x, label in ((20, "start"), (870, "end")):
        d.line((x, 64, x, 324), fill=ACC, width=3)
        text(d, (x + 6, 66), label, 16, ACC)
    for i, name in enumerate(["Kick", "Snare", "Clap", "Hat cl", "Hat op", "Tom", "Rim", "Cymbal"]):
        button(d, 4 + i * 120, 340, 114, 56, name, i == 0, 18)
    box(d, 964, 56, 312, 276)
    text(d, (980, 70), "Kick 03.wav", 24)
    text(d, (980, 106), "48 kHz, mono, 0.42 s", 18, DIM)
    button(d, 980, 200, 280, 52, "Load sample")
    button(d, 980, 264, 280, 52, "One shot")
    return img


def seq():
    img, d = page("Seq", [("Velocity", "100", .78), ("Length", "1/16", .25), ("Chance", "100 %", 1),
                          ("Swing", "54 %", .54), ("Steps", "16", .25), NONE, NONE, NONE],
                  ["Drums", "Notes"])
    hits = [(0, 4, 8, 12), (4, 12), (12,), (0, 2, 4, 6, 8, 10, 12, 14), (7, 15)]
    for r, (name, on) in enumerate(zip(["Kick", "Snare", "Clap", "Hat cl", "Hat op"], hits)):
        y = 56 + r * 68
        text(d, (16, y + 32), name, 20, anchor="lm")
        for s in range(16):
            box(d, 120 + s * 72 + (s // 4) * 2, y, 68, 62, COLORS[0] if s in on else PANEL,
                TEXT if s == 6 else LINE)
    return img


def launch():
    img, d = page("Launch", VOLS)
    for i, name in enumerate(TRACKS):
        text(d, (i * COL + 80, 66), name, 20, COLORS[i], "mm")
        for r in range(4):
            x, y = i * COL + 4, 84 + r * 78
            if (i + r) % 7 == 6:
                box(d, x, y, 152, 72, BG, LINE)
                continue
            playing, queued = r == (1 if i < 5 else 0), r == 2 and i in (0, 1)
            box(d, x, y, 152, 72, COLORS[i] if playing else PANEL, ACC if queued else LINE, 4 if queued else 2)
            text(d, (x + 76, y + 36), "ABCD"[r] + (" next" if queued else ""), 24,
                 BG if playing else TEXT, "mm")
    return img


def scene():
    img, d = page("Scene", VOLS)
    for n, name in enumerate(SCENES):
        x, y = (n % 4) * 320 + 4, 56 + (n // 4) * 136
        box(d, x, y, 312, 128, outline=ACC if n == 3 else LINE, width=4 if n == 3 else 2)
        text(d, (x + 16, y + 14), f"{n + 1}  {name}", 28)
        for i in range(8):
            text(d, (x + 16 + i * 36, y + 80), "AABCBADA"[(i + n) % 8], 22, COLORS[i])
    button(d, 4, 332, 312, 64, "Save what is playing")
    button(d, 324, 332, 312, 64, "Rename")
    return img


def song():
    img, d = page("Song", [("Position", "3 of 6", .5), ("Repeats", "4", .25), ("Loop from", "1", 0),
                           ("Loop to", "6", 1), NONE, NONE, NONE, NONE])
    x = 4
    for i, (name, reps) in enumerate([("Intro", 2), ("Verse", 4), ("Build", 2), ("Drop", 4),
                                      ("Break", 2), ("Outro", 2)]):
        w = reps * 78
        box(d, x, 100, w - 6, 180, outline=ACC if i == 2 else LINE, width=4 if i == 2 else 2)
        text(d, (x + 12, 116), name, 24)
        text(d, (x + 12, 152), f"x{reps}", 20, DIM)
        x += w
    d.line((420, 70, 420, 300), fill="#5ed16a", width=3)
    for i, label in enumerate(["Add", "Duplicate", "Move left", "Move right", "Remove"]):
        button(d, 4 + i * 256, 320, 248, 64, label)
    return img


def mixer():
    img, d = page("Mixer", VOLS, ["Volume", "Pan", "Sends"])
    for i, name in enumerate(TRACKS + ["Master"]):
        x, color = i * 142 + 4, COLORS[i] if i < 8 else TEXT
        box(d, x, 56, 136, 340)
        text(d, (x + 68, 76), name, 20, color, "mm")
        for dx in ((50, 72) if i == 8 else (61,)):
            meter(d, x + dx, 96, 170, [.8, .6, .4, .5, .7, 0, .3, .2, .85][i], color)
        if i < 8:
            button(d, x + 8, 282, 120, 50, "Mute", i == 5)
            button(d, x + 8, 340, 120, 50, "Solo")
    return img


def fx():
    img, d = page("FX", [("Time", "3/16", .4), ("Feedback", "35 %", .35), ("Tone", "4.2 kHz", .6),
                         ("Mix", "22 %", .22), NONE, NONE, NONE, NONE], ["Track", "Master"])
    for i, (slot, name) in enumerate([("Insert 1", "Drive"), ("Insert 2", "Delay")]):
        x = 4 + i * 640
        box(d, x, 56, 632, 260, outline=ACC if i == 1 else LINE, width=4 if i == 1 else 2)
        text(d, (x + 20, 74), slot, 20, DIM)
        text(d, (x + 316, 180), name, 56, anchor="mm")
        button(d, x + 20, 244, 290, 56, "Change effect")
        button(d, x + 322, 244, 290, 56, "On", True)
    for i, name in enumerate(TRACKS):
        button(d, i * COL + 4, 328, 152, 64, name, i == 0)
    return img


def proj():
    img, d = page("Proj", [("Tempo", "120.0", .4), ("Swing", "54 %", .54), ("Master", "-6 dB", .7),
                           ("Screen", "50 %", .5), NONE, NONE, NONE, NONE])
    text(d, (16, 66), "Projects on the card", 20, DIM)
    for i, name in enumerate(["First jam", "Night set", "Tape loops", "Untitled 4"]):
        box(d, 4, 96 + i * 76, 632, 70, outline=ACC if i == 0 else LINE)
        text(d, (24, 131 + i * 76), name, 26, anchor="lm")
    for i, label in enumerate(["Load", "Save", "Save as", "New"]):
        button(d, 652 + (i % 2) * 314, 96 + (i // 2) * 92, 306, 84, label, size=28)
    button(d, 652, 310, 620, 84, "Back to stock (asks first)", size=28)
    return img


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    pages = [tracks, inst, seq, launch, scene, song, mixer, fx, proj]
    for n, draw in enumerate(pages, 1):
        draw().save(OUT / f"{n}-{draw.__name__}.png")
    sheet = Image.new("RGB", (W, len(pages) * (H + 12)), "#777777")
    for n, draw in enumerate(pages):
        sheet.paste(draw(), (0, n * (H + 12)))
    sheet.save(OUT / "all.png")


if __name__ == "__main__":
    main()
