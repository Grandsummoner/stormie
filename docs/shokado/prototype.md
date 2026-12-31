# The screens on a PC

The screens and controls of `ux.md` in a window, to try the workflow without the bento. The
screens and the sound engine are the bento's own code. The window, sound
output, files and demo sounds around them are only for the PC.

```
cargo run --release -p shokado-sim
cargo run --release -p shokado-sim -- /path/to/card
```

It shows design A of `ux.md`, since 2026-12-24. It starts with a made up project on eight
tracks and some made up presets. With a folder that has `Kits/A` and `Keys/Piano`, those
sounds are loaded on tracks 1 and 3, and every folder of WAVs in it is a preset under
"From the card": for keys if all its file names have a note, else for drums. Projects are
saved in `target/sim-projects/`. Saved presets are gone when the window closes.

## Controls

| On the bento | Here |
|---|---|
| Touch screen | Left click. Right click leaves a finger there, the next one or Escape lifts it |
| Knobs | Drag up or down on a knob or its slot in the drawer, or the mouse wheel over it |
| Pads | Click (lower is harder), or `QWERTYUI` for the top row and `ASDFGHJK` for the bottom |
| Buttons | Click, or F1 Tracks, F2 Inst, F3 Seq, F4 Launch, F5 Scene (hold it with a right click), F6 Song, F7 Mixer, F8 FX, F9 Proj |
| Up, Down, Left, Right | Arrow keys |
| Play, Stop, Rec | Space, Backspace, Enter |
| Holding two things | Right click a button to keep it down, right click again or Escape to let go |

The knobs, buttons and pads are placed as on the bento.

## Things to try

- Turn a knob: the first nudge only opens the drawer, further turning changes the value.
- Notes (the Seq button): click to add a note, click it twice quickly to remove it. Drag it to
  move it, drag its right end to resize it, drag empty space to scroll, and drag the marker in
  the ruler for the pattern's length. Right click a note to hold it, then turn knob 5, 6 or 7
  with the wheel.
- Presets (Sound, the Inst button, last tab, or Preset on Tracks): stop playback and play the highlighted preset
  on the pads. Right goes into a folder and Left out, Up and Down or knob 2 move in it, knob 1
  goes through the folders beside it.
- Scene: a page of whole scenes. To start one from another page, right click Scene to keep it
  held, click a pad, and let go: you are back where you were. In the demo, "Break" turns the
  drums down and the keys up in the reverb. Look at the Mixer while changing scenes.
- Proj: Song, then press Proj again for Projects (New, Open), Setup and Bento. The menu in the
  bottom right corner has Save.

## What doesn't work

These are on the screens, but change nothing you can hear: the song's loop range, most of the
system settings, and scene transitions. What a scene keeps of the effects isn't saved with the
project (its mutes, levels and how it comes in are). Moving, deleting and "Load sample" say that
they aren't there yet. The wavetables here are made up, not read from files.

`canvas/README.md` lists where the code differs from the canvas.

## Choices made that `ux.md` doesn't settle

To be kept or changed after trying them.

- Play on the Song page plays the song. Anywhere else it plays the patterns.
- A held page button goes back when let go after 0.4 s, or if something else was used
  meanwhile.
- The knob drawer closes 2 s after the last turn.
- Knobs change the note touched or added last, which has a white edge.
- The pads play on Notes, as on Tracks.
- On the Mixer, tapping volume, pan, reverb or delay gives that row to the knobs.
- Left and Right: bar (Notes, which doesn't follow the playhead), slice (sampler), track (Launch), scene, part or project (those pages), folders (presets), and elsewhere the sound of a kit or the octave of a multisample.
- On the FX page the bottom pads switch both of a track's effects.
