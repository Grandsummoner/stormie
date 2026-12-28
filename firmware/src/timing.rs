//! The longest each part of the main loop has taken, to find what keeps it from the sound.
//! For issue #27. Times of 35 ms and more come out too short.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::mmio::*;

const SYST_CVR: u32 = 0xE000_E018;
/// Core clocks in a microsecond at full speed.
const PER_US: u32 = 479;

#[derive(Clone, Copy)]
pub enum Part {
    /// From one visit to the sound to the next.
    Turn,
    Controls,
    CardStart,
    CardEnd,
    Copy,
    /// One strip of the screen: drawing it, then putting it in the picture.
    Draw,
    Show,
}

const PARTS: usize = 7;

static WORST: [AtomicU32; PARTS] = [const { AtomicU32::new(0) }; PARTS];
static VISITED: AtomicU32 = AtomicU32::new(0);

/// The clock, which counts down.
pub fn now() -> u32 {
    read(SYST_CVR)
}

/// Note how long `part` took, from `before` until now.
pub fn took(part: Part, before: u32) {
    note(part, before, now());
}

fn note(part: Part, before: u32, after: u32) {
    let clocks = before.wrapping_sub(after) & 0x00FF_FFFF;
    WORST[part as usize].fetch_max(clocks, Ordering::Relaxed);
}

/// Call at each visit to the sound.
pub fn turn() {
    let visit = now();
    note(Part::Turn, VISITED.swap(visit, Ordering::Relaxed), visit);
}

pub fn forget() {
    for worst in &WORST {
        worst.store(0, Ordering::Relaxed);
    }
    VISITED.store(now(), Ordering::Relaxed);
}

/// In microseconds, in the order of [`Part`].
pub fn worst() -> [u32; PARTS] {
    core::array::from_fn(|part| WORST[part].load(Ordering::Relaxed) / PER_US)
}
