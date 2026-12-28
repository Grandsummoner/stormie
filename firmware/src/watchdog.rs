//! The watchdog restarts the bento if our main loop stops for 4 seconds.
//! start.rs already started it.

use crate::mmio::{read, write};

const IWDG1_KR: u32 = 0x5800_4800;
const IWDG1_PR: u32 = 0x5800_4804;
const IWDG1_RLR: u32 = 0x5800_4808;
const IWDG1_SR: u32 = 0x5800_480C;

pub fn init() {
    write(IWDG1_KR, 0x5555);
    write(IWDG1_PR, 4); // 32 kHz / 64 = 500 Hz
    write(IWDG1_RLR, 2000 - 1);
    while read(IWDG1_SR) & 0b111 != 0 {}
    feed();
}

/// Call this from the main loop only, so it proves the main loop is alive.
pub fn feed() {
    write(IWDG1_KR, 0xAAAA);
}
