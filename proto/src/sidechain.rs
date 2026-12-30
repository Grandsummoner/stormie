//! What a compressor listens to instead of its own sound (#72): a track, or one pad of a
//! track, as loud as its voices are before the inserts.

use crate::effects::{self, CHAINS};
use crate::project::{Project, PADS, TRACKS};

/// Every place that can hold a compressor: two for each chain of inserts.
pub const SLOTS: usize = CHAINS * 2;
/// The compressor looks at this many moments at a time, and a key is kept the same way.
pub const LOOK: usize = 8;
/// Pieces of [`LOOK`] moments in a block of the engine.
pub const PIECES: usize = 4;
/// Values that a track takes up in a key: all of it, and each pad.
const PARTS: u8 = PADS as u8 + 1;

/// The number that stands for listening to a track, or to one of its pads. 0 is no key.
pub const fn code(track: usize, pad: Option<usize>) -> u8 {
    let part = match pad {
        Some(pad) => 1 + (pad % PADS) as u8,
        None => 0,
    };
    1 + (track % TRACKS) as u8 * PARTS + part
}

/// The track and the pad that a key stands for.
pub const fn heard(key: u8) -> Option<(usize, Option<usize>)> {
    if key == 0 {
        return None;
    }
    let (track, part) = ((key - 1) / PARTS, (key - 1) % PARTS);
    if track as usize >= TRACKS {
        return None;
    }
    let pad = if part == 0 {
        None
    } else {
        Some(part as usize - 1)
    };
    Some((track as usize, pad))
}

/// How loud each compressor's key is in the block being made.
#[derive(Debug, Clone, Copy)]
pub struct Keys {
    wanted: [u8; SLOTS],
    peaks: [[f32; PIECES]; SLOTS],
}

impl Keys {
    pub const NONE: Self = Self {
        wanted: [0; SLOTS],
        peaks: [[0.0; PIECES]; SLOTS],
    };

    /// Start a block: see which compressors listen to something.
    pub fn start(&mut self, project: &Project) {
        let inserts = project.inserts.iter().flatten();
        for ((wanted, peaks), insert) in self.wanted.iter_mut().zip(&mut self.peaks).zip(inserts) {
            let listens = insert.on && insert.kind == effects::COMPRESSOR;
            *wanted = if listens { insert.key } else { 0 };
            *peaks = [0.0; PIECES];
        }
    }

    #[inline]
    fn is(key: u8, track: usize, pad: usize) -> bool {
        heard(key).is_some_and(|(of, part)| of == track && part.is_none_or(|part| part == pad))
    }

    /// Does any compressor listen to this pad?
    pub fn hears(&self, track: usize, pad: usize) -> bool {
        self.wanted.iter().any(|key| Self::is(*key, track, pad))
    }

    /// Take in what a voice of this pad adds, from moment `from` of the block on.
    pub fn hear(&mut self, track: usize, pad: usize, from: usize, sound: &[[f32; 2]]) {
        for (key, peaks) in self.wanted.iter().zip(&mut self.peaks) {
            if !Self::is(*key, track, pad) {
                continue;
            }
            for (at, moment) in (from..).zip(sound) {
                let loudest = libm::fabsf(moment[0]).max(libm::fabsf(moment[1]));
                let peak = &mut peaks[(at / LOOK).min(PIECES - 1)];
                *peak = peak.max(loudest);
            }
        }
    }

    /// The key of the compressor in this slot, if it has one.
    pub fn of(&self, slot: usize) -> Option<&[f32; PIECES]> {
        (*self.wanted.get(slot)? != 0).then(|| &self.peaks[slot])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_stands_for_one_thing() {
        assert_eq!(heard(0), None);
        for track in 0..TRACKS {
            assert_eq!(heard(code(track, None)), Some((track, None)));
            for pad in 0..PADS {
                assert_eq!(heard(code(track, Some(pad))), Some((track, Some(pad))));
            }
        }
        assert_eq!(heard(u8::MAX), None);
    }
}
