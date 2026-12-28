//! The data cache, for the samples, their rings, the project and the bank only. Every access to the big memory is
//! slow without it (issue #27).
//!
//! What the card, the sound or the screen move by themselves must never be cached, or the
//! processor would see old bytes, or they would. That is the internal RAM, which single
//! blocks of the card are read into, and the big memory below the rings. Writes go straight
//! through, so turning it off again loses nothing.

use crate::memory_protection;
use crate::mmio::*;

const SCB_CCR: u32 = 0xE000_ED14;
const DATA_CACHE: u32 = 1 << 16;
const CSSELR: u32 = 0xE000_ED84;
const CCSIDR: u32 = 0xE000_ED80;
/// Forget one line, without writing it back.
const DCISW: u32 = 0xE000_EF60;

pub fn data_on() {
    if read(SCB_CCR) & DATA_CACHE != 0 {
        return;
    }
    memory_protection::allow_data_cache(true);
    invalidate();
    modify(SCB_CCR, 0, DATA_CACHE);
    barrier();
}

pub fn data_off() {
    if read(SCB_CCR) & DATA_CACHE == 0 {
        return;
    }
    modify(SCB_CCR, DATA_CACHE, 0);
    barrier();
    invalidate();
    memory_protection::allow_data_cache(false);
}

/// Forget all of it. After a reset it holds anything.
fn invalidate() {
    write(CSSELR, 0); // the data cache
    cortex_m::asm::dsb();
    let size = read(CCSIDR);
    let sets = (size >> 13 & 0x7FFF) + 1;
    let ways = (size >> 3 & 0x3FF) + 1;
    for set in 0..sets {
        for way in 0..ways {
            write(DCISW, set << 5 | way << 30);
        }
    }
    barrier();
}

fn barrier() {
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}
