#!/usr/bin/env python3
"""Decompile stock 1.7.7 with Ghidra into private/stock/decompiled/ and private/stock/disasm/ (both private, ignored by git).

Needs Ghidra in ~/tools and a JDK 25 in ~/tools/jdk-25. Reads private/stock/bento1.bin and private/stock/bento2.bin, never writes them."""

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

import image

# name, file, offset in the file, end, address
PARTS = [
    ("app", "bento1.bin", 0x00000, 0xA0000, 0x08040000),
    ("diskmode", "bento1.bin", 0xA0000, 0xC0000, 0x080E0000),
    ("m4", "bento1.bin", 0xC0000, None, 0x08100000),
    ("bento2", "bento2.bin", 0x00000, None, 0x90000000),
]


def main():
    headless = sorted(Path.home().glob("tools/ghidra_*/support/analyzeHeadless"))[-1]
    env = dict(os.environ, JAVA_HOME=str(Path.home() / "tools/jdk-25"))  # Ghidra 12.2 needs 25
    project = image.STOCK / "ghidra"
    shutil.rmtree(project, ignore_errors=True)
    project.mkdir()
    scripts = image.ROOT / "tools/ghidra"
    with tempfile.TemporaryDirectory() as temp:
        for name, file, start, end, address in PARTS:
            part = Path(temp) / f"{name}.bin"
            part.write_bytes(image.stock(file)[start:end])
            subprocess.run(
                [headless, project, "stock", "-import", part, "-loader", "BinaryLoader",
                 "-loader-baseAddr", hex(address), "-processor", "ARM:LE:32:Cortex",
                 "-scriptPath", scripts, "-preScript", "Export.java", "seed",
                 "-postScript", "Export.java", image.STOCK],
                env=env, check=True)


if __name__ == "__main__":
    main()
