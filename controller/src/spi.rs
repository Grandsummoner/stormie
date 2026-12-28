//! What the three SPI ports have in common.

use crate::chip::*;

pub const ON: u32 = 1;
pub const GO: u32 = 1 << 9;
pub const RECEIVED: u32 = 1;
pub const CAN_SEND: u32 = 1 << 1;
pub const ENDED: u32 = 1 << 3;

#[derive(Clone, Copy)]
pub struct Spi(pub u32);

impl Spi {
    pub fn set_up(self, speed_and_size: u32, mode: u32) {
        write(self.0, 0);
        write(self.0 + 0x08, speed_and_size);
        // Before the mode, or being in charge would end at once.
        write(self.0, 1 << 12);
        write(self.0 + 0x0C, mode);
        write(self.0 + 0x50, 0);
    }

    pub fn status(self) -> u32 {
        read(self.0 + 0x14)
    }

    pub fn send(self, byte: u8) {
        write8(self.0 + 0x20, byte);
    }

    pub fn receive(self) -> u8 {
        read8(self.0 + 0x30)
    }

    /// As the one in charge: send these, which must fit in the port (16 bytes).
    pub fn start(self, bytes: &[u8]) {
        write(self.0 + 0x04, bytes.len() as u32);
        modify(self.0, 0, ON);
        for &byte in bytes {
            self.send(byte);
        }
        modify(self.0, 0, GO);
    }

    pub fn ended(self) -> bool {
        self.status() & ENDED != 0
    }

    /// Off, which also empties it.
    pub fn stop(self) {
        modify(self.0, ON, 0);
        write(self.0 + 0x18, 0xFF8);
    }
}

/// 32 MHz / 32, 8 bits.
pub const ONE_MHZ: u32 = 0x4000_0007;
/// In charge, without a pin that selects the other side.
pub const IN_CHARGE: u32 = 0x4440_0000;
pub const ONLY_SEND: u32 = 1 << 17;
