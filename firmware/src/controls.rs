//! The link to the second chip: pads, knobs and buttons in, lights out. SPI1, set up like
//! stock's, at nearly its speed: 0.75 MHz, stock has 0.77. At 12 MHz the bits blur. We send
//! the message for the lights, and on the PC's request the question that only a patched
//! second chip answers. See proto/src/controls.rs.

use core::ptr::{addr_of, addr_of_mut};

use shokado_proto::controls::{
    parse_controls, peek_answer, peek_question, Controls, Lights, Message, MESSAGE_LEN, PEEK_LEN,
};

use crate::clock::Millis;
use crate::mmio::*;
use crate::power;

const SPI1: u32 = 0x4001_3000;
const CR1: u32 = SPI1;
const CR2: u32 = SPI1 + 0x04;
const CFG1: u32 = SPI1 + 0x08;
const CFG2: u32 = SPI1 + 0x0C;
const STATUS: u32 = SPI1 + 0x14;
const CLEAR: u32 = SPI1 + 0x18;
const SEND: u32 = SPI1 + 0x20;
const RECEIVE: u32 = SPI1 + 0x30;
const I2S: u32 = SPI1 + 0x50;
const SPI1_CLOCK: u32 = 1 << 12;

const ON: u32 = 1;
const GO: u32 = 1 << 9;
const RECEIVED: u32 = 1;
const CAN_SEND: u32 = 1 << 1;
const ENDED: u32 = 1 << 3;
const LOST_DATA: u32 = 1 << 6;
const ALL_FLAGS: u32 = 0xFF8;
/// The port can hold this many bytes.
const QUEUE: usize = 16;
/// Without a byte.
const TIMEOUT_MS: u32 = 5;

/// The second chip starts over when it hears nothing for 100 ms. That gets both of us
/// back to the start of a message.
const START_OVER_MS: u32 = 150;
/// Not after one bad answer: the first one after it started over is always bad.
const BAD_BEFORE_SILENCE: u32 = 10;
const PATIENCE_MS: u32 = 1500;
/// Stock waits this long after letting the second chip go.
const STARTS_MS: u32 = 400;
/// Clock, data and select, on ports G, D and A.
const PINS: [(u32, u32); 4] = [(GPIOG, 9), (GPIOG, 11), (GPIOD, 7), (GPIOA, 4)];

const SILENT: &str = "the second chip doesn't answer";
const NO_ANSWER: &str = "no answer, is the second chip's bento2.bin the patched one?";

pub struct Link {
    quiet_since: Option<u32>,
    last_try: u32,
    last_good: u32,
    bad: u32,
}

/// What the last transfer got, good or not, to find out what is wrong.
#[derive(Clone, Copy)]
pub struct Last {
    pub received: usize,
    pub status: u32,
    pub bytes: Message,
}

static mut LAST: Last = Last {
    received: 0,
    status: 0,
    bytes: [0; MESSAGE_LEN],
};

pub fn last() -> Last {
    // No interrupts and one thread, so nothing else touches it.
    unsafe { addr_of!(LAST).read() }
}

impl Link {
    /// Only sets up the port. Needs full speed, which has the clock for it.
    pub fn start(time: &mut Millis) -> Self {
        modify(RCC_D2CCIP1R, 0b111 << 12, 0); // clocked by PLL1, 192 MHz
        modify(RCC_APB2ENR, 0, SPI1_CLOCK);
        read(RCC_APB2ENR);
        modify(RCC_APB2RSTR, 0, SPI1_CLOCK);
        modify(RCC_APB2RSTR, SPI1_CLOCK, 0);
        read(RCC_APB2RSTR);
        for (port, pin) in PINS {
            link_pin(port, pin);
        }
        modify(CFG1, !(0x1F << 16), 0x7000_0007); // 192 MHz / 256, 8 bits
        write(CFG2, 0x6040_0000); // we are in charge, and select the chip
        modify(I2S, 1, 0);

        Self {
            quiet_since: None,
            last_try: time.now(),
            last_good: time.now(),
            bad: 0,
        }
    }

    /// Up to 1.5 s if there is no answer.
    pub fn wait(&mut self, time: &mut Millis) -> Result<Controls, &'static str> {
        self.last_good = time.now();
        loop {
            if let Some(controls) = self.exchange(time, &Lights::default())? {
                return Ok(controls);
            }
            time.pause(2);
        }
    }

    /// Ask a patched second chip for the bytes at `address`. None: it refused to read there.
    /// Up to 1.5 s if there is no answer, as with stock's bento2.bin.
    pub fn peek(
        &mut self,
        time: &mut Millis,
        address: u32,
    ) -> Result<Option<[u8; PEEK_LEN]>, &'static str> {
        let question = peek_question(address);
        let start = time.now();
        let mut bad = 0;
        while time.now().wrapping_sub(start) < PATIENCE_MS {
            match transfer(time, &question) {
                Some(message) => match peek_answer(&message, address) {
                    Some(answer) => return Ok(answer),
                    None if parse_controls(&message).is_ok() => bad = 0,
                    None => bad += 1,
                },
                None => bad += 1,
            }
            // Out of step with each other: silence gets both back to the start of a message.
            let silent = bad >= BAD_BEFORE_SILENCE;
            bad = if silent { 0 } else { bad };
            time.pause(if silent { START_OVER_MS } else { 2 });
        }
        Err(NO_ANSWER)
    }

    /// Send the lights and get the controls, as they were one message ago. None if that
    /// message was empty or damaged, or while both sides start over. Takes 0.8 ms.
    pub fn exchange(
        &mut self,
        time: &mut Millis,
        lights: &Lights,
    ) -> Result<Option<Controls>, &'static str> {
        // We were busy with something else, so the second chip has started over.
        let now = time.now();
        if now.wrapping_sub(self.last_try) > START_OVER_MS / 2 && self.quiet_since.is_none() {
            self.last_good = now;
        }
        self.last_try = now;
        if let Some(since) = self.quiet_since {
            if time.now().wrapping_sub(since) < START_OVER_MS {
                return Ok(None);
            }
            self.quiet_since = None;
        }
        let answer = match transfer(time, &lights.message()).map(|message| parse_controls(&message))
        {
            Some(Ok(answer)) => {
                self.bad = 0;
                answer
            }
            _ => {
                self.bad += 1;
                if self.bad >= BAD_BEFORE_SILENCE {
                    self.bad = 0;
                    self.quiet_since = Some(time.now());
                }
                None
            }
        };
        if answer.is_some() {
            self.last_good = time.now();
        } else if time.now().wrapping_sub(self.last_good) > PATIENCE_MS {
            self.last_good = time.now(); // the next try may take as long
            return Err(SILENT);
        }
        Ok(answer)
    }
}

/// Hold the second chip in reset, so that its lights go dark. The wires stay low meanwhile:
/// all of them high when it starts would keep it in its own bootloader.
pub fn hold_second_chip() {
    power::pd4_high();
    for (port, pin) in PINS {
        write(port + 0x18, 1 << (pin + 16));
        modify(port, 0b11 << (pin * 2), 0b01 << (pin * 2));
    }
}

/// Let it start again. The wires stay low until [`Link::start`].
pub fn release_second_chip(time: &mut Millis) {
    power::pd4_low();
    time.pause(STARTS_MS);
}

fn link_pin(port: u32, pin: u32) {
    let two = pin * 2;
    modify(port + 0x04, 1 << pin, 0);
    modify(port + 0x08, 0b11 << two, 0b10 << two);
    modify(port + 0x0C, 0b11 << two, 0);
    let four = pin % 8 * 4;
    modify(port + 0x20 + pin / 8 * 4, 0xF << four, 5 << four);
    modify(port, 0b11 << two, 0b10 << two);
}

fn transfer(time: &mut Millis, out: &Message) -> Option<Message> {
    write(CR2, MESSAGE_LEN as u32);
    write(CLEAR, ALL_FLAGS);
    modify(CR1, 0, ON);
    modify(CR1, 0, GO);
    let mut answer = [0; MESSAGE_LEN];
    let (received, complete) = move_bytes(time, out, &mut answer);
    let last = Last {
        received,
        status: read(STATUS),
        bytes: answer,
    };
    unsafe { addr_of_mut!(LAST).write(last) };
    write(CLEAR, ALL_FLAGS);
    modify(CR1, ON, 0);
    complete.then_some(answer)
}

/// How many bytes came, and whether that was all without trouble.
fn move_bytes(time: &mut Millis, out: &Message, answer: &mut Message) -> (usize, bool) {
    let (mut sent, mut received) = (0, 0);
    let mut stuck_since = None;
    loop {
        let status = read(STATUS);
        if status & LOST_DATA != 0 {
            return (received, false);
        }
        if received == MESSAGE_LEN && status & ENDED != 0 {
            return (received, true);
        }
        let mut moved = false;
        if received < MESSAGE_LEN && status & RECEIVED != 0 {
            answer[received] = read8(RECEIVE);
            received += 1;
            moved = true;
        }
        if sent < MESSAGE_LEN && sent - received < QUEUE && status & CAN_SEND != 0 {
            write8(SEND, out[sent]);
            sent += 1;
            moved = true;
        }
        if moved {
            stuck_since = None;
        } else {
            let now = time.now();
            if now.wrapping_sub(*stuck_since.get_or_insert(now)) > TIMEOUT_MS {
                return (received, false);
            }
        }
    }
}
