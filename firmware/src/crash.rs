//! Keeping the reason of a crash over the restart, in the small RAM of the third power
//! domain (D3 SRAM), which a restart doesn't clear and nothing else of ours uses. Whether
//! the bootloader leaves it alone is only known once it was seen on a bento.

use shokado_proto::crash::{self, Why, Words, WORDS};

use crate::load;
use crate::mmio::{read, write};

/// start.rs writes a fault here too. The data cache never holds it, see memory_protection.rs,
/// so that what is written right before a restart gets there.
pub const RECORD: u32 = 0x3800_0000;

fn keep(words: &Words) {
    for (n, word) in words.iter().enumerate() {
        write(RECORD + n as u32 * 4, *word);
    }
    cortex_m::asm::dsb();
}

/// Behind the record: what is being opened while the groovebox starts, so that something
/// that hangs or crashes the bento isn't opened again right away. A mark and its opposite,
/// as the memory holds anything after power was off.
const OPENING: u32 = RECORD + 0x100;

pub fn opening(mark: u32) {
    write(OPENING, mark);
    write(OPENING + 4, !mark);
    cortex_m::asm::dsb();
}

pub fn opened() {
    write(OPENING, 0);
    write(OPENING + 4, 0);
    cortex_m::asm::dsb();
}

/// True if a restart came while this was being opened.
pub fn was_opening(mark: u32) -> bool {
    read(OPENING) == mark && read(OPENING + 4) == !mark
}

/// Behind that, the same way: stay on the ready screen, for loading builds over USB. It
/// lasts over restarts, until the bento is turned off or the groovebox started by hand.
const DEV_MODE: u32 = OPENING + 8;
const DEV_MARK: u32 = 0x5348_4B44;

pub fn set_dev_mode(on: bool) {
    let mark = if on { DEV_MARK } else { 0 };
    write(DEV_MODE, mark);
    write(DEV_MODE + 4, if on { !mark } else { 0 });
    cortex_m::asm::dsb();
}

pub fn dev_mode() -> bool {
    read(DEV_MODE) == DEV_MARK && read(DEV_MODE + 4) == !DEV_MARK
}

/// The most of the stack that is looked through.
const LOOKED: usize = 4096;

/// For the panic handler.
pub fn panicked() {
    extern "C" {
        static __vectors: u32;
        static __data_load: u32;
        static __stack_top: u32;
        static __itcm_start: u32;
        static __itcm_end: u32;
    }
    // Only their addresses are taken.
    let from = &raw const __vectors as u32;
    let to = &raw const __data_load as u32;
    let top = &raw const __stack_top as u32;
    let stack = cortex_m::register::msp::read();
    let words = (stack..top.max(stack)).step_by(4).take(LOOKED / 4);
    let build = load::running_build().unwrap_or(0);
    let fast = &raw const __itcm_start as u32..&raw const __itcm_end as u32;
    keep(&crash::panic(build, words.map(read), [from..to, fast]));
}

/// Another build takes over without a restart, which would have said so (start.rs).
pub fn leaving() {
    keep(&[0; WORDS]);
}

/// Once, at the start: what the last restart was about, if it shouldn't have happened.
/// It is told once. From here on the memory says that we are running.
pub fn last() -> Option<Why> {
    let words: Words = core::array::from_fn(|n| read(RECORD + n as u32 * 4));
    let mut running = [0; WORDS];
    running[0] = crash::ALIVE;
    keep(&running);
    crash::read(&words)
}
