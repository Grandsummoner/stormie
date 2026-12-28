#!/usr/bin/env python3
"""Make a bento2.bin that can also tell us what is in the second chip's own flash.

  tools/patch_controller.py     writes private/builds/controller-dump/bento2.bin

It is stock 1.7.7's with tools/controller_patch.rs added at the end. Two places in stock
point there: the reset vector, and the call that fills the reply to the main chip. The
result contains 1010music's code, so it stays private like all of private/builds/.
tests/controller_patch.py runs it in an emulator.
"""
import struct
import subprocess
import tempfile
from pathlib import Path

import image

BASE = 0x90000000
RESET_AT, RESET = 4, 0x900003C3
CALL_AT, FILL_REPLY = 0x1EE6, 0x90001DEC
OUT = image.ROOT / "private/builds/controller-dump/bento2.bin"


def assemble():
    rustc = Path.home() / ".cargo/bin/rustc"
    objcopy = next((Path.home() / ".rustup/toolchains").glob("*/lib/rustlib/*/bin/llvm-objcopy"))
    with tempfile.TemporaryDirectory() as temp:
        obj, raw = Path(temp) / "patch.o", Path(temp) / "patch.bin"
        subprocess.run(
            [rustc, "--edition", "2021", "--target", image.TARGET, "--crate-type", "lib", "--crate-name", "patch",
             "--emit", "obj", "-o", obj, image.ROOT / "tools/controller_patch.rs"],
            check=True)
        subprocess.run([objcopy, "-O", "binary", "-j", ".text.patch", obj, raw], check=True)
        return raw.read_bytes()


def call(at, to):
    """A Thumb BL instruction at address `at`."""
    offset = to - (at + 4)
    sign, high, low = offset >> 24 & 1, offset >> 12 & 0x3FF, offset >> 1 & 0x7FF
    j1, j2 = (offset >> 23 & 1) ^ sign ^ 1, (offset >> 22 & 1) ^ sign ^ 1
    return struct.pack("<HH", 0xF000 | sign << 10 | high, 0xD000 | j1 << 13 | j2 << 11 | low)


def patched(stock, patch):
    end = BASE + len(stock)
    assert len(stock) % 32 == 0, "stock's size changed"
    assert struct.unpack_from("<I", stock, RESET_AT)[0] == RESET, "not the reset vector we know"
    assert stock[CALL_AT : CALL_AT + 4] == call(BASE + CALL_AT, FILL_REPLY), "not the call we know"
    out = bytearray(stock + patch + bytes(-len(patch) % 32))
    struct.pack_into("<I", out, RESET_AT, end | 1)
    out[CALL_AT : CALL_AT + 4] = call(BASE + CALL_AT, end + 4)
    return bytes(out)


def build():
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(patched(image.stock("bento2.bin"), assemble()))
    return OUT


if __name__ == "__main__":
    path = build()
    data = path.read_bytes()
    print(f"{path.relative_to(image.ROOT)}: {len(data)} bytes, sha256 {image.hashlib.sha256(data).hexdigest()}")
