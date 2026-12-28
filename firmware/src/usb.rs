//! The USB port: USB1_OTG_HS with an external USB chip on the ULPI bus.
//! Pins and register settings match stock's disk mode.

use crate::clock::{Millis, SLOWEST_BUS_HZ};
use crate::mmio::*;
use crate::watchdog;
use synopsys_usb_otg::{PhyType, UsbPeripheral};

const GRSTCTL: u32 = USB1_OTG_HS + 0x10;
const GUSBCFG: u32 = USB1_OTG_HS + 0x0C;
/// Window to the USB chip's own registers.
const GCCFG: u32 = USB1_OTG_HS + 0x38;
const DCTL: u32 = USB1_OTG_HS + 0x804;
const DSTS: u32 = USB1_OTG_HS + 0x808;

const ULPI_PINS: [(u32, u32); 12] = [
    (GPIOA, 5),  // CK
    (GPIOI, 11), // DIR
    (GPIOC, 0),  // STP
    (GPIOH, 4),  // NXT
    (GPIOA, 3),  // D0
    (GPIOB, 0),  // D1
    (GPIOB, 1),  // D2
    (GPIOB, 10), // D3
    (GPIOB, 11), // D4
    (GPIOB, 12), // D5
    (GPIOB, 13), // D6
    (GPIOB, 5),  // D7
];

pub struct Usb1;

unsafe impl UsbPeripheral for Usb1 {
    const REGISTERS: *const () = USB1_OTG_HS as *const ();
    const HIGH_SPEED: bool = true;
    const FIFO_DEPTH_WORDS: usize = 1024;
    const ENDPOINT_COUNT: usize = 9;

    /// Already done by [`init`].
    fn enable() {}

    fn ahb_frequency_hz(&self) -> u32 {
        SLOWEST_BUS_HZ
    }

    fn phy_type(&self) -> PhyType {
        PhyType::ExternalHighSpeed
    }
}

/// Pins and bus clock. Once, after the power pins. The ports must be on.
pub fn init() {
    for (port, pin) in ULPI_PINS {
        let afr = port + 0x20 + (pin / 8) * 4;
        modify(port + 0x04, 1 << pin, 0); // push-pull
        modify(port + 0x08, 0b11 << (pin * 2), 0b10 << (pin * 2)); // high speed
        modify(port + 0x0C, 0b11 << (pin * 2), 0); // no pull
        modify(afr, 0xF << (pin % 8 * 4), 10 << (pin % 8 * 4)); // AF10
        modify(port, 0b11 << (pin * 2), 0b10 << (pin * 2)); // alternate function
    }

    modify(RCC_AHB1ENR, 0, 1 << 25 | 1 << 26); // USB1 and its ULPI clock
    read(RCC_AHB1ENR);
}

/// Leave the bus, so the PC notices the next setup as a new device.
pub fn disconnect(time: &mut Millis) {
    modify(DCTL, 0, 1 << 1);
    time.pause(20);
    modify(RCC_AHB1RSTR, 0, 1 << 25);
    modify(RCC_AHB1RSTR, 1 << 25, 0);
    read(RCC_AHB1RSTR);
}

/// Reset the USB core and put it in device mode.
/// Returns false if the USB chip gives no clock within `timeout_ms`.
pub fn start_core(time: &mut Millis, timeout_ms: u32) -> bool {
    modify(GCCFG, 1 << 16, 0); // internal USB transceiver off
    modify(GUSBCFG, 1 << 22 | 1 << 21 | 1 << 20 | 1 << 17 | 1 << 6, 0); // use ULPI

    // This reset only finishes when the USB chip's clock is running.
    let start = time.now();
    while read(GRSTCTL) & (1 << 31) == 0 {}
    modify(GRSTCTL, 0, 1);
    while read(GRSTCTL) & 1 != 0 {
        watchdog::feed();
        if time.now().wrapping_sub(start) > timeout_ms {
            return false;
        }
    }
    modify(GUSBCFG, 1 << 29, 1 << 30); // device mode, takes up to 25 ms
    time.pause(50);
    true
}

/// Notices when the connection is dead. The PC sends a new frame number at least every
/// millisecond, whatever else happens. The driver doesn't look at that, and would believe
/// in the connection forever.
pub struct Frames {
    last: u32,
    moved_at: u32,
}

impl Frames {
    const DEAD_MS: u32 = 1_000;

    pub fn new(now: u32) -> Self {
        Self {
            last: 0,
            moved_at: now,
        }
    }

    pub fn alive(&mut self, now: u32) -> bool {
        let number = read(DSTS) >> 8 & 0x3FFF;
        if number != self.last {
            self.last = number;
            self.moved_at = now;
        }
        now.wrapping_sub(self.moved_at) < Self::DEAD_MS
    }
}
