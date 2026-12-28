"""A small exFAT filesystem with files in it, for the emulator's SD card. mkfs.exfat makes the
empty one, we add the files, and fsck.exfat has to agree that the result is good."""
import struct
import subprocess
import tempfile
from pathlib import Path

END = 0xFFFFFFFF


class Image:
    def __init__(self, megabytes=16):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "card.img"
            with open(path, "wb") as f:
                f.truncate(megabytes << 20)
            subprocess.run(["mkfs.exfat", "-c", "4K", str(path)], check=True, capture_output=True)
            self.data = bytearray(path.read_bytes())
        d = self.data
        self.fat, = struct.unpack_from("<I", d, 80)
        self.heap, self.count, root = struct.unpack_from("<III", d, 88)
        self.fat *= 512
        self.heap *= 512
        self.size = 512 << d[109]
        entries = self.chain(root)
        records = b"".join(self.cluster(c) for c in entries)
        for at in range(0, len(records), 32):
            if records[at] == 0x81:
                self.bitmap = struct.unpack_from("<I", records, at + 20)[0]
        self.next = 2
        # A folder is [clusters, records used, in one piece, its record set and parent].
        used = next(at for at in range(0, len(records), 32) if records[at] == 0) // 32
        self.root = [entries, used, False, None]

    def offset(self, cluster):
        return self.heap + (cluster - 2) * self.size

    def cluster(self, n):
        return bytes(self.data[self.offset(n) : self.offset(n) + self.size])

    def chain(self, first):
        out = []
        while first != END:
            out.append(first)
            first, = struct.unpack_from("<I", self.data, self.fat + first * 4)
        return out

    def used(self, cluster):
        at = self.offset(self.bitmap) + (cluster - 2) // 8
        return self.data[at] >> (cluster - 2) % 8 & 1

    def take(self, count, apart):
        """Free clusters: in one piece, or with a gap after each."""
        out, at = [], self.next
        while len(out) < count:
            if self.used(at):
                assert apart or not out, "no room in one piece"
            else:
                out.append(at)
                at += 1 if apart else 0
            at += 1
        for n in out:
            self.data[self.offset(self.bitmap) + (n - 2) // 8] |= 1 << (n - 2) % 8
        return out

    def link(self, clusters):
        for n, after in zip(clusters, clusters[1:] + [END]):
            struct.pack_into("<I", self.data, self.fat + n * 4, after)

    def write(self, clusters, content):
        for i, n in enumerate(clusters):
            part = content[i * self.size : (i + 1) * self.size]
            self.data[self.offset(n) : self.offset(n) + self.size] = part.ljust(self.size, b"\0")

    def add(self, parent, name, attributes, first, length, contiguous, deleted=False):
        units = name.encode("utf-16-le")
        parts = [units[i : i + 30].ljust(30, b"\0") for i in range(0, len(units), 30)]
        hashed = 0
        for byte in name.upper().encode("utf-16-le"):
            hashed = ((hashed >> 1 | hashed << 15) + byte) & 0xFFFF
        flags = (1 if length else 0) | (2 if contiguous and length else 0)
        records = bytearray(struct.pack("<BBHH26x", 0x85, 1 + len(parts), 0, attributes))
        records += struct.pack("<BBxBH2xQ4xIQ", 0xC0, flags, len(units) // 2, hashed, length, first, length)
        for part in parts:
            records += bytes([0xC1, 0]) + part
        total = 0
        for i, byte in enumerate(records):
            if i not in (2, 3):
                total = ((total >> 1 | total << 15) + byte) & 0xFFFF
        struct.pack_into("<H", records, 2, total)
        if deleted:
            for at in range(0, len(records), 32):
                records[at] &= 0x7F
        clusters, used = parent[0], parent[1]
        for at in range(0, len(records), 32):
            i, inside = divmod(used * 32, self.size)
            assert i < len(clusters), "folder is full"
            to = self.offset(clusters[i]) + inside
            self.data[to : to + 32] = records[at : at + 32]
            used += 1
        parent[1] = used

    def file(self, parent, name, content, apart=False, deleted=False):
        clusters = self.take(-(-len(content) // self.size), apart) if content else []
        if apart:
            self.link(clusters)
        self.write(clusters, content)
        first = clusters[0] if clusters else 0
        self.add(parent, name, 0x20, first, len(content), not apart, deleted)
        if deleted:
            for n in clusters:
                self.data[self.offset(self.bitmap) + (n - 2) // 8] &= ~(1 << (n - 2) % 8)

    def folder(self, parent, name, clusters=1, apart=False):
        taken = self.take(clusters, apart)
        if apart:
            self.link(taken)
        self.write(taken, b"")
        self.add(parent, name, 0x10, taken[0], clusters * self.size, not apart)
        return [taken, 0, not apart, None]

    def check(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "card.img"
            path.write_bytes(self.data)
            run = subprocess.run(["fsck.exfat", "-n", str(path)], capture_output=True, text=True)
        assert run.returncode == 0, run.stdout + run.stderr
