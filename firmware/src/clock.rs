//! Clocks and time.
//!
//! We run from the chip's internal 64 MHz oscillator, or from the PLL at the
//! speed stock's disk mode uses. USB only needs the bus above 30 MHz, because the
//! USB chip brings its own 60 MHz clock.

use crate::mmio::*;
use crate::watchdog;

/// The slowest the USB core's bus ever runs.
pub const SLOWEST_BUS_HZ: u32 = 64_000_000;

const SLOW_KHZ: u32 = 64_000;
/// 6.144 MHz crystal / 3 * 468 / 2.
const FULL_KHZ: u32 = 479_232;

const HSE_ON: u32 = 1 << 16;
const HSI48_ON: u32 = 1 << 12;
const PLL1_ON: u32 = 1 << 24;
/// All three PLLs, and the bits that say they are locked.
const PLLS_ON: u32 = PLL1_ON | 1 << 26 | 1 << 28;
const PLLS_READY: u32 = PLLS_ON << 1;

const SYST_CSR: u32 = 0xE000_E010;
const SYST_RVR: u32 = 0xE000_E014;
const SYST_CVR: u32 = 0xE000_E018;

/// Endless waits are fine here: the watchdog is already running.
pub fn init() {
    run_from_internal();
    // Whoever ran before us may have left these running.
    modify(RCC_CR, PLLS_ON | HSE_ON | HSI48_ON, 0);
    while read(RCC_CR) & PLLS_READY != 0 {}
    for register in [RCC_D1CCIPR, RCC_D2CCIP1R, RCC_D2CCIP2R, RCC_D3CCIPR] {
        write(register, 0);
    }
    write(SYST_CSR, 0);
    write(SYST_RVR, 0x00FF_FFFF);
    write(SYST_CVR, 0);
    write(SYST_CSR, 0b101); // count core clocks, no interrupt
}

fn run_from_internal() {
    modify(RCC_CR, 0, 1); // HSI on
    while read(RCC_CR) & (1 << 2) == 0 {}
    modify(RCC_CR, 0b11 << 3, 0); // HSI not divided: 64 MHz
    while read(RCC_CR) & (1 << 5) == 0 {}
    modify(RCC_CFGR, 0b111, 0); // run from HSI
    while read(RCC_CFGR) & (0b111 << 3) != 0 {}
    write(RCC_D1CFGR, 0); // no bus dividers
    write(RCC_D2CFGR, 0);
    write(RCC_D3CFGR, 0);
}

/// Milliseconds since it was created. Needs a call to [`Millis::now`] at least
/// every 35 ms at full speed, or 260 ms at 64 MHz, otherwise it runs slow.
pub struct Millis {
    last: u32,
    cycles: u32,
    ms: u32,
    khz: u32,
}

impl Millis {
    /// Right after [`init`].
    pub fn start() -> Self {
        Self {
            last: read(SYST_CVR),
            cycles: 0,
            ms: 0,
            khz: SLOW_KHZ,
        }
    }

    pub fn now(&mut self) -> u32 {
        let count = read(SYST_CVR); // counts down
        self.cycles += self.last.wrapping_sub(count) & 0x00FF_FFFF;
        self.last = count;
        self.ms = self.ms.wrapping_add(self.cycles / self.khz);
        self.cycles %= self.khz;
        self.ms
    }

    /// For timing things. Wraps after 71 minutes.
    pub fn micros(&mut self) -> u32 {
        let ms = self.now();
        ms.wrapping_mul(1000)
            .wrapping_add((u64::from(self.cycles) * 1000 / u64::from(self.khz)) as u32)
    }

    pub fn pause(&mut self, ms: u32) {
        let start = self.now();
        while self.now().wrapping_sub(start) < ms {
            watchdog::feed();
        }
    }

    /// Returns false if it takes more than 100 ms.
    pub fn wait_for(&mut self, addr: u32, mask: u32, value: u32) -> bool {
        let start = self.now();
        while read(addr) & mask != value {
            watchdog::feed();
            if self.now().wrapping_sub(start) > 100 {
                return false;
            }
        }
        true
    }

    /// Stock's disk mode speed, same register values: core
    /// 480 MHz, buses 240 and 120 MHz. Needs stock's core voltage first.
    /// Returns false, still at 64 MHz, if something doesn't start.
    pub fn full_speed(&mut self) -> bool {
        // Stock sets 2 flash wait states. We never write to the flash controller,
        // so check that we inherited at least that many. After a reset it's 7.
        if read(FLASH_ACR) & 0xF < 2 {
            return false;
        }
        modify(RCC_CR, PLL1_ON, HSE_ON | HSI48_ON);
        if !self.wait_for(RCC_CR, 1 << 17 | 1 << 25, 1 << 17) {
            return false;
        }
        modify(RCC_PLLCKSELR, 0x3F3, 2 | 3 << 4); // crystal / 3
        write(
            RCC_PLL1DIVR,
            (468 - 1) | (2 - 1) << 9 | (5 - 1) << 16 | (2 - 1) << 24,
        );
        modify(RCC_PLLCFGR, 0b1111, 0b0100 | 0b111 << 16);
        modify(RCC_CR, 0, PLL1_ON);
        if !self.wait_for(RCC_CR, 1 << 25, 1 << 25) {
            return false;
        }
        write(RCC_D1CFGR, 0x48); // dividers first, then the switch
        write(RCC_D2CFGR, 0x440);
        write(RCC_D3CFGR, 0x40);
        read(RCC_D3CFGR);
        self.now();
        modify(RCC_CFGR, 0b111, 0b011);
        while read(RCC_CFGR) & (0b111 << 3) != 0b011 << 3 {}
        self.khz = FULL_KHZ;
        true
    }
}
