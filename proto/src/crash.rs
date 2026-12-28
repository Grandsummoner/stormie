//! Why the bento restarted when it shouldn't have (issue #62). The build that crashes leaves
//! a few words in memory that the restart doesn't clear, and the next one reads them.

use core::fmt;
use core::ops::Range;

/// The most places in the code that a panic keeps.
pub const PLACES: usize = 6;
/// A panic: this, the build's checksum, the places, a CRC-32 of all that.
pub const WORDS: usize = 2 + PLACES + 1;
pub type Words = [u32; WORDS];

pub const PANIC: u32 = 0x5348_4B50;
/// A fault is written by hand in start.rs: this, the number of the exception, where it was,
/// and the three of them exclusive-ored.
pub const FAULT: u32 = 0x5348_4B46;
/// While a build runs. Every restart that is asked for takes it away (`restart` in start.rs),
/// so finding it means that something else restarted us, which is the watchdog after a hang.
pub const ALIVE: u32 = 0x5348_4B41;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The build's checksum, 0 for the flashed one, and addresses in its code that were on
    /// the stack, the newest first. 0 is none.
    Panic { build: u32, places: [u32; PLACES] },
    /// An exception number, and the instruction, 0 if not known.
    Fault { number: u32, at: u32 },
    /// It restarted without being asked to, with no crash: the watchdog after a hang.
    Hang,
}

/// What a panic leaves behind. `stack` is what is on it, from the top. Addresses in `code`
/// are kept: most of them say where to come back to, so they tell where the panic was. A
/// line of source would say it better, but keeping those takes 28 KB of every build.
pub fn panic(build: u32, stack: impl Iterator<Item = u32>, code: [Range<u32>; 2]) -> Words {
    let mut words = [0; WORDS];
    words[0] = PANIC;
    words[1] = build;
    // A place to come back to is odd, which says which instructions are there.
    let places = stack.filter(|word| word & 1 == 1 && code.iter().any(|part| part.contains(word)));
    for (to, place) in words[2..2 + PLACES].iter_mut().zip(places) {
        *to = place & !1;
    }
    words[WORDS - 1] = check(&words);
    words
}

fn check(words: &Words) -> u32 {
    let state = words[..WORDS - 1].iter().fold(!0, |state, word| {
        crate::crc32_more(state, &word.to_le_bytes())
    });
    !state
}

/// What the memory says at the start.
pub fn read(words: &Words) -> Option<Why> {
    let [magic, second, third, fourth, ..] = *words;
    if magic == FAULT && fourth == magic ^ second ^ third {
        return Some(Why::Fault {
            number: second,
            at: third,
        });
    }
    if magic == PANIC && words[WORDS - 1] == check(words) {
        let mut places = [0; PLACES];
        places.copy_from_slice(&words[2..2 + PLACES]);
        return Some(Why::Panic {
            build: second,
            places,
        });
    }
    (magic == ALIVE).then_some(Why::Hang)
}

impl fmt::Display for Why {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Panic { build, places } => {
                write!(to, "crashed")?;
                if *build != 0 {
                    write!(to, " in build {build:08x}")?;
                }
                write!(to, " at")?;
                for place in places.iter().filter(|place| **place != 0) {
                    write!(to, " {place:08x}")?;
                }
                Ok(())
            }
            Self::Fault { number, at } => write!(to, "crashed: fault {number} at {at:08x}"),
            Self::Hang => write!(to, "hung"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(words: &Words) -> Option<String> {
        read(words).map(|why| why.to_string())
    }

    #[test]
    fn a_panic_is_read_back() {
        // Data, an even address, and addresses outside the code are left out.
        let stack = [
            7,
            0x2401_0101,
            0x2401_0200,
            0x2400_0001,
            0x2401_0203,
            0x2401_0305,
        ];
        let words = panic(
            0x1234_ABCD,
            stack.into_iter(),
            [0x2401_0000..0x2402_0000, 0..0],
        );
        let want = "crashed in build 1234abcd at 24010100 24010202 24010304";
        assert_eq!(said(&words).as_deref(), Some(want));
        // From flash, and no more places than there is room for.
        let words = panic(
            0,
            core::iter::repeat(0x0804_0001),
            [0x0804_0000..0x0806_0000, 0..0],
        );
        let want = format!("crashed at{}", " 08040000".repeat(PLACES));
        assert_eq!(said(&words), Some(want));
    }

    #[test]
    fn a_fault_and_a_hang() {
        let mut words = [0; WORDS];
        words[..4].copy_from_slice(&[FAULT, 3, 0x2401_2345, FAULT ^ 3 ^ 0x2401_2345]);
        let want = "crashed: fault 3 at 24012345";
        assert_eq!(said(&words).as_deref(), Some(want));
        words[3] ^= 1;
        assert_eq!(said(&words), None, "damaged");
        words[0] = ALIVE;
        assert_eq!(said(&words).as_deref(), Some("hung"));
    }

    #[test]
    fn memory_that_says_nothing() {
        assert_eq!(read(&[0; WORDS]), None);
        assert_eq!(read(&[!0; WORDS]), None);
        let mut words = panic(1, core::iter::empty(), [0..1, 0..0]);
        words[1] = 2;
        assert_eq!(read(&words), None, "damaged");
    }
}
