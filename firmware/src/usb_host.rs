//! The second USB port of the chip, where a controller can be plugged in (#58): USB2_OTG_FS
//! on PA11 and PA12 as the host, with its own transceiver. PB15 switches the 5 V for the
//! controller, on as stock does it (allowed by the user on 2026-12-30), and only while the
//! groovebox is open. `proto/src/usb_host.rs` decides what is said.

use core::ptr::addr_of_mut;

use shokado_proto::usb_host::{Bus, Host, Kind, Outcome, Pid, Transaction};
pub use shokado_proto::usb_host::{State, PACKET};

use crate::clock::Millis;
use crate::mmio::*;

const BASE: u32 = 0x4008_0000;
const GUSBCFG: u32 = BASE + 0x0C;
const GRSTCTL: u32 = BASE + 0x10;
const GINTSTS: u32 = BASE + 0x14;
const GRXSTSP: u32 = BASE + 0x20;
const GRXFSIZ: u32 = BASE + 0x24;
const HNPTXFSIZ: u32 = BASE + 0x28;
const GCCFG: u32 = BASE + 0x38;
const HPTXFSIZ: u32 = BASE + 0x100;
const HCFG: u32 = BASE + 0x400;
const HFIR: u32 = BASE + 0x404;
const HFNUM: u32 = BASE + 0x408;
const HPRT: u32 = BASE + 0x440;
/// Channel 0, the only one we use.
const HCCHAR: u32 = BASE + 0x500;
const HCINT: u32 = BASE + 0x508;
const HCTSIZ: u32 = BASE + 0x510;
const PCGCCTL: u32 = BASE + 0xE00;
const FIFO: u32 = BASE + 0x1000;

const CLOCK: u32 = 1 << 27; // in AHB1ENR and AHB1RSTR
const POWER_PIN: u32 = 15;
/// In HPRT: these are cleared by writing a one, and one of them switches the port off.
const PORT_FLAGS: u32 = 1 << 1 | 1 << 2 | 1 << 3 | 1 << 5;
const PORT_CONNECTED: u32 = 1;
const PORT_RESET: u32 = 1 << 8;
const PORT_POWER: u32 = 1 << 12;
const START: u32 = 1 << 31;
const STOP: u32 = 1 << 30;

/// The channel and what it has read.
struct Port {
    buffer: [u8; PACKET],
    got: usize,
    ended: Option<Outcome>,
}

impl Bus for Port {
    fn connected(&mut self) -> bool {
        read(HPRT) & PORT_CONNECTED != 0
    }

    fn reset(&mut self, on: bool) {
        let port = read(HPRT) & !(PORT_FLAGS | PORT_RESET);
        write(HPRT, port | if on { PORT_RESET } else { 0 });
    }

    fn start(&mut self, transaction: &Transaction, output: &[u8]) {
        halt_channel();
        write(HCINT, u32::MAX);
        (self.got, self.ended) = (0, None);
        let pid = match transaction.pid {
            Pid::Data0 => 0,
            Pid::Data1 => 2,
            Pid::Setup => 3,
        };
        let largest = u32::from(transaction.largest);
        let len = if transaction.input {
            largest
        } else {
            output.len() as u32
        };
        write(HCTSIZ, len | 1 << 19 | pid << 29); // one packet
        let kind = match transaction.kind {
            Kind::Control => 0,
            Kind::Bulk => 2,
            Kind::Interrupt => 3,
        };
        // An interrupt endpoint is asked in the next frame, so say whether that is odd.
        let odd = u32::from(kind == 3 && read(HFNUM) & 1 == 0);
        // A low speed device isn't marked as one: MIDI needs full speed.
        write(
            HCCHAR,
            largest
                | u32::from(transaction.endpoint) << 11
                | u32::from(transaction.input) << 15
                | kind << 18
                | 1 << 20
                | u32::from(transaction.address) << 22
                | odd << 29
                | START,
        );
        for four in output.chunks(4) {
            let mut word = [0; 4];
            word[..four.len()].copy_from_slice(four);
            write(FIFO, u32::from_le_bytes(word));
        }
    }

    fn poll(&mut self, input: &mut [u8; PACKET]) -> Option<Outcome> {
        // A few entries at most: what arrived, and that it is complete.
        for _ in 0..4 {
            if read(GINTSTS) & 1 << 4 == 0 {
                break;
            }
            self.take_entry();
        }
        let flags = read(HCINT);
        if self.ended.is_none() {
            self.ended = if flags & 1 != 0 {
                Some(Outcome::Done(0))
            } else if flags & 1 << 3 != 0 {
                Some(Outcome::Stall)
            } else if flags & 1 << 4 != 0 {
                Some(Outcome::Nak)
            } else if flags & 0b1111 << 7 != 0 {
                Some(Outcome::Error)
            } else {
                None
            };
            // Anything but done leaves the channel on: switch it off first.
            if !matches!(self.ended, None | Some(Outcome::Done(_))) {
                write(HCCHAR, read(HCCHAR) | STOP | START);
            }
        }
        match self.ended? {
            Outcome::Done(_) => {
                self.ended = None;
                input[..self.got].copy_from_slice(&self.buffer[..self.got]);
                Some(Outcome::Done(self.got))
            }
            other => {
                let halted = flags & 1 << 1 != 0;
                halted.then(|| {
                    self.ended = None;
                    other
                })
            }
        }
    }
}

impl Port {
    /// The next entry of what was received.
    fn take_entry(&mut self) {
        let entry = read(GRXSTSP);
        let (kind, len) = (entry >> 17 & 0xF, (entry >> 4 & 0x7FF) as usize);
        if kind != 2 {
            return;
        }
        for n in 0..len.div_ceil(4) {
            let word = read(FIFO).to_le_bytes();
            if n * 4 < PACKET {
                self.buffer[n * 4..][..4].copy_from_slice(&word);
            }
        }
        self.got = len.min(PACKET);
    }
}

fn halt_channel() {
    if read(HCCHAR) & START == 0 {
        return;
    }
    write(HCCHAR, read(HCCHAR) | STOP | START);
    for _ in 0..1000 {
        if read(HCINT) & 1 << 1 != 0 {
            break;
        }
    }
}

struct Controller {
    on: bool,
    host: Host,
    port: Port,
    told: State,
}

static mut CONTROLLER: Controller = Controller {
    on: false,
    host: Host::new(),
    port: Port {
        buffer: [0; PACKET],
        got: 0,
        ended: None,
    },
    told: State::Nothing,
};

fn controller() -> &'static mut Controller {
    // There is one thread, no interrupt comes here, and no caller keeps it.
    unsafe { &mut *addr_of_mut!(CONTROLLER) }
}

/// Call often. Powers the port while `wanted`, gives each byte of MIDI to `heard`, and
/// returns what is plugged in when that has changed.
pub fn run(wanted: bool, time: &mut Millis, now: u32, heard: &mut impl FnMut(u8)) -> Option<State> {
    let controller = controller();
    if wanted != controller.on {
        controller.on = wanted;
        controller.host = Host::new();
        if wanted {
            power_on(time);
        } else {
            power_off();
        }
    }
    if controller.on {
        controller.host.step(now, &mut controller.port, heard);
    }
    let state = controller.host.state();
    let changed = state != controller.told;
    controller.told = state;
    changed.then_some(state)
}

/// Is there room for a message of MIDI?
pub fn takes(bytes: usize) -> bool {
    controller().host.takes(bytes)
}

/// Send a byte of MIDI to what is plugged in.
pub fn send(byte: u8) {
    controller().host.send(byte);
}

pub fn state() -> State {
    controller().host.state()
}

/// Switch the 5 V and the port off.
pub fn power_off() {
    if read(RCC_AHB1ENR) & CLOCK == 0 {
        return;
    }
    write(GPIOB + 0x18, 1 << (POWER_PIN + 16));
    modify(RCC_AHB1RSTR, 0, CLOCK);
    modify(RCC_AHB1RSTR, CLOCK, 0);
    modify(RCC_AHB1ENR, CLOCK, 0);
    controller().on = false;
}

fn power_on(time: &mut Millis) {
    modify(RCC_AHB4ENR, 0, 0b11); // GPIO A and B
    read(RCC_AHB4ENR);
    // The 5 V, off until the port listens.
    let two = POWER_PIN * 2;
    write(GPIOB + 0x18, 1 << (POWER_PIN + 16));
    modify(GPIOB + 0x04, 1 << POWER_PIN, 0);
    modify(GPIOB + 0x0C, 0b11 << two, 0);
    modify(GPIOB, 0b11 << two, 0b01 << two);
    for pin in [11, 12] {
        let two = pin * 2;
        modify(GPIOA + 0x08, 0, 0b11 << two);
        modify(GPIOA + 0x0C, 0b11 << two, 0);
        modify(GPIOA + 0x24, 0xF << ((pin - 8) * 4), 10 << ((pin - 8) * 4));
        modify(GPIOA, 0b11 << two, 0b10 << two);
    }
    modify(RCC_D2CCIP2R, 0b11 << 20, 0b10 << 20); // 48 MHz from PLL3 (screen.rs)
    modify(RCC_AHB1ENR, 0, CLOCK);
    read(RCC_AHB1ENR);
    modify(RCC_AHB1RSTR, 0, CLOCK);
    modify(RCC_AHB1RSTR, CLOCK, 0);
    modify(GUSBCFG, 0, 1 << 6); // its own transceiver
    time.wait_for(GRSTCTL, 1 << 31, 1 << 31);
    modify(GRSTCTL, 0, 1);
    time.wait_for(GRSTCTL, 1, 0);
    write(GCCFG, 1 << 16); // transceiver on
    modify(GUSBCFG, 1 << 30, 1 << 29); // host
    time.pause(50);
    write(PCGCCTL, 0);
    write(HCFG, 0b101); // full and low speed only, 48 MHz
    write(HFIR, 48_000); // a frame is 1 ms
    write(GRXFSIZ, 128);
    write(HNPTXFSIZ, 64 << 16 | 128);
    write(HPTXFSIZ, 64 << 16 | 192);
    write(GRSTCTL, 0x10 << 6 | 1 << 5 | 1 << 4); // empty all queues
    time.wait_for(GRSTCTL, 0b11 << 4, 0);
    modify(HPRT, PORT_FLAGS, PORT_POWER);
    write(GPIOB + 0x18, 1 << POWER_PIN);
}
