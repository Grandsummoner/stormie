//! Registers, pins, clocks and time. Peripheral addresses are from ST's RM0433 manual.

pub fn read(addr: u32) -> u32 {
    unsafe { (addr as *const u32).read_volatile() }
}

pub fn write(addr: u32, value: u32) {
    unsafe { (addr as *mut u32).write_volatile(value) }
}

pub fn read8(addr: u32) -> u8 {
    unsafe { (addr as *const u8).read_volatile() }
}

pub fn write8(addr: u32, value: u8) {
    unsafe { (addr as *mut u8).write_volatile(value) }
}

pub fn modify(addr: u32, clear: u32, set: u32) {
    write(addr, read(addr) & !clear | set);
}

const RCC: u32 = 0x5802_4400;
const CR: u32 = RCC;
const CFGR: u32 = RCC + 0x10;
const D1CFGR: u32 = RCC + 0x18;
const D2CFGR: u32 = RCC + 0x1C;
const D3CFGR: u32 = RCC + 0x20;
const PLLCKSELR: u32 = RCC + 0x28;
const PLLCFGR: u32 = RCC + 0x2C;
const PLL1DIVR: u32 = RCC + 0x30;
const PLL1FRACR: u32 = RCC + 0x34;
const PLL2DIVR: u32 = RCC + 0x38;
const PLL2FRACR: u32 = RCC + 0x3C;
const D2CCIP1R: u32 = RCC + 0x50;
const AHB1RSTR: u32 = RCC + 0x80;
const APB1LRSTR: u32 = RCC + 0x90;
const APB2RSTR: u32 = RCC + 0x98;
const AHB1ENR: u32 = RCC + 0xD8;
const AHB4ENR: u32 = RCC + 0xE0;
const APB1LENR: u32 = RCC + 0xE8;
const APB2ENR: u32 = RCC + 0xF0;
const PWR_CSR1: u32 = 0x5802_4804;
const PWR_CR3: u32 = 0x5802_480C;
const PWR_D3CR: u32 = 0x5802_4818;
/// What PWR_CR3 says of the power supply, and that nobody has chosen one since the power-on.
const SUPPLY: u32 = 0b111;
const SUPPLY_NOT_SET_UP: u32 = 0b110;
const SUPPLY_REGULATOR: u32 = 0b010;
const VOLTAGE_READY: u32 = 1 << 13;

const PLL1_ON: u32 = 1 << 24;
const PLL2_ON: u32 = 1 << 26;
const PLL3_ON: u32 = 1 << 28;

const SYST_CSR: u32 = 0xE000_E010;
const SYST_RVR: u32 = 0xE000_E014;
const SYST_CVR: u32 = 0xE000_E018;
const CYCLES_PER_US: u32 = 400;

/// Stock's clocks: 400 MHz from the internal oscillator, 200 MHz for the buses, and 32 MHz
/// for the SPI ports. The code runs from the QSPI chip meanwhile, whose clock comes from the
/// same bus, so it ends at the speed that chip runs at in stock. How that is divided is
/// not ours to touch. Endless waits are fine: the watchdog is running.
pub fn start_clocks() {
    modify(CR, 0, 1);
    while read(CR) & 1 << 2 == 0 {}
    modify(CR, 0b11 << 3, 0); // 64 MHz
    while read(CR) & 1 << 5 == 0 {}
    modify(CFGR, 0b111, 0);
    while read(CFGR) & 0b111 << 3 != 0 {}
    modify(CR, PLL1_ON | PLL2_ON | PLL3_ON, 0);
    while read(CR) & (PLL1_ON | PLL2_ON | PLL3_ON) << 1 != 0 {}

    // As stock does it: the chip's own regulator. Until this is set up, which only a power-on
    // undoes, the core voltage never gets ready.
    if read(PWR_CR3) & SUPPLY == SUPPLY_NOT_SET_UP {
        modify(PWR_CR3, SUPPLY, SUPPLY_REGULATOR);
    }
    while read(PWR_CSR1) & VOLTAGE_READY == 0 {}
    modify(PWR_D3CR, 0, 0b11 << 14); // the core voltage for 400 MHz
    while read(PWR_D3CR) & VOLTAGE_READY == 0 {}

    write(PLLCKSELR, 4 << 12 | 16 << 4); // 16 MHz and 4 MHz
    write(PLLCFGR, 0x01FF_00C4);
    write(PLL1DIVR, 0x0104_02C7); // * 200 / 2
    write(PLL1FRACR, 0);
    write(PLL2DIVR, 0x0303_1E1F); // * 32 / 16
    write(PLL2FRACR, 0);
    modify(CR, 0, PLL1_ON | PLL2_ON);
    while read(CR) & PLL1_ON << 1 == 0 || read(CR) & PLL2_ON << 1 == 0 {}

    // Divide the buses before they get faster.
    write(D1CFGR, 0x48);
    write(D2CFGR, 0x440);
    write(D3CFGR, 0x40);
    modify(CFGR, 0b111, 0b011);
    while read(CFGR) & 0b111 << 3 != 0b011 << 3 {}

    write(D2CCIP1R, 1 << 12); // SPI1 to 3 from PLL2
    modify(AHB4ENR, 0, 0b1_0101_1111); // ports A to E, G and I
    modify(AHB1ENR, 0, 1 << 5); // the converters
    modify(APB1LENR, 0, 1 << 14 | 1 << 15); // SPI2 and SPI3
    modify(APB2ENR, 0, 1 << 12); // SPI1
    read(APB2ENR);
    // Whatever the bootloader did with them.
    for (register, ours) in [
        (AHB1RSTR, 1 << 5),
        (APB1LRSTR, 1 << 14 | 1 << 15),
        (APB2RSTR, 1 << 12),
    ] {
        modify(register, 0, ours);
        modify(register, ours, 0);
        read(register);
    }

    write(SYST_CSR, 0);
    write(SYST_RVR, 0x00FF_FFFF);
    write(SYST_CVR, 0);
    write(SYST_CSR, 0b101); // count core clocks, no interrupt
}

/// Microseconds since the start. Has to be asked every 40 ms.
#[derive(Default)]
pub struct Time {
    last: u32,
    cycles: u32,
    us: u32,
}

impl Time {
    pub fn now(&mut self) -> u32 {
        let count = 0x00FF_FFFF - read(SYST_CVR);
        self.cycles += count.wrapping_sub(self.last) & 0x00FF_FFFF;
        self.last = count;
        self.us = self.us.wrapping_add(self.cycles / CYCLES_PER_US);
        self.cycles %= CYCLES_PER_US;
        self.us
    }

    pub fn pause(&mut self, us: u32) {
        let start = self.now();
        while self.now().wrapping_sub(start) < us {}
    }
}

pub fn feed_watchdog() {
    write(0x5800_4800, 0xAAAA);
}

/// A pin: its port, A is 0, and its number.
#[derive(Clone, Copy)]
pub struct Pin(pub u32, pub u32);

impl Pin {
    fn port(self) -> u32 {
        0x5802_0000 + self.0 * 0x400
    }

    fn mode(self, mode: u32) {
        modify(self.port(), 0b11 << (self.1 * 2), mode << (self.1 * 2));
    }

    pub fn analog(self) {
        self.mode(0b11);
    }

    pub fn output(self, high: bool) {
        self.set(high);
        self.mode(0b01);
    }

    /// Give it to a peripheral.
    pub fn function(self, number: u32) {
        let shift = self.1 % 8 * 4;
        modify(
            self.port() + 0x20 + self.1 / 8 * 4,
            0xF << shift,
            number << shift,
        );
        self.mode(0b10);
    }

    /// For the link, as stock does.
    pub fn fast(self) {
        modify(
            self.port() + 0x08,
            0b11 << (self.1 * 2),
            0b10 << (self.1 * 2),
        );
    }

    pub fn set(self, high: bool) {
        write(
            self.port() + 0x18,
            1 << (self.1 + if high { 0 } else { 16 }),
        );
    }

    pub fn is_high(self) -> bool {
        read(self.port() + 0x10) & 1 << self.1 != 0
    }
}
