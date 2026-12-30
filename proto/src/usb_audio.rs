//! What the bento sends to a computer as its sound card (#76): the sums, without the USB.
//!
//! The eight outputs as the audio chip gets them, 48 kHz, 24 bit, read from the same ring
//! just ahead of where the chip is in it. So the bento's clock leads, and the computer takes
//! as many moments as arrive.

use crate::beeps::{Frame, OUTPUTS};

/// How far ahead of the audio chip is read: 1 ms.
const AHEAD: usize = 48;
/// The moments of a packet every half millisecond, and the most that one takes.
const USUAL: usize = 24;
pub const MOST: usize = 28;
/// Words of one moment: eight samples of 24 bits.
pub const MOMENT_WORDS: usize = OUTPUTS * 3 / 4;
/// The longest packet.
pub const PACKET_BYTES: u16 = (MOST * MOMENT_WORDS * 4) as u16;

/// What is sent next from a ring of `ring` moments, when `sent` is the first not sent yet
/// and the audio chip is at `at`: the first moment, and how many. It starts anew if it has
/// lost touch with the chip.
pub fn next(sent: usize, at: usize, ring: usize) -> (usize, usize) {
    let target = (at + AHEAD) % ring;
    let waiting = (target + ring - sent) % ring;
    if waiting <= 2 * USUAL {
        (sent, waiting.min(MOST))
    } else if waiting >= ring - AHEAD {
        // The chip hasn't got there yet: we are ahead.
        (sent, 0)
    } else {
        ((target + ring - USUAL) % ring, USUAL)
    }
}

/// What turns a sample on its way to the audio chip into one at full level, in 256ths, when
/// the chip gets `loudness` percent of what it can do. The computer has its own volume.
pub fn gain(loudness: u32) -> u32 {
    if loudness == 0 {
        256
    } else {
        256 * 100 / loudness.min(100)
    }
}

/// A moment as the computer gets it: the upper 24 bits of each sample, one after the other.
pub fn pack(moment: &Frame, gain: u32) -> [u32; MOMENT_WORDS] {
    let full = |sample: i32| {
        let turned = (i64::from(sample) * i64::from(gain)) >> 8;
        (turned.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as u32) >> 8
    };
    let mut words = [0; MOMENT_WORDS];
    for (four, three) in moment.as_chunks::<4>().0.iter().zip(words.chunks_mut(3)) {
        let [first, second, third, fourth] = four.map(full);
        three.copy_from_slice(&[
            first | second << 24,
            second >> 8 | third << 16,
            third >> 16 | fourth << 8,
        ]);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_packed_three_bytes_each() {
        let moment: Frame = core::array::from_fn(|n| {
            let byte = n as i32 * 0x10;
            (byte + 1) << 8 | (byte + 2) << 16 | (byte + 3) << 24
        });
        let bytes: Vec<u8> = pack(&moment, 256)
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect();
        let wanted: Vec<u8> = (0..8u8)
            .flat_map(|n| [n * 0x10 + 1, n * 0x10 + 2, n * 0x10 + 3])
            .collect();
        assert_eq!(bytes, wanted);
    }

    #[test]
    fn the_headphones_limit_is_taken_out() {
        assert_eq!(gain(10), 2560);
        let mut moment = [0; OUTPUTS];
        (moment[0], moment[1]) = (i32::MAX / 20, -i32::MAX);
        let [first, ..] = pack(&moment, gain(10));
        assert!((first & 0x00FF_FFFF).abs_diff(0x003F_FFFF) < 16);
        // Too loud stays at the edge instead of wrapping round.
        assert_eq!(first >> 24, 0);
    }

    #[test]
    fn it_follows_the_chip_round_the_ring() {
        let ring = 512;
        let (mut sent, mut at, mut total) = (300, 100, 0);
        // The first time it is out of step, and starts anew.
        assert_eq!(next(sent, at, ring), (124, USUAL));
        sent = 124 + USUAL;
        for _ in 0..1000 {
            at = (at + USUAL) % ring;
            let (from, count) = next(sent, at, ring);
            assert_eq!(from, sent);
            sent = (from + count) % ring;
            total += count;
        }
        assert_eq!(total, 1000 * USUAL);
        // A chip that stands still gets nothing more.
        assert_eq!(next(sent, at, ring).1, 0);
    }
}
