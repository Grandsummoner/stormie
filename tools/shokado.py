#!/usr/bin/env python3
"""Talk to Shokado over USB. Needs only Python, on Linux.

  tools/shokado.py hello | info | reboot | devmode
  tools/shokado.py charger         the battery charger's registers, only read
  tools/shokado.py m4 [start]      what the second core does, or start our program on it
  tools/shokado.py screen          start the screen
  tools/shokado.py touch [seconds] paint with the fingers, show where they are
  tools/shokado.py controls [seconds] show the pads, knobs and buttons
  tools/shokado.py sound [percent] pads 1 to 8 beep on one output each, for
                                   half an hour. Loudness 1 to 20, default 2
  tools/shokado.py color ff8000    draw the picture in another colour
  tools/shokado.py light 50        backlight in percent
  tools/shokado.py picture [file]  save what is on the screen as a PNG
                                   (default: private/pictures/<date>.png)
  tools/shokado.py press <button>  push a button of the groovebox: inst, seq, play, ...
  tools/shokado.py tap <x> <y>     tap its screen, 1280 wide and 480 high
  tools/shokado.py turn <knob> <steps>
  tools/shokado.py midi <byte in hex> ...
                                   turn knob 1 to 8, below 0 is to the left
  tools/shokado.py card            look at the SD card and test reading it.
                                   Never writes to it
  tools/shokado.py files [folder]  list a folder of the SD card
  tools/shokado.py get <card path> <file>
                                   copy a file of the SD card onto the PC. Never writes
                                   to the card
  tools/shokado.py put <file> <card path> [--replace]
                                   save a file of the PC on the card. A path that ends
                                   in / keeps the file's name. This writes to the card!
  tools/shokado.py streams [folder] read up to 24 WAV files of a folder in turns, like
                                   streaming them would, and time it. Never writes
  tools/shokado.py play <file> [percent] [original]
                                   play a WAV from the card on the headphones,
                                   loudness 1 to 20, default 3. With the same file on
                                   the PC as original, check that the bento read it right
  tools/shokado.py groove [percent]
                                   the groovebox: play, record and load while this
                                   runs. Loudness 1 to 20, default 10. Type:
                                     kit 1 /Kits/My kit    a folder as track 1's drums
                                     keys 2 /Keys/Piano    a folder or file as
                                                           track 2's instrument
                                     sampler 3 /a.wav      one file cut into slices, and
                                     granular 4 /a.wav     one as a cloud of grains
                                     wavetable 5 /a.wav    a table of waves
                                     save My song          to /Projects on the card.
                                                           This writes to the card!
                                     open My song
                                   Ctrl+C leaves. The groovebox runs on.
  tools/shokado.py memory          test all 128 MB of the big memory
  tools/shokado.py second [file]   read the second chip's own flash, with its bootloader.
                                   Needs the bento2.bin of tools/patch_controller.py
                                   (default: private/dumps/second-<date>.bin)
  tools/shokado.py load [file]     start another build from memory, until the
                                   next restart (default: the memory.bin that
                                   tools/image.py makes)
  tools/shokado.py dump [file]     back up the full 2 MB flash
                                   (default: private/dumps/flash-<date>.bin)
"""
import errno
import fcntl
import glob
import hashlib
import os
import select
import struct
import sys
import termios
import time
import tty
import zlib
from pathlib import Path

import image

ROOT = Path(__file__).resolve().parent.parent
FLASH_START, FLASH_LEN = 0x08000000, 0x200000
DATA, HEADER = 1024, 16
BLOCK = HEADER + DATA + 4
PORTS = "/dev/serial/by-id/usb-Shokado_Shokado_*"
# The second chip's flash, and the registers that say how it is protected.
SECOND_FLASH, SECOND_FLASH_LEN = 0x08000000, 0x20000
SECOND_REGS, SECOND_REGS_LEN = 0x52002000, 0x100
PEEK = 32
HEIGHT = 480  # of the screen


def parse_dump(read):
    """read(n) returns exactly n bytes. Returns (flash, refused addresses)."""
    flash, refused = bytearray(), []
    for index in range(FLASH_LEN // DATA):
        block = read(BLOCK)
        magic, addr, length, bad = struct.unpack("<4sIII", block[:HEADER])
        want = FLASH_START + index * DATA
        if magic != b"SHKB" or addr != want or length != DATA:
            raise ValueError(f"block {index}: wrong header {block[:HEADER].hex()}")
        if zlib.crc32(block[:-4]) != struct.unpack("<I", block[-4:])[0]:
            raise ValueError(f"block {index}: wrong checksum")
        flash += block[HEADER:-4]
        refused += [addr + i * 32 for i in range(32) if bad >> i & 1]
    return bytes(flash), refused


def ranges(chunks):
    out = []
    for c in chunks:
        if out and out[-1][1] == c:
            out[-1][1] = c + 32
        else:
            out.append([c, c + 32])
    return out


class Gone(TimeoutError):
    """Shokado left USB."""


class Port:
    def __init__(self):
        found = glob.glob(PORTS)
        if not found:
            sys.exit("No Shokado on USB. Is the bento in SD card (disk) mode and plugged in?")
        # A new port may be busy, or not ours to open yet, for a moment.
        for tries_left in reversed(range(50)):
            try:
                self.fd = os.open(found[0], os.O_RDWR | os.O_NOCTTY)
                break
            except OSError as e:
                if not tries_left and e.errno == errno.EBUSY:
                    sys.exit(f"Another program is using {found[0]}")
                if not tries_left and e.errno != errno.EACCES:
                    raise
                time.sleep(0.1)
        else:
            sys.exit(f"No permission for {found[0]}. Try: sudo usermod -aG dialout $USER, then log in again.")
        # Keep others out. ModemManager opens every new port and eats replies.
        fcntl.ioctl(self.fd, termios.TIOCEXCL)
        tty.setraw(self.fd)
        termios.tcflush(self.fd, termios.TCIFLUSH)

    def read(self, n, timeout=5):
        data = bytearray()
        while len(data) < n:
            if not select.select([self.fd], [], [], timeout)[0]:
                raise TimeoutError(f"the bento stopped sending after {len(data)} of {n} bytes")
            try:
                new = os.read(self.fd, n - len(data))
            except OSError:
                new = b""
            if not new:
                raise Gone("Shokado left USB")
            data += new
        return bytes(data)

    def line(self, timeout=5):
        data = b""
        while not data.endswith(b"\n"):
            data += self.read(1, timeout)
        return data.decode("ascii", "replace").strip()

    def write(self, data, timeout=5):
        os.set_blocking(self.fd, False)
        sent = 0
        while sent < len(data):
            if not select.select([], [self.fd], [], timeout)[1]:
                raise TimeoutError(f"the bento stopped taking data after {sent} of {len(data)} bytes")
            sent += os.write(self.fd, data[sent : sent + 4096])
        os.set_blocking(self.fd, True)

    def send(self, command):
        self.write(command.encode() + b"\n")

    def wait_for(self, *starts, timeout=5):
        """Skip lines until one starts with any of these."""
        while not (line := self.line(timeout)).startswith(starts):
            pass
        return line

    def close(self):
        fcntl.ioctl(self.fd, termios.TIOCNXCL)
        os.close(self.fd)


def replies(port):
    lines = []
    while True:
        try:
            lines.append(port.line(timeout=0.5))
        except TimeoutError:
            return lines


def ask(port, command):
    """Something else may have had the port open just now, so try again."""
    for _ in range(4):
        port.send(command)
        if lines := replies(port):
            return lines
    sys.exit("Shokado is on USB but doesn't answer")


def charger_report(settings, meters):
    """All registers, and the ones that matter for power in words. From TI's BQ25620 datasheet."""
    registers = {0x02 + n: value for n, value in enumerate(settings)}
    registers |= {0x23 + n: value for n, value in enumerate(meters)}

    def field(at, shift, bits, step):
        return round(((registers[at] | registers[at + 1] << 8) >> shift & (1 << bits) - 1) * step)

    def current(at, shift, step):
        value = registers[at] | registers[at + 1] << 8
        return round(((value ^ 0x8000) - 0x8000 >> shift) * step)

    lines = [
        f"USB       {field(0x2C, 2, 13, 3.97)} mV, {current(0x28, 1, 2)} mA",
        f"battery   {field(0x30, 1, 12, 1.99)} mV, {current(0x2A, 2, 4)} mA (minus: it is being emptied)",
        f"system    {field(0x32, 1, 12, 1.99)} mV, behind the input {field(0x2E, 2, 13, 3.97)} mV",
        f"limits    USB at most {field(0x06, 4, 8, 20)} mA, at least {field(0x08, 5, 9, 40)} mV, charge with {field(0x02, 6, 6, 80)} mA",
        f"status    {registers[0x1D]:08b} {registers[0x1E]:08b}, faults {registers[0x1F]:08b}",
    ]
    names = [f"{at:02x}={value:02x}" for at, value in sorted(registers.items())]
    return "\n".join(lines + [" ".join(names[n : n + 13]) for n in range(0, len(names), 13)])


def charger(port):
    ask(port, "hello")
    port.send("charger")
    parts = {}
    for name in ("settings", "meters"):
        line = port.wait_for(f"# charger {name} ", "# charger failed")
        if line.startswith("# charger failed"):
            sys.exit(line[2:])
        parts[name] = bytes.fromhex(line.split()[-1])
    print(charger_report(**parts))


# The end of a build that has code for the fast memory (proto/src/lib.rs).
FAST_MARK = b"SHOKFAST"


def load(port, path):
    build = path.read_bytes()
    build += bytes(-len(build) % 4)
    crc = zlib.crc32(build)
    ask(port, "hello")
    port.send(f"load {len(build)} {crc:08x}")
    answer = port.wait_for("# takes fast code", "# load ")
    takes_fast = answer == "# takes fast code"
    if takes_fast:
        answer = port.wait_for("# load ")
    if answer == "# load ready" and build.endswith(FAST_MARK) and not takes_fast:
        sys.exit("This build needs a newer one to load it. Load the receiver build first.")
    if answer == "# load ready":
        start = time.time()
        port.write(build)
        answer = port.wait_for("# load")
    if not answer.startswith("# loaded"):
        sys.exit(answer.lstrip("# "))
    print(f"{len(build)} bytes sent in {time.time() - start:.2f} s, build {crc:08x} is starting")
    port.close()
    wait_until(lambda: not glob.glob(PORTS), 5, "Shokado didn't leave USB, so the new build didn't start")
    wait_until(lambda: glob.glob(PORTS), 60, "The new build never showed up on USB")
    time.sleep(0.5)  # until we may open the port
    lines = ask(Port(), "hello")
    print("\n".join(lines))
    if not any(f"running from memory, build {crc:08x}" in line for line in lines):
        sys.exit("That is not the build we sent")
    print("The new build is running")


def put(port, path, to, replace):
    data = path.read_bytes()
    if to.endswith("/"):
        to += path.name
    ask(port, "hello")
    # The bytes arrive in the big memory, which the screen starts.
    command = f"{'replace' if replace else 'put'} {len(data)} {zlib.crc32(data):08x} {to}"
    port.send(command)
    answer = port.wait_for("# put ", timeout=30)
    if "big memory is off" in answer:
        port.send("screen")
        port.wait_for("# screen ", timeout=30)
        port.send(command)
        answer = port.wait_for("# put ", timeout=30)
    if answer == "# put ready":
        port.write(data)
        # The card is written one block at a time.
        answer = port.wait_for("# put ", timeout=60 + len(data) // 20_000)
    if not answer.startswith("# put ok"):
        sys.exit(answer.removeprefix("# "))
    print(f"{to}: {answer.removeprefix('# put ok: ')}")


def get(port, path, to):
    """A file of the card onto the PC. The port must have answered hello."""
    port.send(f"get {path}")
    answer = port.wait_for("# get ", timeout=60)
    if not answer.startswith("# get ok"):
        sys.exit(answer.removeprefix("# "))
    words = answer.split()
    data = port.read(int(words[3]))
    if zlib.crc32(data) != int(words[-1], 16):
        sys.exit(f"{path}: wrong checksum")
    to.write_bytes(data)


def png(width, height, rows):
    """rows are bytes, red, green and blue for each pixel."""
    def part(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    pixels = zlib.compress(b"".join(b"\0" + row for row in rows), 9)
    head = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", head) + part(b"IDAT", pixels) + part(b"IEND", b"")


def picture_rows(data):
    """The panel is held sideways: its rows are our columns, the last one first."""
    pixels = struct.unpack(f"<{len(data) // 2}H", data)
    colors = {}
    for pixel in set(pixels):
        red, green, blue = pixel >> 11, pixel >> 5 & 63, pixel & 31
        colors[pixel] = bytes((red << 3 | red >> 2, green << 2 | green >> 4, blue << 3 | blue >> 2))
    columns = len(pixels) // HEIGHT
    return [b"".join(colors[pixels[(columns - 1 - x) * HEIGHT + y]] for x in range(columns)) for y in range(HEIGHT)]


def picture(port, to):
    """What is on the screen. The port must have answered hello."""
    port.send("picture")
    answer = port.wait_for("# picture starts", "# the screen", "# off", "# commands")
    if not answer.startswith("# picture starts"):
        sys.exit(answer.removeprefix("# "))
    data = port.read(int(answer.split()[-2]))
    if zlib.crc32(data) != int(port.wait_for("# picture ends").split()[-1], 16):
        sys.exit("the picture arrived damaged, try again")
    rows = picture_rows(data)
    to.parent.mkdir(parents=True, exist_ok=True)
    to.write_bytes(png(len(rows[0]) // 3, HEIGHT, rows))


def watch(port, what, seconds, value=""):
    ask(port, "hello")
    port.send(f"{what} {value}".strip())
    print(port.wait_for(f"# {what} started", f"# {what} failed", "# the screen"), flush=True)
    end = time.time() + seconds
    while (left := end - time.time()) > 0:
        try:
            print(port.line(timeout=left).removeprefix(f"# {what} "), flush=True)
        except Gone as e:
            sys.exit(str(e))
        except TimeoutError:
            break


def groove(port, percent, typed=None):
    """Pass lines both ways until Ctrl+C."""
    typed = typed or sys.stdin
    ask(port, "hello")
    port.send(f"groove {percent}".strip())
    # It opens the last project before it answers, which takes a while with many samples.
    answer = port.wait_for("# groove started", "# groove failed", timeout=120)
    print(answer.removeprefix("# "), flush=True)
    if "failed" in answer:
        sys.exit(1)
    waiting = b""
    try:
        while True:
            ready = select.select([port.fd, typed], [], [])[0]
            if port.fd in ready:
                print(port.line().removeprefix("# "), flush=True)
            if typed in ready:
                new = os.read(typed.fileno(), 1024)
                if not new:
                    return
                *lines, waiting = (waiting + new).split(b"\n")
                for line in lines:
                    port.write(line + b"\n")
    except KeyboardInterrupt:
        print()
    except Gone as e:
        sys.exit(str(e))


def files(port, folder):
    ask(port, "hello")
    port.send(f"files {folder}".strip())
    while True:
        line = port.wait_for("# folder ", "# file", timeout=30)
        print(line.removeprefix("# "))
        if line.startswith(("# files done", "# files failed")):
            return


def streams(port, folder):
    ask(port, "hello")
    port.send(f"streams {folder}".strip())
    while True:
        line = port.wait_for("# streams", timeout=60)
        print(line.removeprefix("# "), flush=True)
        if line.startswith(("# streams done", "# streams failed")):
            return


def play(port, path, percent, original):
    want = original and Path(original).read_bytes()
    ask(port, "hello")
    port.send(f"play {percent} {path}")
    while True:
        line = port.wait_for("# play", "# sound", timeout=60)
        print(line.removeprefix("# "), flush=True)
        if " failed" in line:
            sys.exit(1)
        if line.startswith("# play loaded") and want is not None:
            same = f"loaded {len(want)} bytes" in line and f"checksum {zlib.crc32(want):08x}" in line
            print("the same as on the PC" if same else "NOT the same as on the PC")
        if line.startswith("# play done"):
            return


def wait_until(true, seconds, otherwise):
    end = time.time() + seconds
    while not true():
        if time.time() > end:
            sys.exit(otherwise)
        time.sleep(0.02)


def dump(port, path):
    if path.exists():
        sys.exit(f"{path} already exists, not overwriting it")
    port.send("dump")
    while port.line() != "# dump starts":
        pass
    start = time.time()
    flash, refused = parse_dump(port.read)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(flash)
    print(f"{len(flash)} bytes in {time.time() - start:.1f} s, all checksums right")
    print(f"saved to {path}\nsha256 {hashlib.sha256(flash).hexdigest()}")
    for a, b in ranges(refused):
        print(f"WARNING: the chip refused to read {a:08x}-{b - 1:08x}, saved as zeros")
    for file in [ROOT / "private/stock/bento1.bin", *sorted((ROOT / "private/builds").glob("*/bento1.bin"))]:
        if file.exists():
            data = file.read_bytes()
            same = flash[0x40000 : 0x40000 + len(data)] == data
            print(f"installed firmware {'IS' if same else 'is not'} {file.relative_to(ROOT)}")


def peek(port, address):
    """32 bytes of the second chip, or None if it refused to read them."""
    port.send(f"peek {address:08x}")
    line = port.wait_for("# peek ")
    if line.startswith("# peek failed"):
        sys.exit(line.removeprefix("# "))
    _, _, at, answer = line.split()
    if int(at, 16) != address:
        raise ValueError(f"asked for {address:08x}, got {at}")
    return None if answer == "refused" else bytes.fromhex(answer)


def peek_range(port, start, length):
    """Returns (bytes, refused addresses). Refused ones are zeros."""
    data, refused = bytearray(), []
    for address in range(start, start + length, PEEK):
        got = peek(port, address)
        if got is None:
            refused.append(address)
        data += got or bytes(PEEK)
    return bytes(data), refused


def protection(regs):
    """What the flash controller says, from ST's manual for the STM32H750."""
    control, options, write_allowed, boot = (struct.unpack_from("<I", regs, at)[0] for at in (0x0C, 0x1C, 0x38, 0x40))
    level = {0xAA: "0 (none)", 0xCC: "2"}.get(options >> 8 & 0xFF, "1")
    return "\n".join([
        f"flash locked until the next restart: {'yes' if control & 1 else 'NO'}",
        f"read protection level: {level}",
        f"the bootloader's sector is write protected: {'no' if write_allowed & 1 else 'yes'}",
        f"boot address: {(boot & 0xFFFF) << 16:08x}",
    ])


def second(port, path):
    if path.exists():
        sys.exit(f"{path} already exists, not overwriting it")
    ask(port, "hello")
    start = time.time()
    peek(port, SECOND_FLASH)  # fails right away without the patched bento2.bin
    regs, refused_regs = peek_range(port, SECOND_REGS, SECOND_REGS_LEN)
    print("reading the second chip's flash, twice", flush=True)
    flash, refused = peek_range(port, SECOND_FLASH, SECOND_FLASH_LEN)
    if (flash, refused) != peek_range(port, SECOND_FLASH, SECOND_FLASH_LEN):
        sys.exit("the two reads differ, nothing saved")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(flash)
    path.with_suffix(".regs.bin").write_bytes(regs)
    print(f"{len(flash)} bytes, both reads the same, in {time.time() - start:.0f} s")
    print(f"saved to {path}\nsha256 {hashlib.sha256(flash).hexdigest()}")
    for a, b in ranges(refused):
        print(f"WARNING: the chip refused to read {a:08x}-{b - 1:08x}, saved as zeros")
    if refused_regs:
        print("the chip refused to say how it is protected")
    else:
        print(protection(regs))


def main():
    args = sys.argv[1:]
    simple, with_value = ("hello", "info", "reboot", "charger", "screen", "memory", "card", "loopback", "devmode"), ("color", "light")
    watched = ("touch", "controls")
    good = args and (
        (args[0] in simple and len(args) == 1)
        or (args[0] in with_value and len(args) == 2)
        or (args[0] in ("dump", "load", "second") and len(args) <= 2)
        or (args[0] in ("files", "streams") and len(args) <= 2)
        or args in (["m4"], ["m4", "start"])
        or (args[0] == "get" and len(args) == 3)
        or (args[0] == "picture" and len(args) <= 2)
        or (args[0] == "press" and len(args) == 2)
        or (args[0] == "midi" and 2 <= len(args) <= 9)
        or (args[0] in ("tap", "turn") and len(args) == 3)
        or (args[0] == "put" and (len(args) == 3 or len(args) == 4 and args[3] == "--replace"))
        or (args[0] == "play" and 2 <= len(args) <= 4 and (len(args) == 2 or args[2].isdigit() and 1 <= int(args[2]) <= 20))
        or (args[0] == "sound" and (len(args) == 1 or len(args) == 2 and args[1].isdigit() and 1 <= int(args[1]) <= 20))
        or (args[0] == "groove" and (len(args) == 1 or len(args) == 2 and args[1].isdigit() and 1 <= int(args[1]) <= 20))
        or (args[0] in watched and (len(args) == 1 or len(args) == 2 and args[1].isdigit()))
    )
    if not good:
        sys.exit(__doc__)
    port = Port()
    if args[0] == "dump":
        name = time.strftime("private/dumps/flash-%Y%m%d-%H%M%S.bin")
        dump(port, Path(args[1]) if len(args) == 2 else ROOT / name)
    elif args[0] == "second":
        name = time.strftime("private/dumps/second-%Y%m%d-%H%M%S.bin")
        second(port, Path(args[1]) if len(args) == 2 else ROOT / name)
    elif args[0] == "load":
        load(port, Path(args[1]) if len(args) == 2 else image.out_dir() / "memory.bin")
    elif args[0] == "charger":
        charger(port)
    elif args[0] in ("reboot", "devmode"):
        port.send(args[0])
        print("\n".join(replies(port)))
    elif args[0] in watched:
        watch(port, args[0], int(args[1]) if len(args) == 2 else 30)
    elif args[0] == "groove":
        groove(port, args[1] if len(args) == 2 else "")
    elif args[0] == "get":
        to = Path(args[2])
        if to.exists():
            sys.exit(f"{to} already exists, not overwriting it")
        ask(port, "hello")
        get(port, args[1], to)
        print(f"{to}: {to.stat().st_size} bytes")
    elif args[0] == "picture":
        to = Path(args[1]) if len(args) == 2 else ROOT / time.strftime("private/pictures/%Y%m%d-%H%M%S.png")
        if to.exists():
            sys.exit(f"{to} already exists, not overwriting it")
        ask(port, "hello")
        picture(port, to)
        print(f"saved to {to}")
    elif args[0] in ("press", "tap", "turn", "midi"):
        ask(port, "hello")
        port.send(" ".join(args))
        answer = port.wait_for(f"# {args[0]} ", "# off", "# commands").removeprefix("# ")
        if answer != f"{args[0]} ok":
            unknown = f"there is no {'button' if args[0] == 'press' else args[0]} {' '.join(args[1:])}"
            sys.exit(unknown if answer.startswith("commands") else answer)
    elif args[0] == "put":
        put(port, Path(args[1]), args[2], len(args) == 4)
    elif args[0] == "files":
        files(port, args[1] if len(args) == 2 else "")
    elif args[0] == "streams":
        streams(port, args[1] if len(args) == 2 else "")
    elif args[0] == "play":
        play(port, args[1], args[2] if len(args) > 2 else 3, args[3] if len(args) == 4 else None)
    elif args[0] == "sound":
        watch(port, "sound", 1800, args[1] if len(args) == 2 else "")
    elif args[0] in ("screen", "memory", "card"):
        ask(port, "hello")
        port.send({"screen": "screen", "memory": "memory 128", "card": "card 16"}[args[0]])
        print(port.wait_for(f"# {args[0]}", timeout=90))
    else:
        print("\n".join(ask(port, " ".join(args))))


if __name__ == "__main__":
    main()
