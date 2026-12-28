//! The big memory: 128 MB of SDRAM at C0000000, 32 bits wide, at about 96 MHz.
//! Same settings and order as stock. tests/emulate.py compares them.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::clock::Millis;
use crate::mmio::*;
use crate::{memory_protection, watchdog};

pub const START: u32 = 0xC000_0000;
pub const MEGABYTES: u32 = 128;

const FMC: u32 = 0x5200_4000;
const CONTROL: u32 = FMC + 0x140;
const TIMING: u32 = FMC + 0x148;
const COMMAND: u32 = FMC + 0x150;
const REFRESH: u32 = FMC + 0x154;
const FMC_CLOCK: u32 = 1 << 12;

/// Port, and its pins that go to the memory. No power, USB or screen pins.
const PINS: [(u32, u32); 6] = [
    (GPIOD, 0xC703),
    (GPIOE, 0xFF83),
    (GPIOF, 0xF83F),
    (GPIOG, 0x8137),
    (GPIOH, 0xFFEC),
    (GPIOI, 0x06FF),
];

/// Was it started by this build? The registers can't tell: they may be from before.
static STARTED: AtomicBool = AtomicBool::new(false);

/// Does nothing if it already runs. Before the first call, nothing may be reading from
/// this memory. load.rs takes care of that.
pub fn start(time: &mut Millis) -> Result<(), &'static str> {
    if STARTED.load(Ordering::Relaxed) {
        return Ok(());
    }
    // Its clock is the PLL's third output, 192 MHz.
    if read(RCC_CFGR) >> 3 & 0b111 != 0b011 || read(RCC_PLLCFGR) & (1 << 17) == 0 {
        return Err("the big memory needs full speed");
    }
    modify(RCC_D1CCIPR, 0b11, 1);
    modify(RCC_AHB3ENR, 0, FMC_CLOCK);
    read(RCC_AHB3ENR);
    modify(RCC_AHB3RSTR, 0, FMC_CLOCK);
    modify(RCC_AHB3RSTR, FMC_CLOCK, 0);
    read(RCC_AHB3RSTR);
    modify(RCC_AHB4ENR, 0, 0b11 << 4); // ports E and F, main() did the others
    read(RCC_AHB4ENR);
    for (port, pins) in PINS {
        for pin in (0..16).filter(|pin| pins >> pin & 1 != 0) {
            memory_pin(port, pin);
        }
    }

    write(FMC, 0x30D2); // like stock's startup: no flash chip on the first bank
    modify(CONTROL, 0x7FFF, 0x396A);
    modify(TIMING, 0x0FFF_FFFF, 0x0111_6371);
    modify(FMC, 0, 1 << 31); // on
    write(COMMAND, 0x11); // clock on
    time.pause(2);
    write(COMMAND, 0x12); // close all rows
    time.pause(1);
    write(COMMAND, 0xF3); // refresh 8 times
    time.pause(1);
    write(COMMAND, 0x0004_4414); // the chips' own settings: 2 clocks delay
    time.pause(1);
    modify(REFRESH, 0x3FFE, 728 << 1);
    time.pause(1);

    memory_protection::allow_sdram();
    if !wires_work() {
        return Err("the big memory gives wrong answers");
    }
    STARTED.store(true, Ordering::Relaxed);
    Ok(())
}

fn memory_pin(port: u32, pin: u32) {
    let two = pin * 2;
    let speed = if (port, pin) == (GPIOG, 8) { 3 } else { 2 }; // G8 is the clock
    modify(port + 0x04, 1 << pin, 0);
    modify(port + 0x08, 0b11 << two, speed << two);
    modify(port + 0x0C, 0b11 << two, 0);
    modify(
        port + 0x20 + pin / 8 * 4,
        0xF << (pin % 8 * 4),
        12 << (pin % 8 * 4),
    );
    modify(port, 0b11 << two, 0b10 << two);
}

/// One word for each address wire. A broken wire makes two of them overwrite each other.
fn wires_work() -> bool {
    let places = || (2..27).map(|bit| 1u32 << bit).chain([0]);
    for flip in [0, !0] {
        for at in places() {
            write(START + at, value(at) ^ flip);
        }
        if places().any(|at| read(START + at) != value(at) ^ flip) {
            return false;
        }
    }
    true
}

/// Different for each address, and all bits change often.
fn value(at: u32) -> u32 {
    at.wrapping_mul(0x9E37_79B1) ^ at
}

pub struct TestResult {
    pub wrong: u32,
    /// The first wrong one: address, what we wrote, what came back.
    pub first: Option<(u32, u32, u32)>,
    pub ms: u32,
}

/// Fill the first `megabytes` completely, then read all of it back. Twice, the second
/// time with every bit the other way round. Whatever was in there is gone.
pub fn test(time: &mut Millis, megabytes: u32) -> TestResult {
    const PART: u32 = 0x1_0000;
    let parts = || (0..megabytes.min(MEGABYTES) << 20).step_by(PART as usize);
    let begin = time.now();
    let (mut wrong, mut first) = (0, None);
    for flip in [0, !0] {
        for part in parts() {
            for at in (part..part + PART).step_by(4) {
                write(START + at, value(at) ^ flip);
            }
            time.now();
            watchdog::feed();
        }
        for part in parts() {
            for at in (part..part + PART).step_by(4) {
                let (want, got) = (value(at) ^ flip, read(START + at));
                if got != want {
                    wrong += 1;
                    first = first.or(Some((START + at, want, got)));
                }
            }
            time.now();
            watchdog::feed();
        }
    }
    TestResult {
        wrong,
        first,
        ms: time.now().wrapping_sub(begin),
    }
}
