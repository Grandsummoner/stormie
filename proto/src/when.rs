//! Variation in a pattern (#71): which times round a note plays, and which way round the
//! pattern goes.

use crate::project::STEP;

/// A note's `when`: every time, or as often as its chance says.
pub const ALWAYS: u8 = 0;
/// Only while a fill plays, and only while none does.
pub const FILL: u8 = 12;
pub const NOT_FILL: u8 = 13;
/// "The first of every two times round" and so on, numbered from 1 in a note's `when`. A
/// project file has these numbers, so the list only grows at its end.
const ROUNDS: [(u8, u8); 11] = [
    (1, 2),
    (2, 2),
    (1, 3),
    (2, 3),
    (3, 3),
    (1, 4),
    (2, 4),
    (3, 4),
    (4, 4),
    (1, 8),
    (8, 8),
];
const LAST: u8 = NOT_FILL;

/// A pattern's `direction`.
pub const FORWARDS: u8 = 0;
pub const BACKWARDS: u8 = 1;
/// Forwards, then backwards, and so on.
pub const BOTH_WAYS: u8 = 2;

/// Does a note with this `when` play, this many times round, counted from 0?
pub fn plays(when: u8, round: u32, fill: bool) -> bool {
    match when {
        FILL => fill,
        NOT_FILL => !fill,
        _ => match usize::from(when).checked_sub(1).and_then(|n| ROUNDS.get(n)) {
            Some(&(which, of)) => round % u32::from(of) == u32::from(which) - 1,
            None => true,
        },
    }
}

/// The words for a `when` other than always.
pub fn words(when: u8) -> &'static str {
    const WORDS: [&str; LAST as usize] = [
        "1 of 2", "2 of 2", "1 of 3", "2 of 3", "3 of 3", "1 of 4", "2 of 4", "3 of 4", "4 of 4",
        "1 of 8", "8 of 8", "In fills", "No fills",
    ];
    WORDS[usize::from(when.clamp(1, LAST)) - 1]
}

/// The chance knob turned: below 100 % a note plays by chance, past it by `when`. Returns
/// the chance and the `when`.
pub fn turn(chance: u8, when: u8, steps: i32) -> (u8, u8) {
    let past = |place: i32| (100, place.clamp(0, i32::from(LAST)) as u8);
    if when != ALWAYS {
        past(i32::from(when).saturating_add(steps))
    } else if chance >= 100 && steps > 0 {
        past(steps)
    } else {
        let chance = i32::from(chance).saturating_add(steps.saturating_mul(5));
        (chance.clamp(0, 100) as u8, ALWAYS)
    }
}

/// How far the knob is, out of 100.
pub fn amount(when: u8) -> u8 {
    (u32::from(when.min(LAST)) * 100 / u32::from(LAST)) as u8
}

/// Is a pattern of this `direction` going backwards, this many times round?
pub fn backwards(direction: u8, round: u32) -> bool {
    direction == BACKWARDS || (direction == BOTH_WAYS && round % 2 == 1)
}

/// Where a tick of a pattern `length` long is when it goes backwards: the steps come in the
/// other order, each as far into its step as before, or before it. Twice is where it was.
#[inline]
pub fn mirrored(tick: u32, length: u32) -> u32 {
    (2 * length - STEP - tick % length) % length
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_play_their_times_round() {
        let played = |when| {
            (0..8)
                .filter(|round| plays(when, *round, false))
                .collect::<Vec<u32>>()
        };
        assert_eq!(played(ALWAYS), [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(played(2), [1, 3, 5, 7]);
        assert_eq!(played(11), [7]);
        assert_eq!(played(FILL), [0; 0]);
        assert!(plays(FILL, 0, true) && !plays(NOT_FILL, 0, true));
    }

    #[test]
    fn the_knob_goes_from_chance_to_times_round_and_back() {
        assert_eq!(turn(100, ALWAYS, -1), (95, ALWAYS));
        assert_eq!(turn(95, ALWAYS, 1), (100, ALWAYS));
        assert_eq!(turn(100, ALWAYS, 1), (100, 1));
        assert_eq!(turn(100, 1, 100), (100, NOT_FILL));
        assert_eq!(turn(100, 1, -1), (100, ALWAYS));
    }

    #[test]
    fn backwards_is_the_steps_the_other_way() {
        let length = 4 * STEP;
        for step in 0..4 {
            assert_eq!(mirrored(step * STEP, length), (3 - step) * STEP);
        }
        for tick in 0..length {
            assert_eq!(mirrored(mirrored(tick, length), length), tick);
        }
    }
}
