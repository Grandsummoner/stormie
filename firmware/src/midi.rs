//! The MIDI inputs (#58): four serial ports at 31250 baud. Stock uses these pins for its
//! MIDI (`docs/bento/main-chip.md`). Which of them are wired to the bento's jacks isn't
//! known, so we listen on all four. We only listen: nothing is driven.

use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};

use crate::mmio::*;

pub const PORTS: usize = 4;
/// Port, pin and alternate function of what each serial port hears.
const INPUTS: [(u32, u32, u32, u32); PORTS] = [
    (0x4001_1400, GPIOC, 7, 7),  // USART6
    (0x4000_4400, GPIOD, 6, 7),  // USART2
    (0x4000_7800, GPIOB, 3, 11), // UART7
    (0x4001_1000, GPIOA, 10, 7), // USART1
];
/// GPIO A to D.
const PIN_CLOCKS: u32 = 0b1111;
const APB1_PORTS: u32 = 1 << 17 | 1 << 30; // USART2, UART7
const APB2_PORTS: u32 = 1 << 4 | 1 << 5; // USART1, USART6
/// The ports' clock at full speed, 119.808 MHz, over 31250.
const DIVIDER: u32 = 3834;
const BROKEN_BYTE: u32 = 1 << 1;
const A_BYTE: u32 = 1 << 5;

/// What arrived, with its port in the upper byte, until the main loop takes it. A full
/// ring loses what comes next.
const RING: usize = 256;
static BYTES: [AtomicU16; RING] = [const { AtomicU16::new(0) }; RING];
static ARRIVED: AtomicU32 = AtomicU32::new(0);
static TAKEN: AtomicU32 = AtomicU32::new(0);

pub fn start() {
    modify(RCC_AHB4ENR, 0, PIN_CLOCKS);
    modify(RCC_APB1LENR, 0, APB1_PORTS);
    modify(RCC_APB2ENR, 0, APB2_PORTS);
    read(RCC_APB2ENR);
    for (uart, port, pin, function) in INPUTS {
        let two = pin * 2;
        // Pulled up, as a wire at rest is high: an input with nothing on it stays quiet.
        modify(port + 0x0C, 0b11 << two, 0b01 << two);
        let (register, shift) = (port + 0x20 + pin / 8 * 4, pin % 8 * 4);
        modify(register, 0xF << shift, function << shift);
        modify(port, 0b11 << two, 0b10 << two);
        write(uart + 0x0C, DIVIDER);
        write(uart, 1 << 29); // its queue of 16 bytes on
        write(uart, 1 << 29 | 1 << 2 | 1); // and receiving
    }
}

/// From the timer's interrupt: move what has arrived into the ring.
pub fn tick() {
    for (number, (uart, ..)) in INPUTS.into_iter().enumerate() {
        loop {
            let state = read(uart + 0x1C);
            write(uart + 0x20, 0xF); // forget errors
            if state & A_BYTE == 0 {
                break;
            }
            let byte = read(uart + 0x24) as u8;
            if state & BROKEN_BYTE == 0 {
                put(number, byte);
            }
        }
    }
}

fn put(port: usize, byte: u8) {
    let arrived = ARRIVED.load(Ordering::Relaxed);
    if arrived.wrapping_sub(TAKEN.load(Ordering::Relaxed)) < RING as u32 {
        let entry = (port as u16) << 8 | u16::from(byte);
        BYTES[arrived as usize % RING].store(entry, Ordering::Relaxed);
        ARRIVED.store(arrived.wrapping_add(1), Ordering::Release);
    }
}

/// The next byte that arrived, and on which port.
pub fn take() -> Option<(usize, u8)> {
    let taken = TAKEN.load(Ordering::Relaxed);
    if taken == ARRIVED.load(Ordering::Acquire) {
        return None;
    }
    let entry = BYTES[taken as usize % RING].load(Ordering::Relaxed);
    TAKEN.store(taken.wrapping_add(1), Ordering::Relaxed);
    Some((usize::from(entry >> 8), entry as u8))
}
