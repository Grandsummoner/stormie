//! Reads the pads and knobs through the converter, and the buttons.

use shokado_proto::second_chip::{slot, Round, INPUTS, PLACES, ROUNDS, SWITCH};

use crate::chip::*;
use crate::spi::{Spi, IN_CHARGE, ONE_MHZ};

const ADC1: u32 = 0x4002_2000;
const STATUS: u32 = ADC1;
const CONTROL: u32 = ADC1 + 0x08;
const CONFIG: u32 = ADC1 + 0x0C;
const SAMPLE_TIMES: u32 = ADC1 + 0x14;
const CONNECTED: u32 = ADC1 + 0x1C;
const ORDER: u32 = ADC1 + 0x30;
const VALUE: u32 = ADC1 + 0x40;
const COMMON: u32 = ADC1 + 0x308;

const REGULATOR_ON: u32 = 1 << 28;
const CALIBRATE: u32 = 1 << 31;
const BOOST: u32 = 0b11 << 8;
const DONE: u32 = 1 << 2;

/// PE12, PE11 and PE10: the lines of the switch.
const SWITCH_PINS: [Pin; 3] = [Pin(4, 12), Pin(4, 11), Pin(4, 10)];

pub struct Scan {
    pub rounds: [Round; ROUNDS],
    round: usize,
    place: usize,
    /// Which conversion comes next. The first four at a place are thrown away: what it
    /// measures needs time to settle.
    next: usize,
    /// How many rounds are there, up to all of them.
    done: usize,
}

impl Scan {
    pub fn start(time: &mut Time) -> Self {
        for pin in [Pin(0, 6), Pin(0, 7), Pin(1, 1), Pin(2, 4), Pin(2, 5)] {
            pin.analog();
        }
        for pin in SWITCH_PINS {
            pin.output(false);
        }
        write(CONTROL, 0); // no deep sleep
        write(COMMON, 0b10 << 16); // clocked by the bus, half of its 200 MHz
        write(CONTROL, REGULATOR_ON);
        time.pause(20);
        write(CONTROL, REGULATOR_ON | BOOST);
        write(CONTROL, REGULATOR_ON | BOOST | CALIBRATE);
        while read(CONTROL) & CALIBRATE != 0 {}
        // 16 bits, one conversion after the other, but only once the last one was read.
        write(CONFIG, 1 << 14 | 1 << 13);
        let (mut order, mut connected, mut times) = (INPUTS.len() as u32 - 1, 0, 0);
        for (place, input) in INPUTS.into_iter().map(u32::from).enumerate() {
            order |= input << (6 + place * 6);
            connected |= 1 << input;
            times |= 0b101 << (input * 3); // 64.5 clocks
        }
        write(ORDER, order);
        write(CONNECTED, connected);
        write(SAMPLE_TIMES, times);
        write(STATUS, 0x7FF);
        // Just after the calibration it may not hear that it should be on.
        while read(STATUS) & 1 == 0 {
            if read(CONTROL) & 1 == 0 {
                modify(CONTROL, 0, 1);
            }
        }
        modify(CONTROL, 0, 1 << 2);
        Self {
            rounds: [[0; 32]; ROUNDS],
            round: 0,
            place: 0,
            next: 0,
            done: 0,
        }
    }

    pub fn poll(&mut self) {
        if read(STATUS) & DONE == 0 {
            return;
        }
        // Reading it starts the next one.
        let value = read(VALUE) as u16;
        if let Some(input) = self.next.checked_sub(INPUTS.len()) {
            self.rounds[self.round][slot(self.place, input)] = value;
        }
        self.next += 1;
        if self.next < 2 * INPUTS.len() {
            return;
        }
        self.next = 0;
        self.place = (self.place + 1) % PLACES;
        for (bit, pin) in SWITCH_PINS.into_iter().enumerate() {
            pin.set(SWITCH[self.place] >> bit & 1 != 0);
        }
        if self.place == 0 {
            self.round = (self.round + 1) % ROUNDS;
            self.done = (self.done + 1).min(ROUNDS);
        }
    }

    pub fn ready(&self) -> bool {
        self.done == ROUNDS
    }

    /// The last round that is complete.
    pub fn latest(&self) -> &Round {
        &self.rounds[(self.round + ROUNDS - 1) % ROUNDS]
    }
}

/// The buttons come through two chips that hold them all at once and send them on.
pub struct Buttons {
    now: u16,
}

const SPI2: Spi = Spi(0x4000_3800);
const HOLD: Pin = Pin(8, 4);

impl Buttons {
    pub fn start() -> Self {
        for pin in [Pin(8, 1), Pin(8, 2), Pin(8, 3)] {
            pin.function(5);
        }
        HOLD.output(true);
        SPI2.set_up(ONE_MHZ, IN_CHARGE);
        Self { now: 0 }
    }

    pub fn ask(&mut self) {
        SPI2.stop();
        HOLD.set(false);
        // The write has to be through before the next one.
        HOLD.is_high();
        HOLD.set(true);
        SPI2.start(&[0, 0]);
    }

    /// Bit n is button n, once they have come.
    pub fn poll(&mut self) -> u16 {
        if SPI2.ended() {
            let first = SPI2.receive();
            let second = SPI2.receive();
            SPI2.stop();
            // The first eight to come are the other way around.
            self.now = u16::from_be_bytes([!first, second]);
        }
        self.now
    }
}
