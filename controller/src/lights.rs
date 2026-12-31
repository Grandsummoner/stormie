//! Sends the lights their patterns, one every 0.25 ms. All of them take 8 ms. A pattern's
//! time is its brightness, so it has to be the same for each: any difference shimmers.

use shokado_proto::second_chip::{Lamps, PATTERNS};

use crate::chip::*;
use crate::spi::{Spi, IN_CHARGE, ONE_MHZ, ONLY_SEND};

const EACH_US: u32 = 250;
/// The next pattern goes out this long before it is to show, far longer than it takes.
const SEND_BEFORE_US: u32 = 80;
/// The last of the time is waited out, as a turn of the main loop may take this long.
const WAIT_US: u32 = 30;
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

    pub fn poll(&mut self, time: &mut Time) {
        let since = time.now().wrapping_sub(self.last);
        if !self.sending {
            if since >= EACH_US - SEND_BEFORE_US {
                self.send();
            }
            return;
        }
        if since < EACH_US - WAIT_US {
            return;
        }
        while time.now().wrapping_sub(self.last) < EACH_US || !SPI1.ended() {}
        SPI1.stop();
        SHOW.set(true);
        DARK.set(false);
        self.sending = false;
        // From when it was due, unless that is long gone.
        let now = time.now();
        let due = self.last.wrapping_add(EACH_US);
        self.last = if now.wrapping_sub(due) < WAIT_US {
            due
        } else {
            now
        };
    }

    fn send(&mut self) {
        if self.pattern.is_multiple_of(PATTERNS / 2) {
            DARK.set(true);
        }
        SHOW.set(false);
        SPI1.start(&self.lamps.pattern(self.pattern));
        self.pattern = (self.pattern + 1) % PATTERNS;
        self.sending = true;
    }
}
