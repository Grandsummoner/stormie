//! Our only interrupt, a timer's, every 125 us: for what can't wait until the main loop
//! comes round. It hands the USB audio its packets, empties the MIDI inputs and moves the bytes
//! to and from the second chip.

use crate::mmio::*;
use crate::{controls, midi, usb_audio};

const TIM6: u32 = 0x4000_1000;
const TIMER_CLOCK: u32 = 1 << 4;
/// Its interrupt, number 54.
const NVIC_ENABLE_1: u32 = 0xE000_E104;
const INTERRUPT: u32 = 1 << (54 - 32);
const NVIC_DISABLE: u32 = 0xE000_E180;
const NVIC_FORGET: u32 = 0xE000_E280;
const ICSR: u32 = 0xE000_ED04;
/// 125 us at the timer's 240 MHz.
const TICK: u32 = 30_000;

/// Start the timer and let its interrupt in. Once, at full speed, before serving USB.
pub fn start() {
    modify(RCC_APB1LENR, 0, TIMER_CLOCK);
    read(RCC_APB1LENR);
    write(TIM6 + 0x2C, TICK - 1); // ARR
    write(TIM6 + 0x0C, 1); // interrupt when it wraps
    write(TIM6, 1);
    // Whoever ran before us may have left some on, and theirs would end up in `fault`.
    for word in 0..8 {
        write(NVIC_DISABLE + word * 4, u32::MAX);
        write(NVIC_FORGET + word * 4, u32::MAX);
    }
    write(ICSR, 1 << 27 | 1 << 25); // no PendSV or SysTick waiting
    write(NVIC_ENABLE_1, INTERRUPT);
    // Safe: the only interrupt that can arrive now is the one above.
    unsafe { cortex_m::interrupt::enable() };
}

/// No more interrupts, before another build takes over.
pub fn stop() {
    cortex_m::interrupt::disable();
}

#[no_mangle]
extern "C" fn timer_tick() {
    write(TIM6 + 0x10, 0); // seen
    midi::tick();
    controls::tick();
    usb_audio::tick();
}
