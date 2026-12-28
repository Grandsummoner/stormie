# Starting, installing and getting back

## Two chips, two bootloaders

Both chips have a bootloader in their own flash. Neither is part of the firmware download, and
installing firmware doesn't replace them. **Read**

| | Main chip | Second chip |
|---|---|---|
| Bootloader | 0x08000000 to 0x0803FFFF, version 1.0.8 | 0x08000000, 40 KB used, version 1.0.4 |
| Firmware | `bento1.bin`, at 0x08040000 | `bento2.bin`, in the QSPI flash chip, at 0x90000000 |

The versions are those of our unit.

`bento1.bin` holds three programs: **Read**

| Address | Program |
|---|---|
| 0x08040000 | the M7's: sound and sequencer |
| 0x080E0000 to 0x080FFFFF | microSD Mode, a small program of its own |
| 0x08100000 | the M4's: screens and files |

Factory calibration is at 0x081E0000. **Others**. Never overwrite it: it can't be downloaded.

microSD Mode (Proj -> microSD Mode) is started through a restart: stock leaves the value 4 in the
low byte of RTC backup register 0, and the M7's program jumps to 0x080E0000 when it finds that.
The jump happens before stock locks the flash. **Read**, and **Seen** with our own program there.

## The bootloader screen

Hold the power button for about 5 seconds from off. The screen shows a version like
"1.0.8-cont-1". The last number is what the second chip reports: 1 means that its bootloader is
running, 15 would be `bento2.bin` 1.0.15. **Seen**, the meaning **Read**

| Button | |
|---|---|
| Left | leave, and start stock |
| Right | hardware tests. They can be very loud (**Others**), so unplug your headphones |
| REC | install `bento1.bin` and `bento2.bin` from the SD card. Both must be there |

The power button goes to the main chip (PI8), all others to the second chip. **Read**

## What happens when you press REC

1. The main chip erases and writes its own part, then compares it with the file. It tries up to
   three times. **Read**
2. It sends `bento2.bin` to the second chip's bootloader, which keeps all of it in memory first.
3. The second chip checks the size (at most 505,598 bytes) and the checksum. Only then does it
   erase its QSPI flash chip, write, and compare. **Read**

Both files must be on the card, or nothing is installed. The main chip's part, whatever the
file's length: **Read**

- It erases 0x08040000 to 0x081DFFFF, all of it, so a shorter `bento1.bin` leaves the rest empty.
  The calibration behind it is left alone.
- Then it writes as many bytes as the file has, and compares them. There is no checksum of the
  file.
- When it starts, it takes the firmware as missing if the first 640 bytes at 0x08040000 are
  empty, or the first word at 0x08100000 is. So a `bento1.bin` needs a program for the M4 too,
  even one that only sleeps.
- It doesn't wait for the M4.
- The version that it shows is a text of up to 32 bytes behind the number 0x02110701, somewhere
  from 0x08100000 on.

There is no signature: a changed `bento1.bin` or `bento2.bin` is accepted. **Seen**

## Is it safe to change `bento2.bin`?

The buttons go through the second chip, and REC is a button. So what if a bad `bento2.bin` stops
them?

The second chip's bootloader decides before it looks at `bento2.bin`. For up to 250 ms after a
reset it checks three of its pins: PC10, PC12 and PB4. If all three are high it stays in the
bootloader. The main bootloader holds the second chip in reset, sets the lines between the two
chips high, and lets it go. The bootloader then reads the buttons with its own code. It also stays if the start of the
QSPI flash chip is empty. **Read**

`bento2.bin` can't get in the way of that: the main chip's PD4 resets the second chip in hardware,
stock's `bento2.bin` has no code to restart itself. **Read**

The second chip's bootloader, run from our dump in an emulator: with the QSPI flash chip holding
junk or nothing it still installs a good `bento2.bin`, and with a wrong checksum it stops before
it erases anything. It never looks at what is in the file beyond its size and checksum. It has no
code to unlock its own flash. **Read**

So a crash in `bento2.bin` shouldn't take REC away. A changed `bento2.bin` that works was
installed, and the bootloader screen still worked. **Seen**. A broken one, which
hung at its start and read no buttons, was replaced the same way. **Seen**

What a `bento2.bin` finds when it starts: the internal oscillator at 64 MHz, the QSPI chip readable
at 0x90000000 at half of the third bus clock (HCLK3), both caches and the memory protection on,
no interrupts. Its first 1 KB is also copied to 0x20000000. **Read**

## What could break it for good

- Writing to either bootloader or to the option bytes. Neither chip had read protection, and
  the second one had no write protection either. **Seen**. So lock the flash first thing: set the
  lock bits, then write a wrong key to the key registers. It stays locked until the next reset.
- Overwriting the calibration.
- Sending commands to the second chip's QSPI flash chip from your own `bento2.bin`. The
  bootloader needs it to answer normally, and a reset of the processor probably doesn't reset the
  flash chip. **Guess**
- Playing with the charger.
- Removing read protection with a debug probe, if a unit has it: that erases the chip.

## Way out for your own firmware

Stock switches the bento off in software, so with other firmware the power button does nothing.
The bento has a battery, so pulling the cable doesn't restart it either. What works: **Seen**

- Restart from your own code, for example when two buttons are held, and with a watchdog.
- Unplug USB and hold the power button for up to 15 seconds.
