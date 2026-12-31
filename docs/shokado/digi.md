# Digitakt on the bento

The firmware mirrors the Elektron Digitakt. The reference is the Digitakt User Manual, OS 1.54.
Shokado is only the way into the hardware. Where this file and the manual differ, the manual
wins, unless the hardware can't do it.

## From the manual

| What | How |
|---|---|
| Tracks | 1-8 audio, one sample each. 9-16 MIDI |
| Grid recording off | Pads 1-16 play their track |
| REC | Grid recording. REC + Play is live, REC + Stop is step recording |
| Trigs | Tap places or removes, hold edits. FUNC + pad places a lock trig |
| Pad colours | Note trig red, lock trig yellow, locked trigs blink, playhead runs |
| Pick a track | TRK + pad |
| Chromatic | FUNC + TRK |
| Held pad + Left/Right | Micro timing |
| Held pad + Up/Down | Retrig |
| Parameter pages | TRIG, SRC, FLTR, AMP, LFO |
| Page | Steps through the 4 pages of 16. FUNC + Page is scale and length |
| Copy, paste, clear | FUNC + REC, Stop, Play |

## Buttons (proposed)

The bento has 16. The Digitakt's most used keys need 17, so Bank goes to the screen.

| Digitakt | Bento |
|---|---|
| REC, Play, Stop, arrows | The same |
| TRIG, SRC, FLTR, AMP, LFO | Seq, Inst, FX, Mixer, Song |
| TRK, PTN, PAGE, FUNC | Tracks, Scene, Launch, Proj |
| YES, NO, Bank, Song, Settings, Sampling, Tempo | Touch screen |
| Level/Data knob | Touch screen (the 8 knobs are data knobs A-H) |

## Built

- Grid recording laid out as the bento: values along the top, pages, then 2 rows of 8 steps.
  Launch is Page for now. REC + Play records live; keeping what was played is REC + Stop.
- Parameter locks: hold a pad, turn a knob. Played, saved in the project's JSON and undone.
  They reach the steps the grid shows (64).

## Parameter pages and MIDI

In step mode Seq is TRIG, Inst is SRC, FX is FLTR, Mixer is AMP and Song is LFO (LFO 1 of the
track). Each track has a MIDI channel (SRC, knob 8): notes on that channel play it, and its
trigs are sent to a USB MIDI device plugged into the bento. Nothing goes out of the MIDI out
jack yet.

## Next

Copy and paste with locks, lock trigs, trig conditions, separate MIDI tracks 9-16, the
sample browser in the Digitakt's way, sampling.
