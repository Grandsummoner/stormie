#!/usr/bin/env python3
"""Test tools/shokado.py against a fake Shokado on a pseudo terminal."""
import contextlib
import io
import os
import random
import struct
import sys
import tempfile
import threading
import time
import tty
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import shokado

FLASH = random.Random(2).randbytes(shokado.FLASH_LEN)
SECOND = random.Random(3).randbytes(shokado.SECOND_FLASH_LEN)


def blocks(damage=None):
    for i in range(shokado.FLASH_LEN // 1024):
        data = FLASH[i * 1024 : i * 1024 + 1024]
        block = struct.pack("<4sIII", b"SHKB", 0x08000000 + i * 1024, 1024, 0) + data
        block += struct.pack("<I", zlib.crc32(block))
        yield block[:99] + bytes([block[99] ^ 1]) + block[100:] if i == damage else block


def run(args, damage=None, broken_load=None, deaf=0):
    master, slave = os.openpty()
    tty.setraw(slave)
    state = {"gone": 0, "build": None, "deaf": deaf}

    def ports(_):
        state["gone"] -= state["gone"] > 0
        return [] if state["gone"] else [os.ttyname(slave)]

    shokado.glob.glob = ports

    def read_line():
        line = b""
        while not line.endswith(b"\n"):
            line += os.read(master, 1)
        return line

    def peek(address):
        if broken_load == "stock bento2":
            return b"# peek failed: no answer\r\n"
        at = address - shokado.SECOND_FLASH
        data = SECOND[at : at + 32] if at < len(SECOND) else bytes(32)
        word = "refused" if address == shokado.SECOND_FLASH + 64 else data.hex()
        return f"# peek {address:08x} {word}\r\n".encode()

    def answer(line):
        if line.startswith(b"peek "):
            return peek(int(line.split()[1], 16))
        if line == b"dump\n":
            return b"# hello\r\n# dump starts\r\n" + b"".join(blocks(damage)) + b"# dump ends\r\n"
        if line.startswith(b"load "):
            _, size, crc = line.split()
            if broken_load == "old receiver":
                return b"# load ready\r\n"
            os.write(master, b"# takes fast code\r\n# load ready\r\n")
            data = b""
            while len(data) < int(size):
                data += os.read(master, 4096)
            if broken_load == "checksum" or zlib.crc32(data) != int(crc, 16):
                return b"# load failed: wrong checksum\r\n"
            state["build"] = b"00000000" if broken_load == "other build" else crc
            state["gone"] = 10
            return b"# loaded, starting it\r\n"
        if line.startswith(b"get "):
            if line == b"get /nothing\n":
                return b"# get failed: there is no such file or folder\r\n"
            data = FLASH[:3000]
            crc = zlib.crc32(data) ^ (line == b"get /damaged\n")
            return b"# get ok: %d bytes, checksum %08x\r\n%s" % (len(data), crc, data)
        if line.startswith((b"put ", b"replace ")):
            _, size, crc, path = line.split(maxsplit=3)
            os.write(master, b"# put ready\r\n")
            data = b""
            while len(data) < int(size):
                data += os.read(master, 4096)
            if zlib.crc32(data) != int(crc, 16):
                return b"# put failed: wrong checksum\r\n"
            if path == b"/taken\n" and line.startswith(b"put "):
                return b"# put failed: there is such a file already\r\n"
            return b"# put ok: " + size + b" bytes in 5 ms\r\n"
        if line == b"picture\n":
            # Red at the top left as we hold it, which is the panel's last row, and blue
            # below it. The rest is green.
            pixels = [0x07E0] * (1280 * 480)
            pixels[1279 * 480 : 1279 * 480 + 2] = [0xF800, 0x001F]
            data = struct.pack(f"<{len(pixels)}H", *pixels)
            crc = zlib.crc32(data) ^ (damage is not None)
            return b"# picture starts, %d bytes\r\n%s# picture ends, checksum %08x\r\n" % (len(data), data, crc)
        if line.startswith(b"press "):
            return b"# press ok\r\n" if line == b"press inst\n" else b"# commands: hello\r\n"
        if line in (b"tap 640 240\n", b"turn 1 -3\n"):
            return b"# " + line.split()[0] + b" ok\r\n"
        if line == b"charger\n":
            settings, meters = bytearray(0x1E), bytearray(0x16)
            settings[4:6], meters[9:11] = b"\xb0\x04", b"\xb0\x13"  # 1.5 A, 5 V
            meters[5:7] = b"\xf6\xff"  # -5 steps of 2 mA
            return b"# charger settings %s\r\n# charger meters %s\r\n" % (settings.hex().encode(), meters.hex().encode())
        if line == b"groove 5\n":
            return b"# groove started, empty\r\n"
        if line == b"kit 1 /Kits/A\n":
            return b"# groove ok: track 1 has 3 sounds\r\n"
        if state["deaf"]:
            state["deaf"] -= 1
            return b""
        return b"# hello, running from memory, build " + state["build"] + b"\r\n" if state["build"] else b"# hello\r\n"

    def device():
        with contextlib.suppress(OSError):
            while True:
                data = answer(read_line())
                while data:
                    data = data[os.write(master, data[:4096]) :]

    threading.Thread(target=device, daemon=True).start()
    sys.argv = ["shokado.py", *args]
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        shokado.main()
    return out.getvalue()


with tempfile.TemporaryDirectory() as tmp:
    assert run(["hello"]) == "# hello\n"
    assert run(["hello"], deaf=2) == "# hello\n", "no retry"
    report = run(["charger"])
    assert "USB       5002 mV, -10 mA" in report and "USB at most 1500 mA" in report, report
    assert "02=00" in report and "38=00" in report and "20=" not in report, report
    build = Path(tmp) / "build.bin"
    build.write_bytes(FLASH[:50001])  # gets padded to a multiple of 4
    assert "The new build is running" in run(["load", str(build)])
    for problem, message in [("checksum", "load failed: wrong checksum"), ("other build", "not the build we sent")]:
        try:
            run(["load", str(build)], broken_load=problem)
            raise SystemExit(f"FAIL  {problem} went unnoticed")
        except SystemExit as e:
            assert message in str(e), e
    fast = Path(tmp) / "fast.bin"
    fast.write_bytes(bytes(64) + shokado.FAST_MARK)
    assert "The new build is running" in run(["load", str(fast)])
    try:
        run(["load", str(fast)], broken_load="old receiver")
        raise SystemExit("FAIL  a build was sent to one that can't take it")
    except SystemExit as e:
        assert "needs a newer one" in str(e), e
    assert run(["put", str(build), "/Kits/"]) == "/Kits/build.bin: 50001 bytes in 5 ms\n"
    assert run(["put", str(build), "/taken", "--replace"]).startswith("/taken: ")
    try:
        run(["put", str(build), "/taken"])
        raise SystemExit("FAIL  a file was replaced unasked")
    except SystemExit as e:
        assert str(e) == "put failed: there is such a file already", e
    got = Path(tmp) / "got.bin"
    assert run(["get", "/a file", str(got)]) == f"{got}: 3000 bytes\n"
    assert got.read_bytes() == FLASH[:3000]
    for path, to, message in [
        ("/a file", got, "already exists"),
        ("/nothing", Path(tmp) / "none", "get failed: there is no such file or folder"),
        ("/damaged", Path(tmp) / "none", "wrong checksum"),
    ]:
        try:
            run(["get", path, str(to)])
            raise SystemExit(f"FAIL  {message} went unnoticed")
        except SystemExit as e:
            assert message in str(e), e
    assert not (Path(tmp) / "none").exists()
    shot = Path(tmp) / "shot.png"
    assert run(["picture", str(shot)]) == f"saved to {shot}\n"
    head, _, rest = shot.read_bytes().partition(b"IDAT")
    assert struct.unpack(">II", head[16:24]) == (1280, 480)
    pixels = zlib.decompress(rest)
    line = 1 + 1280 * 3
    assert len(pixels) == 480 * line and pixels[1:7] == b"\xff\0\0\0\xff\0"
    assert pixels[line : line + 7] == b"\0\0\0\xff\0\xff\0"
    assert run(["press", "inst"]) == ""
    assert run(["tap", "640", "240"]) == ""
    assert run(["turn", "1", "-3"]) == ""
    for args, damage, message in [
        (["picture", str(shot)], None, "already exists"),
        (["picture", str(Path(tmp) / "none")], 1, "damaged"),
        (["press", "nose"], None, "there is no button nose"),
    ]:
        try:
            run(args, damage=damage)
            raise SystemExit(f"FAIL  {message} went unnoticed")
        except SystemExit as e:
            assert message in str(e), e
    assert not (Path(tmp) / "none").exists()
    good = Path(tmp) / "good.bin"
    assert "all checksums right" in run(["dump", str(good)])
    assert good.read_bytes() == FLASH
    bad = Path(tmp) / "bad.bin"
    try:
        run(["dump", str(bad)], damage=1000)
        raise SystemExit("FAIL  damaged dump was accepted")
    except ValueError as e:
        assert "block 1000: wrong checksum" in str(e)
    assert not bad.exists()
    assert shokado.ranges([0, 32, 96]) == [[0, 64], [96, 128]]
    second = Path(tmp) / "second.bin"
    said = run(["second", str(second)])
    assert "refused to read 08000040-0800005f" in said, said
    assert second.read_bytes() == SECOND[:64] + bytes(32) + SECOND[96:]
    assert second.with_suffix(".regs.bin").read_bytes() == bytes(256)
    try:
        run(["second", str(Path(tmp) / "none.bin")], broken_load="stock bento2")
        raise SystemExit("FAIL  stock's bento2.bin went unnoticed")
    except SystemExit as e:
        assert str(e) == "peek failed: no answer", e

def groove():
    """What is typed reaches the bento, and what it says is shown."""
    read, write = os.pipe()
    real = shokado.groove

    def with_typing(port, percent):
        def type_it():
            os.write(write, b"kit 1 /Ki")
            os.write(write, b"ts/A\n")
            time.sleep(2)
            os.close(write)

        threading.Thread(target=type_it, daemon=True).start()
        real(port, percent, os.fdopen(read, "rb", buffering=0))

    shokado.groove = with_typing
    try:
        return run(["groove", "5"])
    finally:
        shokado.groove = real


assert groove() == "groove started, empty\ngroove ok: track 1 has 3 sounds\n"
print("ok    pc tool")
