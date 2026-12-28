//! The link to the main chip, which is in charge: it selects us, and 72 bytes go both ways.
//! What we send was put together after the message before.

use shokado_proto::controls::{Message, MESSAGE_LEN};

use crate::chip::Pin;
use crate::spi::{Spi, CAN_SEND, ON, RECEIVED};

const SPI3: Spi = Spi(0x4000_3C00);
/// Low while the main chip talks to us.
const SELECT: Pin = Pin(0, 15);
/// 8 bits, and stock's choice of what to send when there is nothing.
const SIZE: u32 = 0xC07;
/// The other side is in charge. The two data wires are swapped on the board.
const FOLLOW: u32 = 0x4000_8000;

pub struct Link {
    reply: Message,
    message: Message,
    sent: usize,
    received: usize,
    /// It wasn't selected the last time either, so all that came is there.
    quiet: bool,
}

impl Link {
    pub fn start(reply: Message) -> Self {
        for pin in [Pin(2, 10), Pin(1, 4), Pin(2, 12), SELECT] {
            pin.fast();
            pin.function(6);
        }
        SPI3.set_up(SIZE, FOLLOW);
        // Not in the middle of a message.
        while !SELECT.is_high() {}
        let mut link = Self {
            reply,
            message: [0; MESSAGE_LEN],
            sent: 0,
            received: 0,
            quiet: false,
        };
        link.answer(reply);
        link
    }

    /// Be ready for the next message, with this one to give for it.
    pub fn answer(&mut self, reply: Message) {
        SPI3.stop();
        (self.reply, self.sent, self.received) = (reply, 0, 0);
        self.quiet = false;
        crate::chip::write(SPI3.0, ON);
        self.fill();
    }

    fn fill(&mut self) {
        while self.sent < MESSAGE_LEN && SPI3.status() & CAN_SEND != 0 {
            SPI3.send(self.reply[self.sent]);
            self.sent += 1;
        }
    }

    /// A message once it is complete. Then call [`Link::answer`].
    pub fn poll(&mut self) -> Option<Message> {
        let quiet = SELECT.is_high();
        while SPI3.status() & RECEIVED != 0 {
            let byte = SPI3.receive();
            if let Some(place) = self.message.get_mut(self.received) {
                *place = byte;
            }
            self.received += 1;
            self.fill();
        }
        self.fill();
        let over = quiet && self.quiet && self.received > 0;
        self.quiet = quiet;
        if !over {
            return None;
        }
        if self.received != MESSAGE_LEN {
            // Cut short: the next one starts at its beginning again.
            self.answer(self.reply);
            return None;
        }
        Some(self.message)
    }
}
