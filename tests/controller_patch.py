#!/usr/bin/env python3
"""Run the patched bento2.bin in an emulator, before the real second chip sees it.

  .venv/bin/python tests/controller_patch.py

Stock's own code takes the question in and sends the reply out, with the patch in between,
and each reply is compared with what unpatched stock would send. Passing here does NOT
prove it works on the device. Needs private/stock/bento2.bin.
"""
import random
import struct
import sys
from pathlib import Path

from unicorn import UC_ARCH_ARM, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import (
    UC_ARM_REG_CONTROL, UC_ARM_REG_FAULTMASK, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_PRIMASK, UC_ARM_REG_R0,
    UC_ARM_REG_R1, UC_ARM_REG_SP, UC_CPU_ARM_CORTEX_M7,
)

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import image
import patch_controller
import stock_screen

BASE = patch_controller.BASE
FLASH, REGS, SCB, CFSR = 0x08000000, 0x52002000, 0xE000ED00, 0xE000ED28
STATE, LINK = 0x200025AC, 0x2000D4A8  # where stock keeps its controls and its link
STACK, STOP = 0x20020000, 0x20000000
# Stock's startup has filled its memory and goes on to its constructors. The emulator can't run
# those: it doesn't know an instruction at 0x9000B9B0.
MEMORY_READY = 0x900004AE
# Stock's functions: set up the controls and the link, take a message in, hand it over,
# queue the reply and finish it for sending.
SET_UP_CONTROLS, SET_UP_LINK = 0x90001FB8, 0x90011570
TAKE_IN, HAND_OVER, FILL_REPLY = 0x90011608, 0x9001169E, patch_controller.FILL_REPLY
QUEUE, FINISH = 0x900116CE, 0x900115DA
CHIP_FLASH = random.Random(5).randbytes(0x20000)


class Chip:
    def __init__(self, firmware):
        self.writes, self.refuse, self.faults = [], None, 0
        self.patch_entry = patch_controller.BASE + len(image.stock("bento2.bin")) + 4
        self.uc = uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M7)
        for base, size in [(BASE, 0x20000), (FLASH, 0x20000), (REGS, 0x1000), (0x20000000, 0x20000), (0xE000E000, 0x1000)]:
            uc.mem_map(base, size)
        uc.mem_write(BASE, firmware)
        uc.mem_write(FLASH, CHIP_FLASH)
        uc.mem_write(REGS + 0x1C, struct.pack("<I", 0x1234AA00))
        uc.hook_add(UC_HOOK_MEM_WRITE, self.on_write, None, REGS, REGS + 0xFFF)
        uc.hook_add(UC_HOOK_MEM_WRITE, self.on_write, None, 0xE000E000, 0xE000EFFF)
        uc.hook_add(UC_HOOK_MEM_READ, self.on_read, None, FLASH, FLASH + 0x1FFFF)
        uc.hook_add(UC_HOOK_MEM_READ, self.on_fault_read, None, CFSR, CFSR + 3)

    def on_write(self, uc, access, addr, size, value, user):
        self.writes.append((addr, value))
        if addr == CFSR:
            self.faults &= ~value  # writing a 1 clears a flag

    def on_read(self, uc, access, addr, size, value, user):
        if addr == self.refuse:
            self.faults |= 0x8200  # as a bus fault would

    def on_fault_read(self, uc, access, addr, size, value, user):
        uc.mem_write(CFSR, struct.pack("<I", self.faults))

    def word(self, addr):
        return struct.unpack("<I", self.uc.mem_read(addr, 4))[0]

    def run(self, start, *args, stop=STOP):
        for reg, value in zip((UC_ARM_REG_R0, UC_ARM_REG_R1), args):
            self.uc.reg_write(reg, value)
        self.uc.reg_write(UC_ARM_REG_SP, STACK)
        self.uc.reg_write(UC_ARM_REG_LR, stop | 1)
        self.uc.emu_start(start | 1, stop, count=100_000)

    def set_up(self):
        self.run(SET_UP_CONTROLS, STATE)
        self.run(SET_UP_LINK, LINK)
        # What it has measured: pads, knobs and buttons.
        self.uc.mem_write(STATE + 0x04, struct.pack("<8h", *range(100, 900, 100)))
        self.uc.mem_write(STATE + 0x14, struct.pack("<H", 0x8001))
        self.uc.mem_write(STATE + 0x18, struct.pack("<16H", *range(1000, 1016)))

    def exchange(self, message, fill):
        """One message in, the reply to it out, the way stock's loop does it."""
        self.uc.mem_write(LINK + 0x148, message)
        self.run(TAKE_IN, LINK)
        self.run(HAND_OVER, LINK, STATE + 0x54)
        self.run(fill, STATE)
        self.run(QUEUE, LINK, STATE + 0xA4)
        self.run(FINISH, LINK)
        slot = self.word(LINK + 400) & 1
        return bytes(self.uc.mem_read(LINK + slot * 0x50 + 8, 72))


def with_checksum(body):
    body = body.ljust(68, b"\0")
    return body + struct.pack("<I", stock_screen.link_checksum(body))


def lights():
    return with_checksum(struct.pack("<HHHHII", 2, 66, 1, 0, 500, 0) + bytes(range(48)))


def question(address):
    return with_checksum(struct.pack("<HHHHI", 0x5A01, 4, 1, 0, address))


def good(reply):
    """The checksum is made before the version goes into bytes 4 and 5."""
    body = reply[:4] + b"\0\0" + reply[6:68]
    return struct.unpack("<I", reply[68:])[0] == stock_screen.link_checksum(body)


def test_lock_at_start(chip):
    chip.uc.mem_write(REGS, bytes(0x100))
    reset = chip.word(BASE + 4)
    chip.run(reset & ~1, stop=patch_controller.RESET & ~1)
    flash = [(a - REGS, v) for a, v in chip.writes if REGS <= a < REGS + 0x1000]
    assert flash == [(0x0C, 1), (0x18, 1), (0x04, 0), (0x08, 0)], flash
    assert chip.word(SCB + 0x14) & 0x100 == 0, "bus faults are still ignored"
    assert chip.word(SCB + 0x24) == 0, "a bus fault handler is still on"


def test_starts_like_stock(chip, stock):
    """From the reset vector until stock has set up its memory, over junk, as after power on."""
    ends = []
    for one in (chip, stock):
        for base, size in [(0x24000000, 0x80000), (0x30000000, 0x80000), (0x38000000, 0x10000),
                           (0x58000000, 0x30000), (0x52004000, 0x2000), (0x40000000, 0x30000), (0x5C001000, 0x1000),
                           (0x51008000, 0x1000)]:
            one.uc.mem_map(base, size)
        for base, size in [(0x20000000, 0x20000), (0x24000000, 0x80000)]:
            one.uc.mem_write(base, random.Random(6).randbytes(size))
        one.uc.reg_write(UC_ARM_REG_SP, one.word(BASE))
        one.uc.emu_start(one.word(BASE + 4), MEMORY_READY, count=5_000_000)
        assert one.uc.reg_read(UC_ARM_REG_PC) == MEMORY_READY, f"stuck at {one.uc.reg_read(UC_ARM_REG_PC):08x}"
        system = [one.word(SCB + at) for at in (0x08, 0x14, 0x24, 0x88)]
        special = [one.uc.reg_read(reg) for reg in (UC_ARM_REG_SP, UC_ARM_REG_FAULTMASK, UC_ARM_REG_PRIMASK, UC_ARM_REG_CONTROL)]
        memory = [bytes(one.uc.mem_read(base, size)) for base, size in [(0x20000000, 0x20000), (0x24000000, 0x80000)]]
        ends.append((system, special, memory))
    assert ends[0][:2] == ends[1][:2], (ends[0][:2], ends[1][:2])
    assert ends[0][2] == ends[1][2], "memory differs"


def test_like_stock_when_not_asked(chip, stock):
    for message in [lights(), lights(), with_checksum(b""), lights()]:
        ours = chip.exchange(message, chip.patch_entry)
        theirs = stock.exchange(message, FILL_REPLY)
        assert ours == theirs, f"{ours.hex()}\n{theirs.hex()}"
        assert good(ours)


def test_question(chip, stock):
    for address, want in [(FLASH, CHIP_FLASH[:32]), (FLASH + 0x1FFE0, CHIP_FLASH[-32:]),
                          (REGS, bytes(chip.uc.mem_read(REGS, 32)))]:
        del chip.writes[:]
        reply = chip.exchange(question(address), chip.patch_entry)
        normal = stock.exchange(question(address), FILL_REPLY)
        assert good(reply), reply.hex()
        assert reply[26:58] == want, reply[26:58].hex()
        assert struct.unpack("<II", reply[60:68]) == (address, 0x52440001)
        assert reply[:26] == normal[:26] and reply[58:60] == normal[58:60], "buttons and knobs stay"
        assert not [a for a, _ in chip.writes if REGS <= a < REGS + 0x1000], "wrote to the flash controller"
    after = chip.exchange(lights(), chip.patch_entry)
    assert after == stock.exchange(lights(), FILL_REPLY), "the next reply is a normal one again"


def test_refused(chip, stock):
    chip.refuse = FLASH + 0x40
    reply = chip.exchange(question(FLASH + 0x40), chip.patch_entry)
    chip.refuse = None
    assert struct.unpack("<II", reply[60:68]) == (FLASH + 0x40, 0x52440002), reply.hex()
    assert chip.faults == 0, "the fault flag wasn't cleared"
    assert chip.word(SCB + 0x14) & 0x100 == 0


def test_bad_addresses(chip, stock):
    for address in [FLASH + 1, FLASH + 0x20000, FLASH - 32, REGS + 0x100, 0x20000000, 0]:
        reply = chip.exchange(question(address), chip.patch_entry)
        assert reply == stock.exchange(question(address), FILL_REPLY), f"answered {address:08x}"


def main():
    firmware = patch_controller.build().read_bytes()
    original = image.stock("bento2.bin")
    changed = [i for i in range(len(original)) if original[i] != firmware[i]]
    allowed = set(range(4, 8)) | set(range(patch_controller.CALL_AT, patch_controller.CALL_AT + 4))
    assert set(changed) <= allowed, f"stock changed at {changed}"
    failed = 0
    for name, test in [(n, t) for n, t in globals().items() if n.startswith("test_")]:
        chip, stock = Chip(firmware), Chip(original)
        chip.set_up()
        stock.set_up()
        try:
            test(chip, stock) if test.__code__.co_argcount == 2 else test(chip)
            print(f"ok    {name}")
        except AssertionError as e:
            failed += 1
            print(f"FAIL  {name}: {e}")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
