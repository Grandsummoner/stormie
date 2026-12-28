//! The only power settings we touch. The user allowed PJ4 and the core voltage,
//! then PG3, PJ8, PD4 low and the USB voltage detector, all on 2026-12-22.
//! Stock's own disk mode does the same. The power supply setup was allowed on 2026-12-25,
//! as stock's app does it. Nothing here talks to the charger.

use crate::clock::Millis;
use crate::memory_protection;
use crate::mmio::*;

const PWR_CSR1: u32 = 0x5802_4804;
const PWR_CR3: u32 = 0x5802_480C;
/// The bits that say what supplies the core. They can only be set once after power-on.
const SUPPLY: u32 = 0x3F;
/// As long as these three read so, nobody has set it up.
const SUPPLY_CHOICE: u32 = 0b111;
const SUPPLY_NOT_SET_UP: u32 = 0b110;
/// The chip's own regulator alone, as stock sets it.
const SUPPLY_REGULATOR: u32 = 0b010;
const PWR_D3CR: u32 = 0x5802_4818;
const VOLTAGE_READY: u32 = 1 << 13;
const VOS1: u32 = 0b11 << 14;
const USB33_DETECTOR: u32 = 1 << 24;
const USB33_READY: u32 = 1 << 26;
const PWR_CR1: u32 = 0x5802_4800;
const BACKUP_WRITABLE: u32 = 1 << 8;
/// The start mode the bootloader and stock read: 1 is "start the app".
const RUNNING: u32 = 1;
/// The bootloader reads only the low byte of that register. The rest says how we were left.
const SWITCHED_OFF: u32 = 0x4F46_0000;

/// How the last run left the bento.
#[derive(Clone, Copy, PartialEq)]
pub enum Left {
    On,
    /// Turned off, so USB power alone must not turn it on.
    Off,
}

/// The only place that writes to the power controller.
fn change(register: u32, clear: u32, set: u32) {
    memory_protection::allow_power_controller(true);
    modify(register, clear, set);
    memory_protection::allow_power_controller(false);
}

/// Does nothing if the bits are already set, as they are in a build loaded over USB.
fn set_bits(register: u32, bits: u32) {
    if read(register) & bits != bits {
        change(register, 0, bits);
    }
}

/// After a cold start the supply isn't set up, and until it is, the chip never reports a
/// new core voltage as reached. Returns false if it doesn't report the present one.
fn supply(time: &mut Millis) -> bool {
    if read(PWR_CR3) & SUPPLY_CHOICE == SUPPLY_NOT_SET_UP {
        change(PWR_CR3, SUPPLY, SUPPLY_REGULATOR);
    }
    time.wait_for(PWR_CSR1, VOLTAGE_READY, VOLTAGE_READY)
}

fn drive(port: u32, pin: u32, high: bool) {
    write(port + 0x18, 1 << (pin + if high { 0 } else { 16 }));
}

/// Push-pull output, starting low.
fn output_low(port: u32, pin: u32) {
    drive(port, pin, false);
    modify(port + 0x04, 1 << pin, 0);
    modify(port + 0x0C, 0b11 << (pin * 2), 0);
    modify(port, 0b11 << (pin * 2), 0b01 << (pin * 2));
}

/// Without this the bootloader waits for the power button after some restarts, and a
/// hang or a `reboot` would not bring us back by itself.
pub fn mark_running() -> Left {
    set_bits(PWR_CR1, BACKUP_WRITABLE);
    let left = match read(RTC_BKP0R) & !0xFF {
        SWITCHED_OFF => Left::Off,
        _ => Left::On,
    };
    note(Left::On);
    left
}

/// Remember for the next start. Only after `mark_running`.
pub fn note(left: Left) {
    let tag = match left {
        Left::On => 0,
        Left::Off => SWITCHED_OFF,
    };
    write(RTC_BKP0R, RUNNING | tag);
}

/// PD4 low, as stock's disk mode does: the second chip runs.
pub fn pd4_low() {
    output_low(GPIOD, 4);
}

/// PD4 high: the second chip is held in reset, which is how its button lights go dark. Only
/// while off, allowed on 2026-12-26. Stock does it before a restart.
pub fn pd4_high() {
    drive(GPIOD, 4, true);
}

/// PJ4, PG3 and PJ8 high, in the order and with the pauses of stock's disk mode.
/// They go back to their reset state when the bento restarts. After loading a build
/// over USB they are still on, and stay on.
pub fn pins_on(time: &mut Millis) {
    let pins = [(GPIOJ, 4), (GPIOG, 3), (GPIOJ, 8)];
    let is_on = |(port, pin): (u32, u32)| {
        read(port) >> (pin * 2) & 0b11 == 0b01 && read(port + 0x14) >> pin & 1 == 1
    };
    if pins.into_iter().all(is_on) {
        return;
    }
    for (port, pin) in pins {
        output_low(port, pin);
    }
    for (port, pin) in pins {
        drive(port, pin, true);
        time.pause(20);
    }
    time.pause(20);
}

/// Core voltage to stock's disk mode level (VOS1).
/// Returns false if the chip doesn't report it as reached.
pub fn core_voltage(time: &mut Millis) -> bool {
    if !supply(time) {
        return false;
    }
    set_bits(PWR_D3CR, VOS1);
    time.pause(5);
    read(PWR_CSR1) & (VOLTAGE_READY | VOS1) == VOLTAGE_READY | VOS1
}

/// USB voltage detector on, as stock's disk mode does.
/// Returns true if it sees the main chip's 3.3 V USB supply.
pub fn usb_voltage_detector(time: &mut Millis) -> bool {
    set_bits(PWR_CR3, USB33_DETECTOR);
    time.pause(5);
    read(PWR_CR3) & USB33_READY != 0
}
