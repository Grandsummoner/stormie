# Stock's presets on the card

From the card of a bento with stock 1.7.7 (**Seen**), and the meaning of the numbers from reading
its code (**Read**), 2026-12-27.

A preset is a folder under `/Patches/<kind>/` with `patch.xml` and its WAV files. The kinds are
`OneShots`, `SampInst`, `Granular`, `Wavetable`, `Slicer` and `Loops`. `/Patches/patchindex.xml`
gives each preset its tags. The factory library has 26 one-shot kits and 65 multisamples (31 to
255 samples each, some with velocity layers).

In `patch.xml` an instrument (`cell` of type `saminst`) is followed by the samples it plays
(`samasst`). A kit has 16 pairs. A multisample has one instrument with all its samples.

| Setting | Stored as |
|---|---|
| `gaindb` | thousandths of a dB |
| `pitch` | thousandths of a semitone |
| `panpos` | -1000 to 1000 |
| `envsus`, `res`, `overdrive`, `velamount`, `loopfadeamt` | tenths of a percent |
| `envattack`, `envdecay`, `envrel` | a knob, 0 to 1000. The time is the cube of the fraction times 38 s, plus 256 samples (read from the code, not measured) |
| `dualfilcutoff` | -1000 to 1000: below 0 a low-pass, above a high-pass, 0 is off |
| `samtrigtype` | 0 trigger, 1 gate, 2 toggle, 3 none |
| `polymode` | 0 mono, then 2, 4, 6, 8 voices, then no limit |
| `samstart`, `samlen`, `loopstart`, `loopend` | sample frames |
| `velrangebottom`, `velrangetop` | 0 to 128 |
| `celldisppos` | the pad's place, 0 to 15 |

## Guesses in the conversion

- The filter's frequency. Stock has a table of 20 Hz times 2 to the power of (value / 100). We
  take a low-pass to be at 1000 + value and a high-pass at the value, so that each is wide open
  next to 0. Not measured.
- `celldisppos` 0 to 7 is taken as the top row, 8 to 15 as the bottom one, which puts a kit's
  first kick bottom left. Not checked against stock.
- The shape of the envelope: only the times are carried over.
- `samtrigtype` 3 (two electric pianos) is taken as gate.
- Not carried over: the sequence, effect sends, the output, interpolation quality and LFOs
  (none of these presets uses one).
- Granular: Shokado takes the first of the two or three grain oscillators. Position, size,
  density, jitter and spread are taken over as percentages, without any modulation.
- Wavetable: the two tables, where they start (`wavepos`, 0 to 255) and their levels. The
  filters aren't carried over, as stock's envelopes move them. Nor is `pitch`.
- Slicer: the slices as they are cut.
- Loops: each pad stretches to the song's tempo. Its beats come from the tempo in its file name.
