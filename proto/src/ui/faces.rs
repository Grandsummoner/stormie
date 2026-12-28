//! Where the fonts are. They are a quarter of the program and hardly ever change, so a
//! build that is loaded over USB (feature `parked-fonts`) doesn't carry them: it reads
//! those of the build that is in flash, which has them at a fixed place (firmware/link.x).
//! It only takes them if their mark and sum are those of its own, and without them it
//! shows no text.

include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

pub const COUNT: usize = LENGTHS.len();
/// The mark and the sum.
const HEADER: usize = 8;

#[cfg(not(feature = "parked-fonts"))]
#[cfg_attr(target_os = "none", link_section = ".fonts")]
#[used]
static BLOCK: [u8; SIZE] = *include_bytes!(concat!(env!("OUT_DIR"), "/fonts.bin"));

#[cfg(not(feature = "parked-fonts"))]
fn block() -> &'static [u8] {
    &BLOCK
}

#[cfg(feature = "parked-fonts")]
fn block() -> &'static [u8] {
    /// Where the flashed build has them.
    const AT: usize = 0x0804_0400;
    // Safe: flash, which is always there to be read and never changes while we run.
    unsafe { core::slice::from_raw_parts(AT as *const u8, SIZE) }
}

/// False if the flashed build's fonts aren't the ones this build was made with.
pub fn there() -> bool {
    let block = block();
    block[..4] == *b"SHKF" && block[4..HEADER] == SUM.to_le_bytes()
}

/// How long the font of this number is.
pub const fn length(number: usize) -> usize {
    LENGTHS[number]
}

pub fn font(number: usize) -> Option<&'static [u8]> {
    if !there() {
        return None;
    }
    let start = HEADER + LENGTHS[..number].iter().sum::<usize>();
    block().get(start..start + LENGTHS[number])
}
