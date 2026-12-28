# What we know about the 1010music bento

Hardware notes for people who write their own firmware for it. They describe a bento with
stock firmware 1.7.7, looked at in December 2026. Other versions or later hardware may differ.

- [start-and-recovery.md](start-and-recovery.md): what starts what, how installing works, the way
  back to stock, and what could break a bento for good
- [main-chip.md](main-chip.md): pins, clocks, power, screen, touch, sound, SD card, USB
- [second-chip.md](second-chip.md): pads, knobs, buttons, lights and reverb, and the messages
- [presets.md](presets.md): stock's preset files on the SD card

## The parts

| Part | What it does |
|---|---|
| STM32H747 (Cortex-M7 at 480 MHz and Cortex-M4 at 240 MHz, 2 MB flash) | the main chip. In stock, the M7 makes the sound and the M4 runs the screens |
| STM32H750 (Cortex-M7, 128 KB flash) with a separate flash chip on QSPI | the second chip: pads, knobs, buttons, lights, reverb |
| 128 MB SDRAM, 32 bits wide | on the main chip |
| ST7703 type panel, 600 x 1280, of which 480 x 1280 is visible | the screen |
| GT911 | touch |
| PCM3168A | sound: 8 outputs, 6 inputs |
| USB chip on the ULPI bus | high speed USB |
| Charger on I2C at 0x6B | the battery |

## How sure we are

Each fact has one of these marks:

- **Seen**: it happened on a real bento, one single unit.
- **Read**: worked out by reading the programs in the bento. It should be right, but wasn't tried.
- **Others**: from other people's notes, not checked by us.
- **Guess**: fits what we saw, nothing more.

## What is not here

No 1010music code, not even disassembled or decompiled, no firmware files, no flash dumps and no
calibration data. Please don't add any. Everything here is described in our own words. To look
for yourself, use the official firmware from [1010music](https://1010music.com/downloads) and your
own bento.

This project has nothing to do with 1010music. Names belong to their owners. **Changed firmware
can break your bento.** Nobody promises that anything here is right.

## Thanks to

- [hunting-ghosts/bento-community-lab](https://github.com/hunting-ghosts/bento-community-lab)
- [darkglove/bento-firmware-research](https://github.com/darkglove/bento-firmware-research)
- romanjeff's bento_enhanced, no longer online in December 2026

Only facts were taken from them, no code.
