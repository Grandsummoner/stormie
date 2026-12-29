//! The Fault knob (#97): how broken the machine is, per track. Some notes of the patterns
//! get an accident: they stutter, start from the wrong place, play backwards, fall in pitch,
//! play the wrong sound or are cut off dead.
//!
//! Which note gets which is worked out from the track, the time round the pattern and the
//! note, not drawn by chance: each time round is different, and what was heard can be worked
//! out again, to be kept in the pattern.

use crate::glitch::{Glitch, CUT, EVEN, FASTER, SOFTER};
use crate::project::{pads, Note, Pattern, Track, FIRST_PAD};

const fn glitch(repeats: u8, spacing: u8, level: u8, start: u8, backwards: u8, drop: i8) -> Glitch {
    Glitch {
        repeats,
        spacing,
        level,
        start,
        backwards,
        drop,
    }
}

/// The glitches that accidents are made of, few enough to be kept in a pattern.
const GLITCH: [Glitch; 8] = [
    glitch(2, EVEN, 0, 0, 0, 0),
    glitch(4, EVEN, 0, 0, 0, 0),
    glitch(8, FASTER, 0, 0, 0, 0),
    glitch(4, EVEN, SOFTER, 0, 0, 0),
    glitch(1, EVEN, 0, 30, 0, 0),
    glitch(1, EVEN, 0, 65, 0, 0),
    glitch(1, EVEN, 0, 0, 1, 0),
    glitch(1, EVEN, 0, 0, 0, -12),
];

/// What happens to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accident {
    /// The key it plays in place of its own.
    pub key: u8,
    pub glitch: Glitch,
}

fn mix(mut value: u32) -> u32 {
    value = (value ^ (value >> 16)).wrapping_mul(0x85EB_CA6B);
    value = (value ^ (value >> 13)).wrapping_mul(0xC2B2_AE35);
    value ^ (value >> 16)
}

/// The accident of this note, this time round, if it has one. `amount` is the knob's, in
/// percent. A note that has a glitch of its own keeps it.
pub fn of(track: &Track, number: usize, round: u32, note: &Note) -> Option<Accident> {
    if track.fault == 0 || note.glitch_number() != 0 {
        return None;
    }
    let place = u32::from(note.start) | u32::from(note.key) << 16 | (number as u32) << 24;
    let drawn = mix(mix(place).wrapping_add(round));
    if drawn % 100 >= u32::from(track.fault) {
        return None;
    }
    let more = mix(drawn);
    let plain = Accident {
        key: note.key,
        glitch: Glitch::NONE,
    };
    Some(match more % 11 {
        kind @ 0..=7 => Accident {
            glitch: GLITCH[kind as usize],
            ..plain
        },
        8 => Accident {
            glitch: Glitch {
                repeats: CUT,
                ..Glitch::NONE
            },
            ..plain
        },
        kind => Accident {
            key: wrong(track, note.key, more >> 8),
            // Sometimes it stutters as well.
            glitch: if kind == 9 { Glitch::NONE } else { GLITCH[0] },
        },
    })
}

/// Another pad's key on a track of pads, an octave up or down on one of keys.
fn wrong(track: &Track, key: u8, drawn: u32) -> u8 {
    let count = pads(track.kind);
    if count == 0 {
        let other = if drawn.is_multiple_of(2) {
            key.checked_add(12)
        } else {
            key.checked_sub(12)
        };
        return other.filter(|key| *key < 128).unwrap_or(key);
    }
    let others =
        || (0..count).filter(|&pad| track.slots[pad].sample != 0 && FIRST_PAD + pad as u8 != key);
    let found = others().nth(drawn as usize % others().count().max(1));
    found.map_or(key, |pad| FIRST_PAD + pad as u8)
}

/// Write the accidents of one time round into the pattern, as ordinary glitched notes and
/// other keys. Returns how many notes changed, and how many couldn't, as the pattern holds
/// only so many different glitches.
pub fn keep(track: &mut Track, number: usize, pattern: usize, round: u32) -> (u32, u32) {
    let (mut changed, mut left_out) = (0, 0);
    // Worked out for all first: a note that has changed would draw another accident.
    for place in 0..track.patterns[pattern].notes().len() {
        let note = track.patterns[pattern].notes()[place];
        let Some(accident) = of(track, number, round, &note) else {
            continue;
        };
        let pattern: &mut Pattern = &mut track.patterns[pattern];
        if !accident.glitch.is_none() && !pattern.set_glitch(place, accident.glitch) {
            left_out += 1;
            continue;
        }
        // Two notes of one key can't start together.
        let taken = |key| {
            let mut others = pattern.notes().iter();
            others.any(|other| (other.start, other.key) == (note.start, key))
        };
        let free = accident.key != note.key && !taken(accident.key);
        if free {
            pattern.notes[place].key = accident.key;
        }
        changed += u32::from(free || !accident.glitch.is_none());
    }
    (changed, left_out)
}

#[cfg(test)]
mod tests;
