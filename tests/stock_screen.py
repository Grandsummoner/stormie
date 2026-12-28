"""Run the screen and memory startup of stock's own disk mode in an emulator and record
every register write, plus the timing its main app uses. emulate.py compares ours with it. Reads private/stock/, writes nothing."""
import struct
import sys
from pathlib import Path

from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE
from unicorn import UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3
from unicorn.arm_const import UC_ARM_REG_SP, UC_CPU_ARM_CORTEX_M7

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import image

RCC, DSI = 0x58024400, 0x50000000
MAIN, TICK, DELAY, FATAL, PRINT = 0x080E4684, 0x080E5A70, 0x080E5A7C, 0x080E40F0, 0x080E2E66
DISK_MODE = 0x080E0000
CLOCKS = 0x080E4100
RESET_PINS, SCREEN, LTDC_ON = 0x080E2070, 0x080E2188, 0x080E2212
OBJECT, END = 0x240017D4, 0x20001000
MEMORY, MEMORY_OBJECT = 0x080E3DE4, 0x24001EDC
SCREEN_START = [(RESET_PINS, OBJECT), (SCREEN, OBJECT), (LTDC_ON, OBJECT)]
MEMORY_START = [(MEMORY, MEMORY_OBJECT)]
# Its I2C setup, with the values its main() puts in the handle for I2C4.
I2C_SETUP, I2C_HANDLE = 0x080E9088, 0x24070000
TOUCH_START = [(I2C_SETUP, I2C_HANDLE)]
TOUCH_HANDLE = [(I2C_HANDLE, (0x58001C00, 0x10C0EBFF, 0, 1) + (0,) * 20)]

# The link to the second chip: its setup, then the start of one transfer. That only
# happens if there is a message, so put the start of one there.
LINK_SETUP, LINK_SEND, LINK_OBJECT = 0x080E39E0, 0x080E3A8C, 0x24001C8C
PERIPHERAL_CLOCKS = 0x080E41C0
LINK_START = [(PERIPHERAL_CLOCKS, 0), (LINK_SETUP, LINK_OBJECT), (LINK_SEND, LINK_OBJECT)]
LINK_MESSAGE = [(LINK_OBJECT + 8, (66 << 16 | 2,))]

# The sound: the bus to the audio chip, then the sound port, its memory transfers and the
# chip itself. Messages to the chip are recorded, not sent.
SOUND, SOUND_OBJECT, SOUND_BUFFER = 0x080E0608, 0x240000A4, 0x2405C000
CHIP_READ, CHIP_WRITE = 0x080E2CE4, 0x080E2C84
SOUND_START = [(PERIPHERAL_CLOCKS, 0), (I2C_SETUP, I2C_HANDLE), (SOUND, SOUND_OBJECT)]
SOUND_HANDLE = [(I2C_HANDLE, (0x40005400, 0x10C0EBFF, 0, 1) + (0,) * 20)]

# The SD card's pins.
CARD_PINS, CARD_HANDLE = 0x080E3C54, 0x24070200
CARD_START = [(CARD_PINS, CARD_HANDLE)]
CARD_MEMORY = [(CARD_HANDLE, (0x52007000,))]


def record(calls, memory=()):
    """A list of (address, old value, new value), ("pause", ms) and
    ("chip", I2C address, register, value)."""
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M7)
    uc.mem_map(0x08000000, 0x200000)
    firmware = image.stock("bento1.bin")
    uc.mem_write(image.FLASH_BASE, firmware)
    for base, size in [(0x20000000, 0x20000), (0x24000000, 0x80000), (0x30000000, 0x48000)]:
        uc.mem_map(base, size)
    regs, log, tick = {}, [], 0

    def on_read(uc, access, addr, size, _value, _):
        base = addr & ~3
        value = regs.get(base, 0)
        if base == RCC:  # everything that is on is ready
            value |= (value & 0x15011080) << 1 | 4
        elif base == RCC + 0x10:
            value = value & ~0x38 | (value & 7) << 3
        elif base == DSI + 0x40C:
            value = 0x1100
        elif base == DSI + 0x74:
            value = 0x15
        elif base == 0x58024804:
            value = 0xE000
        elif base == 0x58024818:
            value |= 0x2000
        uc.mem_write(base, struct.pack("<I", value))

    def on_write(uc, access, addr, size, value, _):
        base, shift = addr & ~3, (addr & 3) * 8
        mask = ((1 << size * 8) - 1) << shift
        old = regs.get(base, 0)
        new = old & ~mask | value << shift & mask
        regs[base] = new & ~0x2A022104 if base == RCC else new
        log.append((base, old, regs[base]))

    for base, size in [
        (0x40000000, 0x2000000),
        (0x48000000, 0x100000),
        (0x50000000, 0x3000000),
        (0x58000000, 0x100000),
        (0x5C000000, 0x100000),
        (0xE0000000, 0x100000),
    ]:
        uc.mem_map(base, size)
        uc.hook_add(UC_HOOK_MEM_READ, on_read, None, base, base + size - 1)
        uc.hook_add(UC_HOOK_MEM_WRITE, on_write, None, base, base + size - 1)

    def on_function(uc, address, *_):
        nonlocal tick
        if address == TICK:
            tick += 1
            uc.reg_write(UC_ARM_REG_R0, tick)
        elif address == DELAY:
            log.append(("pause", uc.reg_read(UC_ARM_REG_R0)))
        elif address == FATAL:
            raise AssertionError("stock stopped with an error")
        elif address == CHIP_WRITE:
            stack = uc.mem_read(uc.reg_read(UC_ARM_REG_SP), 4)
            chip, register = uc.reg_read(UC_ARM_REG_R2), uc.reg_read(UC_ARM_REG_R3)
            log.append(("chip", chip, register, stack[0]))
        elif address == CHIP_READ:
            uc.reg_write(UC_ARM_REG_R0, 0xC0)  # what stock waits for
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for address in (TICK, DELAY, FATAL, PRINT, CHIP_READ, CHIP_WRITE):
        uc.hook_add(UC_HOOK_CODE, on_function, None, address, address)

    sp, pc = struct.unpack_from("<II", firmware, DISK_MODE - image.FLASH_BASE)
    uc.reg_write(UC_ARM_REG_SP, sp)
    uc.emu_start(pc | 1, MAIN, count=5_000_000)
    for function, thing in [(CLOCKS, 0), *calls]:
        if function == calls[0][0]:
            log.clear()
            for address, words in memory:
                uc.mem_write(address, struct.pack(f"<{len(words)}I", *words))
        for register, value in [(UC_ARM_REG_R0, thing), (UC_ARM_REG_R1, thing), (UC_ARM_REG_R2, 1)]:
            uc.reg_write(register, value)
        uc.reg_write(UC_ARM_REG_LR, END | 1)
        uc.emu_start(function | 1, END, count=20_000_000)
        assert uc.reg_read(UC_ARM_REG_PC) == END, f"{function:08x} did not finish"
    return log, regs


def link_checksum(data):
    """What stock's own code makes of this, for the link to the second chip."""
    return call(0x080E2F98, 0x20000000, len(data), data)


def button_lights():
    """The number of each button's light, from stock's own table. That counts from the last."""
    return [15 - call(0x080F5BA0, 0, button) for button in range(16)]


def call(function, first, second, data=b""):
    """Run one of stock's functions that needs nothing else, with data at 20000000."""
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M7)
    uc.mem_map(0x08000000, 0x200000)
    uc.mem_write(image.FLASH_BASE, image.stock("bento1.bin"))
    uc.mem_map(0x20000000, 0x20000)
    uc.mem_write(0x20000000, data)
    for register, value in [
        (UC_ARM_REG_R0, first),
        (UC_ARM_REG_R1, second),
        (UC_ARM_REG_SP, 0x2001F000),
        (UC_ARM_REG_LR, END | 1),
    ]:
        uc.reg_write(register, value)
    uc.emu_start(function | 1, END, count=1_000_000)
    assert uc.reg_read(UC_ARM_REG_PC) == END
    return uc.reg_read(UC_ARM_REG_R0) & 0xFFFFFFFF


def main_app_timing():
    """{register: value} for the picture timing in stock's main app. Its two functions
    for that run here, with everything around them left out."""
    LTDC_SETUP, VIDEO_MODE = 0x08072CC0, 0x08072AC0
    SEND, DELAY_MS, PIXEL_CLOCK, DSI_HANDLE = 0x08072900, 0x080439A0, 0x08044740, 0x24020168
    uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M7)
    uc.mem_map(0x08000000, 0x200000)
    uc.mem_write(image.FLASH_BASE, image.stock("bento1.bin"))
    uc.mem_map(0x20000000, 0x20000)
    uc.mem_map(0x24000000, 0x80000)
    uc.mem_map(DSI, 0x2000)  # DSI and LTDC, plain memory is enough here

    def skip(uc, *_):
        uc.reg_write(UC_ARM_REG_R0, 0)
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))

    for address in (SEND, DELAY_MS, PIXEL_CLOCK):
        uc.hook_add(UC_HOOK_CODE, skip, None, address, address)
    uc.mem_write(DSI_HANDLE, struct.pack("<I", DSI))
    for function, handle in [(LTDC_SETUP, 0x24030000), (VIDEO_MODE, 0)]:
        uc.reg_write(UC_ARM_REG_R0, 0)
        uc.reg_write(UC_ARM_REG_R1, handle)
        uc.reg_write(UC_ARM_REG_SP, 0x2001F000)
        uc.reg_write(UC_ARM_REG_LR, END | 1)
        uc.emu_start(function | 1, END, count=1_000_000)
        assert uc.reg_read(UC_ARM_REG_PC) == END, f"{function:08x} did not finish"
    timing = [DSI + r for r in (0x18, 0x3C, 0x48, 0x4C, 0x50, 0x54, 0x58, 0x5C, 0x60)]
    timing += [DSI + 0x1000 + r for r in (0x08, 0x0C, 0x10, 0x14)]
    return {r: struct.unpack("<I", uc.mem_read(r, 4))[0] for r in timing}


def panel_commands(writes):
    """[bytes sent to the panel], from (address, old, new)."""
    out, data = [], b""
    for address, _, value in writes:
        if address == DSI + 0x70:
            data += struct.pack("<I", value)
        elif address == DSI + 0x6C:
            kind = value & 0x3F
            length = {0x39: value >> 8 & 0xFFFF, 0x05: 1, 0x15: 2}.get(kind)
            if length:  # the others are questions, not commands
                data = data if kind == 0x39 else struct.pack("<H", value >> 8 & 0xFFFF)
                out.append(data[:length])
            data = b""
    return out
