//! The bootloader starts us by calling our reset vector, with its own clocks, caches and
//! peripherals still running. Undo all of that, so every start looks the same.
//!
//! The pins stay as they are: resetting them would switch the power pins off for a moment.

use crate::mmio::*;

const SYST_CSR: u32 = 0xE000_E010;

/// Reset register, and the peripherals in it to reset.
const RESETS: [(u32, u32); 6] = [
    // MDMA, DMA2D, JPEG, external memory, QSPI, SDMMC1
    (RCC_AHB3RSTR, 0x0001_5031),
    // DMA1, DMA2, ADC, Ethernet, both USB
    (RCC_AHB1RSTR, 0x0A00_8023),
    (RCC_APB3RSTR, 0xFFFF_FFFF),
    (RCC_APB1LRSTR, 0xFFFF_FFFF),
    (RCC_APB2RSTR, 0xFFFF_FFFF),
    (RCC_APB4RSTR, 0xFFFF_FFFF),
];

/// Right after the flash is locked, before anything else. Clocks are clock.rs's part.
pub fn clean_up() {
    write(SYST_CSR, 0);
    // There are no interrupts, and nothing else runs yet.
    let mut core = unsafe { cortex_m::Peripherals::steal() };
    // Cleaning a cache that was never on would write junk into memory.
    if cortex_m::peripheral::SCB::dcache_enabled() {
        core.SCB.disable_dcache(&mut core.CPUID);
    }
    core.SCB.disable_icache();
    for (register, bits) in RESETS {
        modify(register, 0, bits);
        modify(register, bits, 0);
        read(register);
    }
    // A reset leaves the clocks of the screen's parts on, and screen::stop goes by them.
    // It would then write to the display controller while clock::init has stopped the
    // pixel clock, and such a write never ends.
    modify(RCC_APB3ENR, 0b11 << 3, 0); // LTDC, DSI
    modify(RCC_APB2ENR, 1 << 1, 0); // TIM8, the backlight
}
