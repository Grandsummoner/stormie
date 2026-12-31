# The groovebox on the bento

The screens of [ux.md](ux.md) with sound, loaded over USB. It runs on a real bento: screens,
touch and sound (2026-12-26), the preset browser, and saving and opening from the screens
(2026-12-27). Not every page has been looked at there yet.

The second core draws the screens with the chip's blitter, so that drawing never keeps the sound
waiting. `groove` starts it and says `groove screens: the m4 draws`. If it says that the M7
draws, it still works, only slower. A restart and another `tools/shokado.py load` usually puts
that right.

## Before you start

Saving writes to the SD card. That code is new. It has saved projects, settings and files on a
real card, but only the first save was followed by `fsck.exfat` on a computer. Use a card you
can afford to lose, or copy it first. Loading and playing only read.

Put preset files on the card ([formats.md](formats.md)), or a few WAV files in a folder, such
as `/Kits/A` (drums) and `/Keys/Piano` (one file per note, named like `Piano C3.wav`, where C3
is middle C). From a folder, a kit uses the first 16 files in name order and a multisample up
to 256.

Long files (over 49152 moments, about 1 s) at up to 48 kHz are streamed: only the start is
loaded, and the rest is read from the card while it plays, so leave the card in. Other files
are loaded whole and may be at most 64 MB. A streamed file in more than 64 pieces on the
card is loaded whole too.

## Start

```
tools/image.py build
tools/shokado.py load
tools/shokado.py groove
```

Headphones on the headphone output. The last command stays open. The screens choose preset
files (below). For a folder of WAVs or a single file, type into it:

```
kit 1 /Kits/A
keys 2 /Keys/Piano
sampler 3 /Loops/A.wav
granular 4 /Pads/B.wav
wavetable 5 /Wavetables/C.wav
```

All of them also take a preset file ([formats.md](formats.md)), for example
`keys 2 /Presets/Multisamples/E Piano.json`. Preset files are only read from `/Presets`.

On the bento, Inst and then its Presets tab (press Inst again until it shows) browses the
card: tap a folder to go into it, tap a preset and then Load. Left and Right also go out and
into folders, Up and Down move in the list. While the sequencer is stopped, the pads play the
highlighted preset. "Save here" keeps the track's sound as `Track 1 sound` (the
track's number) in the open folder.

`sampler` cuts the file at its hits into up to 16 slices, one per pad. `granular` plays it as a
cloud of grains, and `wavetable` as a table of waves. Their screens and Random are in `ux.md`.
These keep all of a sample in memory, not only its start.

Everything else works on the bento itself, as `ux.md` says: pads, buttons, knobs and the
touch screen (one finger). Stop + Play held for 3 s restarts the bento, as always, and power
held 2 s turns it off. What wasn't saved is gone.

## Saving

Proj, then Save in the menu. A new project gets a name like `Project 1`. The menu has Save and
Save as a copy, and the Projects tab (Proj again) has New and Open. Projects go to `/Projects/`, one JSON file each ([formats.md](formats.md)). `save My song` and
`open My song` in the terminal do the same under a name of your choice.

A sample that was moved or renamed since is missing when the project opens. The screen names what
is missing until OK is tapped, and the terminal says why for each. Its sounds stay in the project,
silent, so putting the file back brings them back.

Eject the card on your computer before taking it out: a card that wasn't ejected is not written
to until a computer has checked it. `groove` starts empty. Other commands (`sound`, `play`,
`memory`, ...) close the groovebox, and what wasn't saved is gone.

## Too many sounds

At most 20 sounds play at once. When making them takes more than 75% of the time there is,
the ones already let go and then the oldest are faded out, and no more are started than that
(never fewer than 6). The limit goes up again when there is time to spare. So a very first
burst may still click once.

Measured on 2026-12-28 by sending notes over USB, mean time of the 5333 us that a piece of
sound may take (312 with nothing playing):

| Notes held | Time |
|---|---|
| 1, 4, 8 and 16 of a wavetable, with a filter | 529, 1158, 1976, 3596 us |
| 1 and 4 granular, usual settings | 573, 1350 us |
| 1, 4 and 8 granular, density 100 | 1157, 2895, 3363 us |
| 8 long samples from the card | 1459 us |
| 4 each of wavetable, granular and samples | 2680 us |

Nothing was late or dropped. That was a build only for measuring.

A mix that gets too loud is turned down as a whole and comes back within about a second
(`proto/src/limiter.rs`), for the headphones and each output on its own. Before 2026-12-28 it
was bent, which distorted.

## What to report

1. Whether the screens look like the drawn ones, and what tears or flickers.
2. While the sequencer runs, every 10 s: `slowest fill N of 5333 us, late M, voices
   dropped D`, and the line
   after it with the worst times. If M counts up, you'll hear clicks. Play many long sounds
   at once and move between pages while you do.
3. Whether taps land where you put your finger.
4. Whether Save then Load brings everything back, and whether your computer still finds
   the card healthy afterwards.
5. How the pads feel: delay, and how hard you have to hit.

## Not there yet

- "Load sample", one sample from the card
- The pad touch and velocity curve settings, which change nothing
