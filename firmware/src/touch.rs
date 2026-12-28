//! The touch screen: a GT911 type chip at address 5D on I2C4. It is alone on that bus.
//! See i2c.rs.
//!
//! The chip keeps settings of its own that survive power off. We never write them: the
//! only thing we ever write is 0 to its status, which means "I've read this touch".

use crate::clock::Millis;
use crate::i2c::Chip;
use crate::mmio::*;
use crate::screen::{HEIGHT, WIDTH};

const CHIP_INFO: u16 = 0x8140;
const CHIP_STATUS: u16 = 0x814E;
const CHIP_POINTS: u16 = 0x814F;
pub const MAX_POINTS: usize = 5;

#[derive(Clone, Copy, Default)]
pub struct Point {
    pub finger: u8,
    /// On our picture: x to the right, y down.
    pub x: u32,
    pub y: u32,
    /// As the chip sees it: along the panel's columns, then its rows.
    pub raw: (u32, u32),
}

/// The chip's name, version, and its own size.
pub struct Touch {
    pub name: [u8; 4],
    pub version: u16,
    pub size: (u32, u32),
}

impl Touch {
    /// The screen's start also resets the touch chip, so that has to come first.
    pub fn start(time: &mut Millis) -> Result<Self, &'static str> {
        Chip::Touch.connect();
        // PJ1 chose the address during the reset. Now the chip may use that wire.
        modify(GPIOJ, 0b11 << 2, 0);

        let mut info = [0; 10];
        receive(time, CHIP_INFO, &mut info)?;
        let word = |at: usize| u16::from_le_bytes([info[at], info[at + 1]]);
        let size = (u32::from(word(6)), u32::from(word(8)));
        if size.0 == 0 || size.1 == 0 {
            return Err("the touch chip doesn't know its size");
        }
        done(time)?;
        Ok(Self {
            name: [info[0], info[1], info[2], info[3]],
            version: word(4),
            size,
        })
    }

    /// The fingers on the screen, or None if the chip has nothing new. Takes 0.5 to 5 ms.
    pub fn read(
        &self,
        time: &mut Millis,
        points: &mut [Point; MAX_POINTS],
    ) -> Result<Option<usize>, &'static str> {
        let mut status = [0];
        receive(time, CHIP_STATUS, &mut status)?;
        if status[0] & 0x80 == 0 {
            return Ok(None);
        }
        let count = usize::from(status[0] & 0xF).min(MAX_POINTS);
        for (n, point) in points.iter_mut().enumerate().take(count) {
            let mut bytes = [0; 7];
            receive(time, CHIP_POINTS + n as u16 * 8, &mut bytes)?;
            let raw = (
                u32::from(u16::from_le_bytes([bytes[1], bytes[2]])),
                u32::from(u16::from_le_bytes([bytes[3], bytes[4]])),
            );
            *point = Point {
                finger: bytes[0],
                x: (WIDTH - 1).saturating_sub(raw.1 * WIDTH / self.size.1),
                y: (raw.0 * HEIGHT / self.size.0).min(HEIGHT - 1),
                raw,
            };
        }
        done(time)?;
        Ok(Some(count))
    }
}

/// Tell the chip that it may write the next touch.
fn done(time: &mut Millis) -> Result<(), &'static str> {
    let [high, low] = CHIP_STATUS.to_be_bytes();
    Chip::Touch.send(time, &[high, low, 0])
}

fn receive(time: &mut Millis, from: u16, data: &mut [u8]) -> Result<(), &'static str> {
    Chip::Touch.exchange(time, &from.to_be_bytes(), data)
}
