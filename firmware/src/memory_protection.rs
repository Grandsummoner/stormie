//! Memory protection. If a bug tries one of these, we fault and restart:
//! writing to flash, to the flash controller, to the power controller or to the
//! fast memory for code, or
//! touching external memory that we haven't set up.

use crate::mmio::write;

const MPU_CTRL: u32 = 0xE000_ED94;
const MPU_RNR: u32 = 0xE000_ED98;
const MPU_RBAR: u32 = 0xE000_ED9C;
const MPU_RASR: u32 = 0xE000_EDA0;

const NO_EXECUTE: u32 = 1 << 28;
const NO_ACCESS: u32 = 0b000 << 24;
const READ_ONLY: u32 = 0b101 << 24;
const READ_WRITE: u32 = 0b001 << 24;
const NORMAL: u32 = 1 << 17; // cacheable, write-through
const DEVICE: u32 = 1 << 16;
const NORMAL_NOT_CACHED: u32 = 1 << 19;

const fn size(log2: u32) -> u32 {
    (log2 - 1) << 1
}

/// The second core's memory and what the two share: never cached, or one core would see
/// old bytes of the other.
const SHARED_REGION: u32 = 9;
const POWER_REGION: u32 = 2;
const SDRAM_REGION: u32 = 5;
/// The next three only while the data cache is on. A later one wins over an earlier one.
const CACHED_REGION: u32 = 6;
const UNCACHED_CARD_REGION: u32 = 7;
const UNCACHED_RAM_REGION: u32 = 8;
/// The project and the bank, which the mixing reads all the time and only the processors
/// write. Also only while the data cache is on.
const PROJECT_REGION: u32 = 10;
/// The RAM of the third power domain, where crash.rs keeps its few words.
const CRASH_REGION: u32 = 11;
/// The fast memory for code at address 0: nothing writes it while a build runs.
const FAST_CODE_REGION: u32 = 12;
/// Of the eight equal parts of a region, leave out the first.
const NOT_THE_FIRST_EIGHTH: u32 = 1 << 8;
const POWER_SETTINGS: u32 = DEVICE | NO_EXECUTE | size(10) | 1;

/// Only for power.rs, around each of its register writes.
pub fn allow_power_controller(allow: bool) {
    let access = if allow { READ_WRITE } else { READ_ONLY };
    cortex_m::asm::dsb();
    write(MPU_RNR, POWER_REGION);
    write(MPU_RASR, POWER_SETTINGS | access);
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

/// Only for sdram.rs, once the memory runs.
pub fn allow_sdram() {
    cortex_m::asm::dsb();
    write(MPU_RNR, SDRAM_REGION);
    write(
        MPU_RASR,
        NORMAL_NOT_CACHED | NO_EXECUTE | READ_WRITE | size(27) | 1,
    );
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

/// Only for cache.rs, which says what may be cached. Cached are C4400000 to C44FFFFF and
/// C4800000 to C7FFFFFF. Not cached are the 64 KB where the card's streamed pieces arrive (see stream.rs), and the
/// 64 KB of RAM with the stack and all data, which is cached by default.
pub fn allow_data_cache(allow: bool) {
    let regions = [
        (
            CACHED_REGION,
            0xC400_0000,
            NORMAL | NO_EXECUTE | READ_WRITE | NOT_THE_FIRST_EIGHTH | size(26) | 1,
        ),
        (
            UNCACHED_CARD_REGION,
            0xC4A0_0000,
            NORMAL_NOT_CACHED | NO_EXECUTE | READ_WRITE | size(16) | 1,
        ),
        (
            UNCACHED_RAM_REGION,
            0x2400_0000,
            NORMAL_NOT_CACHED | READ_WRITE | size(16) | 1,
        ),
        (
            PROJECT_REGION,
            0xC440_0000,
            NORMAL | NO_EXECUTE | READ_WRITE | size(20) | 1,
        ),
    ];
    cortex_m::asm::dsb();
    for (region, base, attributes) in regions {
        write(MPU_RNR, region);
        write(MPU_RASR, 0);
        write(MPU_RBAR, base);
        write(MPU_RASR, if allow { attributes } else { 0 });
    }
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

/// Only for load.rs, right before another build takes over.
pub fn off() {
    cortex_m::asm::dsb();
    write(MPU_CTRL, 0);
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

pub fn init() {
    let regions = [
        (0x0800_0000, READ_ONLY | NORMAL | size(21)), // flash, 2 MB
        (0x5200_2000, READ_ONLY | DEVICE | NO_EXECUTE | size(12)), // flash controller
        (0x5802_4800, READ_ONLY | DEVICE | NO_EXECUTE | size(10)), // power controller
        (0x6000_0000, NO_ACCESS | DEVICE | NO_EXECUTE | size(29)), // external memory
        (0x8000_0000, NO_ACCESS | DEVICE | NO_EXECUTE | size(29)), // external memory
        (0xC000_0000, NO_ACCESS | DEVICE | NO_EXECUTE | size(27)), // SDRAM, see allow_sdram
    ];
    write(MPU_CTRL, 0);
    for n in 0..16 {
        write(MPU_RNR, n);
        let (base, attributes) = regions.get(n as usize).copied().unwrap_or((0, 0));
        write(MPU_RASR, 0);
        write(MPU_RBAR, base);
        if attributes != 0 {
            write(MPU_RASR, attributes | 1);
        }
    }
    write(MPU_RNR, SHARED_REGION);
    write(MPU_RBAR, 0x3000_0000);
    write(
        MPU_RASR,
        NORMAL_NOT_CACHED | NO_EXECUTE | READ_WRITE | size(19) | 1,
    );
    write(MPU_RNR, CRASH_REGION);
    write(MPU_RBAR, 0x3800_0000);
    write(
        MPU_RASR,
        NORMAL_NOT_CACHED | NO_EXECUTE | READ_WRITE | size(16) | 1,
    );
    write(MPU_RNR, FAST_CODE_REGION);
    write(MPU_RBAR, 0);
    write(MPU_RASR, READ_ONLY | NORMAL | size(16) | 1);
    cortex_m::asm::dsb();
    write(MPU_CTRL, 0b101); // on, everything else keeps the default map
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}
