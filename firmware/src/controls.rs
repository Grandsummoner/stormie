//! The link to the second chip: pads, knobs and buttons in, lights out. SPI1, set up like
//! stock's, at nearly its speed: 0.75 MHz, stock has 0.77. At 12 MHz the bits blur. We send
//! the message for the lights, and on the PC's request the question that only a patched
//! second chip answers. See proto/src/controls.rs.
//!
//! A message takes 0.8 ms, which nothing waits for (#147): [`Link::send`] starts it, the timer's
//! interrupt moves its bytes, and [`Link::answer`] picks up what came back.

use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicBool, Ordering};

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
/// For a whole message.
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
    /// Since when a message of [`Link::send`] is on its way.
    pending: Option<u32>,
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
    // The interrupt writes it too, so it is held off meanwhile.
    cortex_m::interrupt::free(|_| unsafe { addr_of!(LAST).read() })
}

/// The message that is on its way.
struct Flight {
    out: Message,
    answer: Message,
    sent: usize,
    received: usize,
    /// All of it came, without trouble.
    complete: bool,
}

/// Only touched with the interrupt held off, or by the interrupt.
static mut FLIGHT: Flight = Flight {
    out: [0; MESSAGE_LEN],
    answer: [0; MESSAGE_LEN],
    sent: 0,
    received: 0,
    complete: false,
};
static MOVING: AtomicBool = AtomicBool::new(false);

/// Called by the timer's interrupt, every 125 us.
pub fn tick() {
    if MOVING.load(Ordering::Relaxed) {
        advance();
    }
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
            pending: None,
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
    /// message was empty or damaged, or while both sides start over. Waits for it, 0.8 ms.
    pub fn exchange(
        &mut self,
        time: &mut Millis,
        lights: &Lights,
    ) -> Result<Option<Controls>, &'static str> {
        self.pending = None;
        if !self.may_send(time) {
            return Ok(None);
        }
        let message = transfer(time, &lights.message());
        self.judge(time, message)
    }

    /// The same without waiting: [`Link::answer`] has what comes back. Does nothing while a
    /// message is on its way.
    pub fn send(&mut self, time: &mut Millis, lights: &Lights) {
        if self.pending.is_none() && self.may_send(time) {
            start(&lights.message());
            self.pending = Some(self.last_try);
        }
    }

    /// What [`Link::exchange`] would have said, once the message of [`Link::send`] is over.
    /// None until then, and if nothing was sent.
    pub fn answer(&mut self, time: &mut Millis) -> Option<Result<Option<Controls>, &'static str>> {
        let mut since = Some(self.pending?);
        let message = arrived(time, &mut since)?;
        self.pending = None;
        Some(self.judge(time, message))
    }

    /// Not while the second chip is left to start over.
    fn may_send(&mut self, time: &mut Millis) -> bool {
        // We were busy with something else, so the second chip has started over.
        let now = time.now();
        if now.wrapping_sub(self.last_try) > START_OVER_MS / 2 && self.quiet_since.is_none() {
            self.last_good = now;
        }
        self.last_try = now;
        if let Some(since) = self.quiet_since {
            if now.wrapping_sub(since) < START_OVER_MS {
                return false;
            }
            self.quiet_since = None;
        }
        true
    }

    fn judge(
        &mut self,
        time: &mut Millis,
        message: Option<Message>,
    ) -> Result<Option<Controls>, &'static str> {
        let answer = match message.map(|message| parse_controls(&message)) {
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
    // A message on its way is of no more use.
    cortex_m::interrupt::free(|_| {
        if MOVING.load(Ordering::Relaxed) {
            end(false);
        }
    });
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

/// Send a message and wait for what comes back. One that is on its way ends first.
fn transfer(time: &mut Millis, out: &Message) -> Option<Message> {
    let mut since = None;
    while MOVING.load(Ordering::Relaxed) {
        if arrived(time, &mut since).is_some() {
            break;
        }
    }
    start(out);
    since = None;
    loop {
        if let Some(message) = arrived(time, &mut since) {
            return message;
        }
    }
}

fn start(out: &Message) {
    write(CR2, MESSAGE_LEN as u32);
    write(CLEAR, ALL_FLAGS);
    modify(CR1, 0, ON);
    modify(CR1, 0, GO);
    cortex_m::interrupt::free(|_| {
        // Safe: the interrupt is held off.
        let flight = unsafe { &mut *addr_of_mut!(FLIGHT) };
        (flight.out, flight.answer) = (*out, [0; MESSAGE_LEN]);
        (flight.sent, flight.received, flight.complete) = (0, 0, false);
        MOVING.store(true, Ordering::Relaxed);
    });
}

/// None while the message is on its way, then what came back, if that was all without
/// trouble. Moves bytes itself too. `since` is when it began, or None until it was first
/// seen to be on its way: the clock is only read for a message that isn't over.
fn arrived(time: &mut Millis, since: &mut Option<u32>) -> Option<Option<Message>> {
    cortex_m::interrupt::free(|_| {
        if MOVING.load(Ordering::Relaxed) {
            advance();
        }
        if MOVING.load(Ordering::Relaxed) {
            let now = time.now();
            if now.wrapping_sub(*since.get_or_insert(now)) <= TIMEOUT_MS {
                return None;
            }
            end(false);
        }
        // Safe: the interrupt is held off.
        let flight = unsafe { &*addr_of!(FLIGHT) };
        Some(flight.complete.then_some(flight.answer))
    })
}

/// Move what can be moved without waiting. Only with the interrupt held off, or by it.
fn advance() {
    // Safe: as said above, so nothing else is at it.
    let flight = unsafe { &mut *addr_of_mut!(FLIGHT) };
    loop {
        let status = read(STATUS);
        if status & LOST_DATA != 0 {
            return end(false);
        }
        if flight.received == MESSAGE_LEN && status & ENDED != 0 {
            return end(true);
        }
        let mut moved = false;
        if flight.received < MESSAGE_LEN && status & RECEIVED != 0 {
            flight.answer[flight.received] = read8(RECEIVE);
            flight.received += 1;
            moved = true;
        }
        let queued = flight.sent - flight.received;
        if flight.sent < MESSAGE_LEN && queued < QUEUE && status & CAN_SEND != 0 {
            write8(SEND, flight.out[flight.sent]);
            flight.sent += 1;
            moved = true;
        }
        if !moved {
            return;
        }
    }
}

/// Only like [`advance`].
fn end(complete: bool) {
    // Safe: as above.
    let flight = unsafe { &mut *addr_of_mut!(FLIGHT) };
    flight.complete = complete;
    let last = Last {
        received: flight.received,
        status: read(STATUS),
        bytes: flight.answer,
    };
    unsafe { addr_of_mut!(LAST).write(last) };
    write(CLEAR, ALL_FLAGS);
    modify(CR1, ON, 0);
    MOVING.store(false, Ordering::Relaxed);
}
