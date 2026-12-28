//! Sends the lights their patterns, one every 0.25 ms. All of them take 8 ms.

use shokado_proto::second_chip::{Lamps, PATTERNS};

use crate::chip::*;
use crate::spi::{Spi, IN_CHARGE, ONE_MHZ, ONLY_SEND};

const EACH_US: u32 = 250;
const SPI1: Spi = Spi(0x4001_3000);
/// Low while a pattern goes out, and it shows once this is high.
const SHOW: Pin = Pin(1, 8);
/// High is dark, while it goes from one half of the lights to the other.
const DARK: Pin = Pin(3, 5);

pub struct Lights {
    pub lamps: Lamps,
    pattern: u8,
    last: u32,
    sending: bool,
}

impl Lights {
    pub fn start(now: u32) -> Self {
        DARK.output(true);
        SHOW.output(false);
        Pin(6, 11).function(5);
        Pin(1, 5).function(5);
        SPI1.set_up(ONE_MHZ, IN_CHARGE | ONLY_SEND);
        Self {
            lamps: Lamps::DARK,
            pattern: 0,
            last: now,
            sending: false,
        }
    }

    pub fn poll(&mut self, now: u32) {
        if self.sending && SPI1.ended() {
            SPI1.stop();
            SHOW.set(true);
            DARK.set(false);
            self.sending = false;
        }
        if self.sending || now.wrapping_sub(self.last) < EACH_US {
            return;
        }
        self.last = now;
        if self.pattern.is_multiple_of(PATTERNS / 2) {
            DARK.set(true);
        }
        SHOW.set(false);
        SPI1.start(&self.lamps.pattern(self.pattern));
        self.pattern = (self.pattern + 1) % PATTERNS;
        self.sending = true;
    }
}
