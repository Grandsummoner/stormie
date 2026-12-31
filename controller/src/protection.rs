//! What this program must never touch, enforced by the chip, and the caches.

use crate::chip::write;

const MPU_CTRL: u32 = 0xE000_ED94;
const MPU_RNR: u32 = 0xE000_ED98;
const MPU_RBAR: u32 = 0xE000_ED9C;
const MPU_RASR: u32 = 0xE000_EDA0;

const fn size(bytes: u32) -> u32 {
    (bytes.trailing_zeros() - 1) << 1 | 1
}
const NOTHING: u32 = 1 << 28;
const MEGABYTE: u32 = 1 << 20;

/// Later ones win. The rest is as the processor has it.
const REGIONS: [(u32, u32); 8] = [
    // Nothing is there, and the processor must not read ahead into it.
    (0x6000_0000, NOTHING | size(512 * MEGABYTE)),
    (0x8000_0000, NOTHING | size(512 * MEGABYTE)),
    // This program, in the QSPI chip: read only, cached.
    (0x9000_0000, 0x060B_0000 | size(8 * MEGABYTE)),
    // What the sound streams use: not cached, or the processor and they wouldn't agree.
    (0x3000_0000, 0x1308_0000 | size(128 * 1024)),
    // The record of restarts: written through at once, or a restart would lose it.
    (0x3800_0000, 0x1308_0000 | size(64 * 1024)),
    // The bootloader, and what could write it.
    (0x0800_0000, NOTHING | size(2 * MEGABYTE)),
    (0x5200_2000, NOTHING | size(4096)),
    // What sends commands to the QSPI chip. The bootloader needs that chip as it is.
    (0x5200_5000, NOTHING | size(4096)),
];

pub fn start(core: &mut cortex_m::Peripherals) {
    write(MPU_CTRL, 0);
    for number in 0..16 {
        let (base, rules) = *REGIONS.get(number).unwrap_or(&(0, 0));
        write(MPU_RNR, number as u32);
        write(MPU_RBAR, base);
        write(MPU_RASR, rules);
    }
    write(MPU_CTRL, 0b101); // on, and the default map for the rest
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
    core.SCB.enable_icache();
    core.SCB.enable_dcache(&mut core.CPUID);
}
