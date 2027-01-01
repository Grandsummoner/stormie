#!/usr/bin/env python3
"""Mirror the bento's screen in a window on a PC (Windows, macOS or Linux).

    pip install pyserial
    python stormie_screen.py          find the bento by itself
    python stormie_screen.py COM5     or name its port

Press S in the window to save what it shows as a PNG.
"""

import struct
import sys
import time
import tkinter
import zlib

import serial
from serial.tools import list_ports

HEIGHT = 480


def line(port):
    return port.readline().decode("ascii", "replace").strip()


def wait_for(port, start, seconds=5):
    end = time.time() + seconds
    while time.time() < end:
        text = line(port)
        if text.startswith(start):
            return text
    raise TimeoutError(f"no answer from the bento ({start})")


def grab(port):
    """The screen as a PPM picture."""
    port.reset_input_buffer()
    port.write(b"picture\n")
    size = int(wait_for(port, "# picture starts").split()[-2])
    data = port.read(size)
    crc = int(wait_for(port, "# picture ends").split()[-1], 16)
    if len(data) != size or zlib.crc32(data) != crc:
        raise ValueError("the picture arrived damaged")
    pixels = struct.unpack(f"<{size // 2}H", data)
    colors = {}
    for pixel in set(pixels):
        red, green, blue = pixel >> 11, pixel >> 5 & 63, pixel & 31
        colors[pixel] = bytes(
            (red << 3 | red >> 2, green << 2 | green >> 4, blue << 3 | blue >> 2)
        )
    # The panel is held sideways: its rows are our columns, the last one first.
    width = len(pixels) // HEIGHT
    rows = (
        colors[pixels[(width - 1 - x) * HEIGHT + y]]
        for y in range(HEIGHT)
        for x in range(width)
    )
    return f"P6 {width} {HEIGHT} 255\n".encode() + b"".join(rows)


def find(named):
    for name in [named] if named else [found.device for found in list_ports.comports()]:
        try:
            port = serial.Serial(name, timeout=3, write_timeout=3)
            port.write(b"\nhello\n")
            time.sleep(0.3)
            if port.read(port.in_waiting or 1):
                return port
            port.close()
        except (OSError, serial.SerialException):
            pass
    sys.exit(
        "No bento found. Is it plugged in, and is no other program using its port?"
    )


def main():
    port = find(sys.argv[1] if len(sys.argv) > 1 else None)
    window = tkinter.Tk()
    window.title("Stormie screen")
    label = tkinter.Label(window)
    label.pack()

    def refresh():
        try:
            label.picture = tkinter.PhotoImage(data=grab(port), format="PPM")
            label.configure(image=label.picture)
        except (ValueError, TimeoutError) as why:
            window.title(f"Stormie screen: {why}")
        window.after(300, refresh)

    def save(_event):
        name = time.strftime("stormie-%H%M%S.png")
        label.picture.write(name, format="png")
        window.title(f"Stormie screen: saved {name}")

    window.bind("s", save)
    refresh()
    window.mainloop()


if __name__ == "__main__":
    main()
