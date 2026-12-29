# File formats

JSON files: a preset for each type of instrument, and a project. Version 1, drafted on
2026-12-27, with the sampler, granular and wavetable since 2026-12-28. Shokado reads the presets, from the screens' preset browser and with `kit`
and `keys`, and writes them with "Save here". **It doesn't read or write the project file yet**:
projects are saved as the text of `proto/src/project_file.rs`.

## All three

- UTF-8. The first two fields are `"shokado"`, which says what the file is, and `"version"`.
- A field that is left out has its usual value. A field we don't know is skipped, so later
  versions can add some. A version higher than the reader knows is refused.
- A `"sample"` is a WAV on the card. Without a `/` in front it is relative to the file's folder,
  so a folder can be moved or copied as it is. Capitals don't matter.
- A preset is named by its file name. Any `.json` file in `/Presets`, or in a folder in it, with
  `"shokado"` of `"drumkit"`, `"multisample"`, `"sampler"`, `"granular"` or `"wavetable"` is one. Elsewhere on the card it isn't read (#104).

## Sound settings

Used by a pad, and by a multisample as a whole.

| Field | What it is | Usual |
|---|---|---|
| `gain_db` | louder or quieter. -96 or less is silent | 0 |
| `pan` | -100 left to 100 right | 0 |
| `tune_cents` | pitch | 0 |
| `choke` | sounds of the same number cut each other off, 0 is none | 0 |
| `voices` | notes at once, 0 is as many as there are. 1 makes a multisample mono | 0 |
| `velocity` | percent of how much the force of a hit changes the loudness | 100 |
| `envelope` | `attack_ms`, `decay_ms`, `sustain` (percent), `release_ms` | 0, 0, 100, 10 |
| `filter` | `type` (`lowpass`, `highpass`, `bandpass`), `cutoff_hz`, `resonance` (0 to 100) | none |
| `drive` | 0 to 100. Skipped, Shokado has no drive yet | 0 |
| `loop_fade` | 0 to 100: percent of the loop whose end is crossfaded into what leads up to its start. At least 2 ms, or an eighth of a shorter loop, is always blended | 0 |

A part of a file, for pads and zones: `start` and `end` in sample frames (the whole file if
left out), and `loop` as `[first frame, frame behind the last]`.

## Drum kit

Up to 16 pads. `pad` is 1 to 16: 1 to 8 is the top row, 9 to 16 the bottom row. A pad that is
left out is silent. Each has a `sample`, its part of the file, the sound settings and `mode`:
`oneshot` (usual, plays to the end), `gate` (while held) or `loop` (round the loop while held).
A pad that is named again has one more sound: they take turns, at random and never the same
twice in a row. So do the zones of a multisample that have the same `keys` and velocities.

```json
{
  "shokado": "drumkit",
  "version": 1,
  "pads": [
    {"pad": 9, "sample": "kick.wav"},
    {"pad": 13, "sample": "closed hat.wav", "choke": 1, "gain_db": -3},
    {"pad": 14, "sample": "open hat.wav", "choke": 1}
  ]
}
```

## Multisample

Any number of `zones` (the 16 of a drum kit are its pads, not a limit for this). `mode` (usual:
`gate`) and the sound settings are for the whole instrument. So are `voicing` (`poly`, `mono`
or `legato`, usual: `poly`, or `mono` with `"voices": 1`) and `glide_ms`, the time the pitch
takes from one held note to the next in mono and legato (0 to 2000, usual 0). Each zone has a
`sample`, its part of the file, and:

| Field | What it is | Usual |
|---|---|---|
| `root` | the MIDI note at which the sample plays as it is, 60 is middle C | 60 |
| `keys` | `[lowest, highest]` note it answers to | `[0, 127]` |
| `velocities` | `[softest, hardest]` hit it answers to, for layers | `[1, 127]` |

```json
{
  "shokado": "multisample",
  "version": 1,
  "mode": "loop",
  "voices": 8,
  "envelope": {"release_ms": 900},
  "zones": [
    {"sample": "C3 soft.wav", "root": 48, "keys": [0, 53], "velocities": [1, 80], "loop": [2000, 9000]},
    {"sample": "C3 hard.wav", "root": 48, "keys": [0, 53], "velocities": [81, 127], "loop": [2100, 9400]}
  ]
}
```

## Sampler, granular and wavetable

As a multisample, with the list under another name and `settings` for what only this type has.
A setting that is left out has its usual value.

| `shokado` | The list | What is in it |
|---|---|---|
| `sampler` | `slices` | up to 64, in the pads' order. The same `sample` in each, with its `start` and `end` |
| `granular` | `sounds` | one |
| `wavetable` | `oscillators` | two, A and B. The `sample` is a table of waves of 2048 frames each, or as long as its `clm ` chunk says |

| Type | `settings` | What it is | Usual |
|---|---|---|---|
| sampler | `at_hits` | 1: last cut at its hits, 0: evenly | 1 |
| | `count` | into how many slices, up to 64 | 16 |
| granular | `position` | where the grains come from, in thousandths of the sample | 250 |
| | `size`, `density`, `window`, `jitter`, `spread` | 0 to 100 | 50, 60, 70, 15, 50 |
| | `moves` | 1: the position moves through the sample | 0 |
| wavetable | `first`, `second` | where A and B are, in thousandths of their table | 0, 500 |
| | `move`, `speed` | how far and how fast they move, 0 to 100 | 50, 40 |
| | `once` | 1: they move once and stay, 0: back and forth | 0 |
| | `mix` | 0 is only A, 100 only B | 50 |
| | `spread` | how far apart A and B are, 0 to 100 | 40 |

```json
{
  "shokado": "granular",
  "version": 1,
  "settings": {"position": 330, "size": 60, "density": 70},
  "envelope": {"attack_ms": 40, "release_ms": 900},
  "sounds": [{"sample": "/Samples/Choir.wav", "root": 60}]
}
```

## Project

A track holds its own copy of its sound, so changing a preset doesn't change old songs.
`preset` only says where it came from. Sample paths are full ones, as the sounds of a project
can come from anywhere. Tracks, patterns and scenes count from 1, as on the screens. A note is
`[start, length, key, velocity, chance]`, start and length in ticks, 96 to a quarter note.

```json
{
  "shokado": "project",
  "version": 1,
  "tempo": 120.0,
  "swing": 50,
  "tracks": [
    {
      "track": 1,
      "type": "drumkit",
      "gain_db": 0,
      "pan": 0,
      "mute": false,
      "preset": "/Presets/Mine.json",
      "sound": {"pads": [{"pad": 9, "sample": "/Kits/Mine/kick.wav"}]},
      "patterns": [{"pattern": 1, "steps": 16, "notes": [[0, 24, 44, 100, 100]]}]
    }
  ],
  "scenes": [{"scene": 1, "patterns": [1, 1, 1, 1, 1, 1, 1, 1]}],
  "song": [{"scene": 1, "repeats": 4}]
}
```

`type` is one of the presets' types, and `sound` holds what a preset of
that type holds, without its first two fields. A note's `key` is 36 for pad 1 up to 51 for
pad 16, and on up to 99 for a sampler's slice 64. Track and scene names, effects and the rest of #33 are not in it yet.

## Loading

In the groovebox, `kit`, `keys`, `sampler`, `granular` and `wavetable` take a preset file in place of a folder, for example
`keys 2 /Presets/Multisamples/E Piano.json`. The file says which kind of track it makes,
whatever the command. A sound whose sample can't be read is left out, and the others load.
The preset browser on the bento (Inst, Presets) finds these files too.

## What Shokado can't play yet

| In the format | Today |
|---|---|
| Any number of zones | 256 sounds a track, 1024 samples a project |
| Project files in JSON | not read yet: projects are saved in Shokado's own text format |
| `gain_db` above 6 | 6 dB is the most |
| `voices` above 1, `velocity`, `drive` | skipped |

## Stock's presets

`tools/port_presets.py` turns stock's drum kits (`/Patches/OneShots`) and multisamples
(`/Patches/SampInst`) into these. The new files go to `/Presets/Drum kits` and `/Presets/Multisamples`, named after
stock's folders. The samples stay where they are, and the files name them by their full paths. What is lost or guessed is in
`docs/bento/presets.md`. Stock's granular, wavetable, slicer and loop presets are not ported.
The converted files are made from 1010music's, so they stay on the card and in `private/`.
