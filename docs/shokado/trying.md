# Trying the streaming steps

Three steps, all in `main`. All have run on a bento (2026-12-26), and the results are in the
status table of `CLAUDE.md`. What follows is how to try them again:

    tools/shokado.py load

## Step 1: samples play at their own rate

Files up to 48 kHz are no longer converted while loading. Loading now says how long it took.

    tools/shokado.py groove
    kit 1 /<a kit folder>
    keys 2 /<a folder of 44.1 kHz samples>

Please report:

- The `loaded in ... ms` of both. Before this change 16 piano files at 44.1 kHz (7 MB) took
  80 s, and 16 drum files at 48 kHz took 2.4 s.
- Are the 44.1 kHz sounds in tune and clean, also a few octaves away from their root?
- Play and record for a minute: the `slowest fill` line. It was 2143 of 5333 us.

## Step 2: reading many files at once

    tools/shokado.py streams /<a folder of long WAV files>

It only reads, and needs about half a minute. It takes up to 24 WAV files of 64 KB or more
and reads them in turns, the way streaming would, with 1, 8, 16 and 24 voices and pieces of
8 to 64 KB. More, different and longer files make a better test: at least 24 files of
several MB, if the card has such a folder. Please send back all the lines.

How to read them: "slowest round" is how long it took until each voice had its next piece,
at worst. `keeps up` means that is less than one piece plays for, for stereo 16 bit at
48 kHz and the note a sample was recorded at.

## Step 3: streaming

A sample of more than 49152 moments (1 s at 48 kHz), at 48 kHz or less, is only loaded in
part: its first 32768 moments. The rest is read from the card while it plays. Faster files
and short ones are loaded whole, as before.

    tools/shokado.py groove
    keys 1 /<a folder of long samples>

Please report:

- `loaded in ... ms`, compared with step 1.
- Long notes: do they play to the end without clicks, holes or wrong bits? Listen around
  0.7 s, where the card takes over, and at the loop of a looped sample.
- Many at once: record long notes into several tracks and play them. Any `card behind` or
  `late` lines, and the `slowest fill` line.
- High notes (Inst held, then Right, for octaves) read the card faster.
- `save` while long notes play: they pause, and should then go on.
- Kits and projects of short samples should behave as before.
