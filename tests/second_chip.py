"""The bento's second chip for the emulator: the wires that its program sees, with the pads,
knobs, buttons, lights and the main chip at their other ends. For our own bento2.bin and, to
compare, stock's."""

import math
import struct

from unicorn import (
    UC_ARCH_ARM, UC_HOOK_CODE, UC_HOOK_MEM_INVALID, UC_MODE_MCLASS, UC_MODE_THUMB, Uc, UcError,
)
from unicorn.arm_const import (
    UC_ARM_REG_C1_C0_2, UC_ARM_REG_D0, UC_ARM_REG_FPSCR, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0,
    UC_ARM_REG_PRIMASK, UC_ARM_REG_R1, UC_ARM_REG_S0, UC_ARM_REG_SP, UC_CPU_ARM_CORTEX_M7,
)

BASE, ITS_FLASH = 0x90000000, 0x08000000
RCC, PWR, GPIO, ADC, FLASH = 0x58024400, 0x58024800, 0x58020000, 0x40022000, 0x52002000
SPI1, SPI2, SPI3 = 0x40013000, 0x40003800, 0x40003C00
SCB, SYST_CVR, WATCHDOG = 0xE000ED00, 0xE000E018, 0x58004800
# The one timer with an interrupt, its place in the vector table, and what switches it on.
TIM6, TIM6_VECTOR, NVIC_ISER1 = 0x40001000, 16 + 54, 0xE000E104
TIMER_CYCLES = 2  # the timer runs at 200 MHz, half the processor's clock
DEVICES = [
    (0x40000000, 0x40000), (0x50000000, 0x10000), (0x51000000, 0x10000), (0x52000000, 0x10000),
    (0x58000000, 0x30000), (0x5C000000, 0x10000), (0xE0000000, 0x100000),
]
MEMORIES = [
    (0, 0x10000), (ITS_FLASH, 0x20000), (0x20000000, 0x20000), (0x24000000, 0x80000), (0x30000000, 0x80000),
    (0x38000000, 0x10000), (BASE, 0x80000),
]
CYCLES_PER_US = 400
LOOK = 400  # how many cycles pass each time the program looks at the clock
STOP = 0x20000000
# The clocks that say they are ready once they are on: which bit follows which.
READY = [(0, 2), (12, 13), (7, 8), (16, 17), (24, 25), (26, 27), (28, 29)]


class Port:
    """An SPI port that the second chip is in charge of. 1 MHz, so 8 us for a byte."""

    def __init__(self):
        self.sent, self.answers, self.done_at = [], [], None


class Chip:
    def __init__(self, firmware):
        # The power supply as after a power-on: until it is set up, no core voltage is ever ready.
        self.regs, self.writes, self.cycles = {PWR + 0x0C: 0b110}, [], 0
        self.supplied = False
        self.calibrated = False  # just now, so the converter ignores being switched on
        self.ports = {SPI1: Port(), SPI2: Port()}
        self.shown = []  # each pattern as the lights got it, and whether they were dark meanwhile
        self.pins = {}  # what the outputs are
        self.selected = False
        self.to_chip, self.from_chip, self.room = [], [], 0  # the link: bytes on their way
        self.converted, self.converting = 0, False
        self.readings = [0] * 32  # 16 of the knobs, 16 of the pads, as they are wired
        self.coming = None  # what they are from the next round on
        self.pressed = bytes(2)  # what the buttons' chips send
        self.fed, self.longest = 0, 0
        self.until = None  # stop when it looks at the clock then
        uc = self.uc = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        uc.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M7)
        for base, size in MEMORIES:
            uc.mem_map(base, size)
        uc.mem_write(BASE, firmware)
        uc.reg_write(UC_ARM_REG_C1_C0_2, 0xF00000)
        for base, size in DEVICES:
            uc.mmio_map(base, size, self.read, base, self.write, base)
        uc.hook_add(UC_HOOK_MEM_INVALID, self.on_invalid)
        self.stack, self.reset = struct.unpack_from("<II", firmware)
        uc.reg_write(UC_ARM_REG_SP, self.stack)

    def on_invalid(self, uc, access, addr, size, value, user):
        print(f"      no memory at {addr:08x}, from {uc.reg_read(UC_ARM_REG_PC):08x}")
        return False

    def pin(self, port, number):
        return self.pins.get((port, number), 0)

    def place(self):
        """Where the switch is: PE12, PE11, PE10 are its lines."""
        lines = (self.pin(4, 12), self.pin(4, 11), self.pin(4, 10))
        return [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0, 1, 1), (1, 1, 1), (1, 0, 1), (0, 0, 1)].index(lines)

    def convert(self):
        """The next conversion's value. The switch must have settled, or it is junk."""
        order = self.regs[ADC + 0x30]
        number = self.converted % ((order & 0xF) + 1)
        self.converted += 1
        source = [3, 4, 5, 7].index(order >> (6 + number * 6) & 0x1F)
        if self.converted <= 4:
            return 0xDEAD
        return self.readings[source // 2 * 16 + self.place() * 2 + source % 2]

    def port_status(self, base):
        port = self.ports[base]
        done = port.done_at is not None and self.cycles >= port.done_at
        return 1 << 1 | (1 << 3 if done else 0) | (1 if done and port.answers else 0)

    def read(self, uc, offset, size, base):
        addr = base + offset
        word = addr & ~3
        value = self.regs.get(word, 0)
        if word == RCC:
            for on, ready in READY:
                value = value & ~(1 << ready) | (value >> on & 1) << ready
            value |= 1 << 5
        elif word == RCC + 0x10:
            value = value & ~0x38 | (value & 7) << 3
        elif word in (PWR + 0x04, PWR + 0x18):
            value |= 1 << 13 if self.supplied else 0
        elif word == ADC:
            value = self.regs.get(ADC + 0x08, 0) & 1 | (1 << 2 if self.converting else 0)
        elif word == ADC + 0x40:
            value = self.convert()
        elif word == ADC + 0x08:
            self.regs[word] = value & ~(1 << 31)
            value = self.regs[word]
        elif word == SYST_CVR:
            self.cycles += LOOK
            if self.until is not None and self.cycles >= self.until:
                uc.emu_stop()
            value = 0xFFFFFF - self.cycles % 0x1000000
        elif word == 0x5C001000:
            value = 0x20036450
        elif word == SCB:
            value = 0x411FC271
        elif word in (SPI1 + 0x14, SPI2 + 0x14):
            value = self.port_status(word - 0x14)
        elif word in (SPI1 + 0x30, SPI2 + 0x30):
            answers = self.ports[word - 0x30].answers
            value = answers.pop(0) if answers else 0
        elif word == SPI3 + 0x14:
            value = (1 if self.to_chip else 0) | (1 << 1 if self.room > 0 else 0)
        elif word == SPI3 + 0x30:
            value = self.to_chip.pop(0)
        elif word == GPIO + 0x10:
            value = 0 if self.selected else 1 << 15
        return value >> 8 * (addr & 3) & (1 << 8 * size) - 1

    def write(self, uc, offset, size, value, base):
        addr = base + offset
        word, shift = addr & ~3, 8 * (addr & 3)
        mask = (1 << 8 * size) - 1 << shift
        old = self.regs.get(word, 0)
        self.regs[word] = old & ~mask | value << shift & mask
        self.writes.append((addr, value))
        if GPIO <= addr < GPIO + 0x2C00 and addr & 0x3FF == 0x18:
            self.set_pins((addr - GPIO) >> 10, value)
        elif addr in (SPI1 + 0x20, SPI2 + 0x20):
            self.ports[addr - 0x20].sent.append(value & 0xFF)
        elif word in (SPI1, SPI2) and value & 1 << 9 and not old & 1 << 9:
            self.go(word)
            self.regs[word] &= ~(1 << 9)
        elif addr in (SPI1 + 0x18, SPI2 + 0x18) and value & 1 << 3:
            self.ports[addr - 0x18].done_at = None
        elif addr == SPI3 + 0x20:
            self.from_chip.append(value & 0xFF)
            self.room -= 1
        elif word == SPI3:
            self.from_chip, self.to_chip, self.room = [], [], 16 if value & 1 else 0
        elif word == PWR + 0x0C:
            assert value & 0b111 == 0b010, f"the wrong power supply: {value:x}"
            self.supplied = True
        elif word == ADC + 0x08:
            if value & 1 << 31:
                self.calibrated = True
            elif value & 1 and self.calibrated:
                self.regs[word] &= ~1
                self.calibrated = False
            elif value & 1 << 2:
                assert old & 1, "it converts while it is off"
                self.converting = True
        elif word == TIM6 and value & 1 and not old & 1:
            self.timer_from = self.cycles
        elif addr == WATCHDOG and value == 0xAAAA:
            self.fed, waited = self.cycles, self.cycles - self.fed
            self.longest = max(self.longest, waited)

    def due(self):
        """When the timer interrupts next, if it can."""
        on = self.regs.get(TIM6, 0) & 1 and self.regs.get(TIM6 + 0x0C, 0) & 1
        taken = self.regs.get(NVIC_ISER1, 0) >> 22 & 1 and not self.uc.reg_read(UC_ARM_REG_PRIMASK)
        if not (on and taken):
            return None
        ticks = (self.regs.get(TIM6 + 0x2C, 0) + 1) * (self.regs.get(TIM6 + 0x28, 0) + 1)
        return self.timer_from + ticks * TIMER_CYCLES

    def interrupt(self):
        """Run the timer's handler in the middle of what runs, and go back."""
        self.timer_from = self.due()
        handler = struct.unpack("<I", self.uc.mem_read(BASE + 4 * TIM6_VECTOR, 4))[0]
        interrupted, self.until = self.uc.context_save(), None
        stack = self.uc.reg_read(UC_ARM_REG_SP)
        self.uc.reg_write(UC_ARM_REG_SP, stack - 0x40 & ~7)
        self.uc.reg_write(UC_ARM_REG_LR, STOP | 1)
        self.go_on(handler, STOP, 100_000)
        self.uc.context_restore(interrupted)

    def set_pins(self, port, value):
        before = dict(self.pins)
        for number in range(16):
            if value >> number & 1:
                self.pins[port, number] = 1
            elif value >> (number + 16) & 1:
                self.pins[port, number] = 0
        if port == 4 and before != self.pins:
            self.converted = 0  # it moved: what it measures has to settle
            if self.place() == 0:
                self.readings = self.coming or self.readings
        rose = [key for key, high in self.pins.items() if high and not before.get(key)]
        if (1, 8) in rose:
            self.shown.append((bytes(self.ports[SPI1].sent), self.pin(3, 5)))
        if (8, 4) in rose:
            self.ports[SPI2].answers = list(self.pressed)

    def go(self, base):
        port = self.ports[base]
        count = self.regs[base + 4]
        port.sent = port.sent[-count:]
        port.done_at = self.cycles + count * 8 * CYCLES_PER_US

    def start(self, stop, count=20_000_000):
        self.go_on(self.reset, stop, count)

    def go_on(self, start, stop, count):
        """Run, with the double precision that the emulator doesn't know done here."""
        while True:
            try:
                self.uc.emu_start(start | 1, stop & ~1, count=count)
                return
            except UcError:
                start = self.uc.reg_read(UC_ARM_REG_PC)
                if not Doubles(self.uc).step(start):
                    raise
                start += 4
                if start == stop & ~1:
                    return

    def call(self, function, *args):
        for reg, value in zip((UC_ARM_REG_R0, UC_ARM_REG_R1), args):
            self.uc.reg_write(reg, value)
        self.uc.reg_write(UC_ARM_REG_SP, self.stack - 0x100)
        self.uc.reg_write(UC_ARM_REG_LR, STOP | 1)
        self.go_on(function, STOP, 5_000_000)


class Doubles:
    """What the processor does with numbers of double precision, as far as stock needs it."""

    def __init__(self, uc):
        self.uc = uc

    def get(self, number):
        return struct.unpack("<d", struct.pack("<Q", self.uc.reg_read(UC_ARM_REG_D0 + number)))[0]

    def put(self, number, value):
        self.uc.reg_write(UC_ARM_REG_D0 + number, struct.unpack("<Q", struct.pack("<d", value))[0])

    def single(self, number):
        return self.uc.reg_read(UC_ARM_REG_S0 + number) & 0xFFFFFFFF

    def step(self, addr):
        first, second = struct.unpack("<HH", self.uc.mem_read(addr, 4))
        if first & 0xFFBF == 0xEEB7 and second & 0xFD0 == 0xAC0:  # from single precision
            number = self.single((second & 0xF) << 1 | second >> 5 & 1)
            self.put(second >> 12, struct.unpack("<f", struct.pack("<I", number))[0])
            return True
        if first & 0xFF00 != 0xEE00 or second & 0xF10 != 0xB00:
            return False
        to, left, right = second >> 12, first & 0xF, second & 0xF
        kind, inverted = first >> 4 & 0xB, second >> 6 & 1
        if kind == 0xB:
            return self.other(first, second)
        one, two, sum_ = self.get(left), self.get(right), self.get(to)
        ways = {
            0x0: lambda: sum_ - one * two if inverted else sum_ + one * two,
            0x2: lambda: -(one * two) if inverted else one * two,
            0x3: lambda: one - two if inverted else one + two,
            0x8: lambda: one / two if two else math.copysign(math.inf, one),
            0xA: lambda: sum_ - one * two if inverted else sum_ + one * two,
        }
        if kind not in ways:
            return False
        self.put(to, ways[kind]())
        return True

    def other(self, first, second):
        to, kind, right = second >> 12, first & 0xF, second & 0xF
        single_to = to << 1 | first >> 6 & 1
        single_right = right << 1 | second >> 5 & 1
        upper = second >> 7 & 1
        if not second >> 6 & 1:
            number = kind << 4 | right
            exponent = (0x3FC if number & 0x40 else 0x400) | number >> 4 & 3
            self.uc.reg_write(UC_ARM_REG_D0 + to, number >> 7 << 63 | exponent << 52 | (number & 0xF) << 48)
        elif kind == 0:
            self.put(to, abs(self.get(right)) if upper else self.get(right))
        elif kind == 1:
            self.put(to, math.sqrt(self.get(right)) if upper else -self.get(right))
        elif kind in (4, 5):
            one, two = self.get(to), 0.0 if kind == 5 else self.get(right)
            flags = 6 if one == two else 8 if one < two else 2
            kept = self.uc.reg_read(UC_ARM_REG_FPSCR) & 0x0FFFFFFF
            self.uc.reg_write(UC_ARM_REG_FPSCR, kept | flags << 28)
        elif kind == 7:
            number = struct.unpack("<I", struct.pack("<f", self.get(right)))[0]
            self.uc.reg_write(UC_ARM_REG_S0 + single_to, number)
        elif kind == 8:
            number = self.single(single_right)
            self.put(to, float(number - (1 << 32) if upper and number >> 31 else number))
        elif kind == 12:
            self.uc.reg_write(UC_ARM_REG_S0 + single_to, max(0, min(int(self.get(right)), 0xFFFFFFFF)))
        else:
            return False
        return True


class Stock(Chip):
    """Stock's own code, run from its reset until it waits for its interrupts. After that each
    of its functions is called by hand."""

    IDLE, MILLIS, GET_MILLIS = 0x9000254C, 0x2000D4A4, 0x9000C174
    SCAN, CONTROLS, SWITCHES, LAMPS = 0x200004D8, 0x200025AC, 0x90002D78, 0x20001EC8
    TICK, TAKE_LIGHTS, NEXT_PATTERN = 0x90001EC4, 0x90001E24, 0x90001B34

    def __init__(self, firmware):
        super().__init__(firmware)
        self.uc.hook_add(UC_HOOK_CODE, self.on_wait, None, self.GET_MILLIS, self.GET_MILLIS)
        self.start(self.IDLE)

    def on_wait(self, uc, addr, size, user):
        now = struct.unpack("<I", uc.mem_read(self.MILLIS, 4))[0]
        uc.mem_write(self.MILLIS, struct.pack("<I", now + 1))
        self.cycles += 1000 * CYCLES_PER_US

    def controls(self, updates):
        """What it would send: buttons, knobs and pads, after this many updates."""
        for part, at in ((self.readings[:16], 0), (self.readings[16:], 0x400)):
            self.uc.mem_write(self.SCAN + at, struct.pack("<16H", *part) * 32)
        for _ in range(updates):
            self.call(self.SWITCHES)
            self.call(self.TICK, self.CONTROLS)
        state = bytes(self.uc.mem_read(self.CONTROLS, 0x38))
        return state[0x14:0x16] + state[0x04:0x14] + state[0x18:0x38]

    def patterns(self, message):
        self.uc.mem_write(self.CONTROLS + 0x5C, message)
        self.call(self.TAKE_LIGHTS, self.CONTROLS)
        got = []
        for number in range(32):
            self.uc.mem_write(self.LAMPS + 0x68C, struct.pack("<I", number))
            self.call(self.NEXT_PATTERN, self.LAMPS)
            got.append(bytes(self.uc.mem_read(self.LAMPS + 0x680, 5)))
        return got
