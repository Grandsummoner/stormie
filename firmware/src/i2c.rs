//! The chips we talk to over I2C: touch, audio, and the battery charger.

use crate::clock::Millis;
use crate::mmio::*;
use crate::watchdog;

#[derive(Clone, Copy)]
pub enum Chip {
    /// GT911, alone on I2C4.
    Touch,
    /// PCM3168A, on I2C1.
    Audio,
}

struct Wiring {
    port: u32,
    address: u32,
    /// Clock enable and reset register, with the port's bit in both.
    enable: (u32, u32, u32),
    /// Clock source choice: 0 is the port's bus, 120 MHz.
    source: (u32, u32),
    /// GPIO port, pin and function of the clock and the data wire.
    pins: [(u32, u32, u32); 2],
    silent: &'static str,
    slow: &'static str,
}

const CR1: u32 = 0;
const CR2: u32 = 0x04;
const TIMING: u32 = 0x10;
const STATUS: u32 = 0x18;
const CLEAR: u32 = 0x1C;
const RECEIVE: u32 = 0x24;
const SEND: u32 = 0x28;

const READ: u32 = 1 << 10;
const START: u32 = 1 << 13;
const STOP_AFTER: u32 = 1 << 25;

const CAN_SEND: u32 = 1 << 1;
const RECEIVED: u32 = 1 << 2;
const REFUSED: u32 = 1 << 4;
const STOPPED: u32 = 1 << 5;
const SENT_ALL: u32 = 1 << 6;
const BUS_TROUBLE: u32 = 0b111 << 8;

const TIMEOUT_MS: u32 = 5;

impl Chip {
    const fn wiring(self) -> Wiring {
        match self {
            Self::Touch => Wiring {
                port: 0x5800_1C00,
                address: 0x5D << 1,
                enable: (RCC_APB4ENR, RCC_APB4RSTR, 1 << 7),
                source: (RCC_D3CCIPR, 0b11 << 8),
                pins: [(GPIOD, 13, 4), (GPIOB, 8, 6)],
                silent: "the touch chip doesn't answer",
                slow: "the touch chip takes too long",
            },
            Self::Audio => Wiring {
                port: 0x4000_5400,
                address: 0x44 << 1,
                enable: (RCC_APB1LENR, RCC_APB1LRSTR, 1 << 21),
                source: (RCC_D2CCIP2R, 0b11 << 12),
                pins: [(GPIOB, 6, 4), (GPIOB, 7, 4)],
                silent: "the audio chip doesn't answer",
                slow: "the audio chip takes too long",
            },
        }
    }

    /// About 120 kHz, like stock.
    pub fn connect(self) {
        let w = self.wiring();
        modify(w.source.0, w.source.1, 0);
        let (enable, reset, bit) = w.enable;
        modify(enable, 0, bit);
        read(enable);
        modify(reset, 0, bit);
        modify(reset, bit, 0);
        read(reset);
        for (port, pin, function) in w.pins {
            bus_pin(port, pin, function);
        }
        write(w.port + TIMING, 0x10C0_EBFF);
        write(w.port + CR1, 1);
    }

    /// Let go of the wires.
    pub fn disconnect(self) {
        let w = self.wiring();
        self.listen();
        write(w.port + CR1, 0);
        modify(w.enable.0, w.enable.2, 0);
    }

    /// Both wires as inputs.
    fn listen(self) {
        for (port, pin, _) in self.wiring().pins {
            modify(port, 0b11 << (pin * 2), 0);
        }
    }

    /// Is nobody using the wires? Watches them for 2 ms, without driving them.
    pub fn is_free(self, time: &mut Millis) -> bool {
        self.listen();
        time.pause(1);
        let start = time.now();
        while time.now().wrapping_sub(start) < 2 {
            for (port, pin, _) in self.wiring().pins {
                if read(port + GPIO_IDR) >> pin & 1 == 0 {
                    return false;
                }
            }
            watchdog::feed();
        }
        true
    }

    pub fn send(self, time: &mut Millis, out: &[u8]) -> Result<(), &'static str> {
        self.exchange(time, out, &mut [])
    }

    /// Send `out`, then receive `data` if there is any. Always ends with a free bus.
    pub fn exchange(
        self,
        time: &mut Millis,
        out: &[u8],
        data: &mut [u8],
    ) -> Result<(), &'static str> {
        let w = self.wiring();
        let result = w.exchange(time, out, data);
        if result.is_err() {
            write(w.port + CR1, 0); // lets go of the bus and forgets the transfer
            read(w.port + CR1);
            read(w.port + CR1);
            read(w.port + CR1);
            write(w.port + CR1, 1);
        }
        result
    }
}

impl Wiring {
    fn exchange(&self, time: &mut Millis, out: &[u8], data: &mut [u8]) -> Result<(), &'static str> {
        let ending = if data.is_empty() { STOP_AFTER } else { 0 };
        let start = self.address | (out.len() as u32) << 16 | ending | START;
        write(self.port + CR2, start);
        for byte in out {
            self.wait(time, CAN_SEND)?;
            write(self.port + SEND, u32::from(*byte));
        }
        if !data.is_empty() {
            self.wait(time, SENT_ALL)?;
            let start = self.address | READ | (data.len() as u32) << 16 | STOP_AFTER | START;
            write(self.port + CR2, start);
            for byte in data {
                self.wait(time, RECEIVED)?;
                *byte = read(self.port + RECEIVE) as u8;
            }
        }
        self.wait(time, STOPPED)?;
        write(self.port + CLEAR, STOPPED);
        Ok(())
    }

    fn wait(&self, time: &mut Millis, flag: u32) -> Result<(), &'static str> {
        let start = time.now();
        loop {
            let status = read(self.port + STATUS);
            if status & (REFUSED | BUS_TROUBLE) != 0 {
                write(self.port + CLEAR, REFUSED | STOPPED | BUS_TROUBLE);
                return Err(self.silent);
            }
            if status & flag != 0 {
                return Ok(());
            }
            if time.now().wrapping_sub(start) > TIMEOUT_MS {
                return Err(self.slow);
            }
            watchdog::feed();
        }
    }
}

/// The battery charger, which is on the audio chip's wires. Only charger.rs uses this,
/// and it says what may be sent.
pub struct Charger(Wiring);

impl Charger {
    /// Takes the wires, if nobody else is using them.
    pub fn open(time: &mut Millis) -> Result<Self, &'static str> {
        if !Chip::Audio.is_free(time) {
            return Err("the charger's wires are busy, so nothing was sent");
        }
        Ok(Self::open_again())
    }

    const fn wiring() -> Wiring {
        Wiring {
            address: 0x6B << 1,
            silent: "the charger doesn't answer",
            slow: "the charger takes too long",
            ..Chip::Audio.wiring()
        }
    }

    /// The same without watching the wires for 3 ms first, which is too long while there is
    /// sound to fill. For when it was opened before, and we are the only ones who use them.
    pub fn open_again() -> Self {
        Chip::Audio.connect();
        Self(Self::wiring())
    }

    pub fn write(&self, time: &mut Millis, message: &[u8]) -> Result<(), &'static str> {
        self.0.exchange(time, message, &mut [])
    }

    pub fn read(
        &self,
        time: &mut Millis,
        register: u8,
        data: &mut [u8],
    ) -> Result<(), &'static str> {
        self.0.exchange(time, &[register], data)
    }
}

impl Drop for Charger {
    fn drop(&mut self) {
        Chip::Audio.disconnect();
    }
}

fn bus_pin(port: u32, pin: u32, function: u32) {
    let two = pin * 2;
    modify(port + 0x04, 0, 1 << pin); // only ever pulls low
    modify(port + 0x08, 0b11 << two, 0);
    modify(port + 0x0C, 0b11 << two, 0);
    let four = pin % 8 * 4;
    modify(port + 0x20 + pin / 8 * 4, 0xF << four, function << four);
    modify(port, 0b11 << two, 0b10 << two);
}
