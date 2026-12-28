//! What our own bento2.bin does with the readings of the pads and knobs, and how it makes the
//! pattern for the lights. The program around it, which talks to the hardware, is in
//! `controller/`. The messages to the main chip are in controls.rs.
//!
//! It gives the same numbers as stock 1.7.7 for the same readings, so that everything that was
//! set by feel on the main chip stays right. `tests/controller.py` compares the two.

/// A switch leads eight sources to each of four inputs of the converter.
pub const PLACES: usize = 8;
/// The inputs, as the converter numbers them: two for the knobs, then two for the pads.
pub const INPUTS: [u8; 4] = [3, 4, 5, 7];
/// The switch's three lines at each place: bit 0 is PE12, bit 1 PE11 and bit 2 PE10. Only one
/// changes at a time.
pub const SWITCH: [u8; PLACES] = [0b000, 0b001, 0b011, 0b010, 0b110, 0b111, 0b101, 0b100];

/// The 32 readings of one round: 16 of the knobs, then 16 of the pads.
pub type Round = [u16; 32];

/// Where a reading goes in a [`Round`].
pub fn slot(place: usize, input: usize) -> usize {
    (input / 2) * 16 + place * 2 + input % 2
}

/// The two readings of each knob, which rise and fall as it turns, a quarter turn apart.
const KNOB_SLOTS: [[u8; 2]; 8] = [
    [8, 10],
    [14, 12],
    [6, 4],
    [0, 2],
    [9, 11],
    [15, 13],
    [7, 5],
    [1, 3],
];
/// Each pad's reading, in the pads' half of the round.
const PAD_SLOTS: [u8; 16] = [11, 9, 13, 15, 5, 7, 3, 1, 10, 8, 12, 14, 4, 6, 2, 0];

const MIDDLE: i32 = 0x8000;
/// A reading that moved less than this didn't move.
const STILL: u16 = 16;
/// The knob's reading is the middle one of this many.
pub const ROUNDS: usize = 16;
const TURN: i64 = 36_000;

/// One knob, which turns without end.
#[derive(Debug, Clone, Copy, Default)]
struct Knob {
    /// Its two readings now.
    now: [u16; 2],
    /// It followed the first of them.
    first: bool,
    /// How far it has turned, in quarters of a hundredth of a degree.
    turned: i64,
}

/// The middle one, so that a single bad reading does nothing.
fn middle(mut readings: [u16; ROUNDS]) -> u16 {
    readings.sort_unstable();
    readings[ROUNDS / 2]
}

impl Knob {
    fn turn(&mut self, new: [u16; 2]) {
        let old = self.now;
        for (now, new) in self.now.iter_mut().zip(new) {
            if now.abs_diff(new) > STILL {
                *now = new;
            }
        }
        let [one, two] = self.now.map(i32::from);
        let [old_one, old_two] = old.map(i32::from);
        // The one nearer to its middle is on its slope, the other one may be turning back.
        let first = (one - MIDDLE).abs() < (two - MIDDLE).abs();
        let moved = if first {
            (one - old_one) * if two < MIDDLE { -1 } else { 1 }
        } else {
            (two - old_two) * if one < MIDDLE { 1 } else { -1 }
        };
        // No step from one to the other.
        if first == self.first {
            self.turned += i64::from(moved);
        }
        self.first = first;
    }

    /// As in the message: hundredths of a degree from -18000.
    fn angle(&self) -> i16 {
        let half = if self.turned < 0 { TURN / 2 } else { -TURN / 2 };
        (self.turned / 4 % TURN + half) as i16
    }
}

#[derive(Debug, Clone, Default)]
pub struct Knobs {
    knobs: [Knob; 8],
    /// The first readings say where they are, not that they moved.
    known: [bool; 8],
}

impl Knobs {
    /// Work out one knob from the last rounds.
    pub fn update(&mut self, number: usize, rounds: &[Round; ROUNDS]) {
        let new = KNOB_SLOTS[number].map(|slot| {
            middle(core::array::from_fn(|round| {
                rounds[round][usize::from(slot)]
            }))
        });
        if core::mem::replace(&mut self.known[number], true) {
            self.knobs[number].turn(new);
        } else {
            self.knobs[number].now = new;
        }
    }

    pub fn angles(&self) -> [i16; 8] {
        self.knobs.map(|knob| knob.angle())
    }
}

/// How hard a pad must be pushed if the main chip doesn't say.
const PRESS: i16 = 0x2000;
/// It counts as pushed for this many updates at least.
const SHORTEST: u32 = 16;
/// What a push on a pad adds to the ones that share a side with it, or only a corner.
const BESIDE: f32 = 0.33;
const CORNER: f32 = 0.2;
const FULL: f32 = 65_535.0;

#[derive(Debug, Clone, Default)]
pub struct Pads {
    /// When each was pushed, if it is.
    since: [Option<u32>; 16],
    /// The readings of this update, sorted by pad.
    readings: [f32; 16],
    updates: u32,
}

impl Pads {
    /// Begin an update with a new round.
    pub fn read(&mut self, round: &Round) {
        self.readings = PAD_SLOTS.map(|slot| f32::from(round[16 + usize::from(slot)]));
        self.updates = self.updates.wrapping_add(1);
    }

    /// How hard one pad is pushed, 0 to 65535. `press` is from the main chip's message.
    pub fn update(&mut self, pad: usize, press: i16) -> u16 {
        let press = if press < 1 { PRESS } else { press };
        let mut push = self.readings[pad];
        for (other, reading) in self.readings.iter().enumerate() {
            let across = pad / 8 != other / 8;
            push -= match (pad % 8).abs_diff(other % 8) {
                0 if across => BESIDE * reading,
                1 if across => CORNER * reading,
                1 => BESIDE * reading,
                _ => 0.0,
            };
        }
        let push = push.max(0.0);
        match self.since[pad] {
            None if push > f32::from(press) => self.since[pad] = Some(self.updates),
            None => return 0,
            Some(since) => {
                let long = self.updates.wrapping_sub(since) >= SHORTEST;
                if push < f32::from(press / 2) && long {
                    self.since[pad] = None;
                    return 0;
                }
            }
        }
        // Light pushes get more room.
        (push / FULL * (push / FULL) * FULL) as u16
    }
}

/// How many parts a light's time has: that many steps of brightness.
const STEPS: u8 = 16;
/// One pattern for each part of the time, for one half of the lights and then the other.
pub const PATTERNS: u8 = 2 * STEPS;
/// What goes out for each: a bit is a light of the half that is on, 0 is lit.
pub type Pattern = [u8; 5];
/// The bit of each button's light in the second byte. The halves differ.
const BUTTON_BITS: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 4, 7, 5, 6];

/// How long each light is lit, 0 to 16. The buttons' lights by their number, then red, green
/// and blue of each pad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lamps {
    pub buttons: [u8; 16],
    pub pads: [[u8; 3]; 16],
}

impl Lamps {
    pub const DARK: Self = Self {
        buttons: [0; 16],
        pads: [[0; 3]; 16],
    };

    pub fn pattern(&self, number: u8) -> Pattern {
        let (half, step) = (usize::from(number / STEPS), number % STEPS);
        // They start one after the other, so that the current stays even.
        let lit = |light: usize, long: u8| (step.wrapping_sub(light as u8) % STEPS) < long;
        let mut pattern = [0xFF; 5];
        pattern[0] = [0xBF, 0x7F][half];
        for light in half * 8..half * 8 + 8 {
            if lit(light, self.buttons[light]) {
                pattern[1] &= !(1 << BUTTON_BITS[light]);
            }
            for (color, &long) in self.pads[light].iter().enumerate() {
                if lit(light, long) {
                    // Blue, green and red of the first pad are the last bits to go out.
                    let bit = light % 8 * 3 + 2 - color;
                    pattern[4 - bit / 8] &= !(1 << (bit % 8));
                }
            }
        }
        pattern
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A knob's readings at an angle, in parts of a turn.
    fn readings(turn: f32) -> [u16; 2] {
        let wave = |turn: f32| {
            let part = turn.rem_euclid(1.0);
            ((1.0 - (part * 2.0 - 1.0).abs()) * FULL) as u16
        };
        [wave(turn), wave(turn - 0.25)]
    }

    fn rounds(knob: usize, turn: f32) -> [Round; ROUNDS] {
        let mut round = [0; 32];
        for (slot, reading) in KNOB_SLOTS[knob].into_iter().zip(readings(turn)) {
            round[usize::from(slot)] = reading;
        }
        [round; ROUNDS]
    }

    #[test]
    fn a_knob_turns_without_end_both_ways() {
        for knob in 0..8 {
            let mut knobs = Knobs::default();
            for step in 0..=3000 {
                knobs.update(knob, &rounds(knob, step as f32 / 1000.0));
            }
            let there = knobs.knobs[knob].turned;
            // Three turns of 131070, but for a step at each change of the reading.
            assert!((360_000..394_000).contains(&there.abs()), "{there}");
            for step in (0..=3000).rev() {
                knobs.update(knob, &rounds(knob, step as f32 / 1000.0));
            }
            assert!(knobs.knobs[knob].turned.abs() < 2_000);
            assert!((0..8).all(|other| other == knob || knobs.angles()[other] == -18_000));
        }
    }

    #[test]
    fn a_knob_that_rests_stays_where_it_is() {
        let mut knobs = Knobs::default();
        let mut rounds = rounds(3, 0.3);
        knobs.update(3, &rounds);
        assert_eq!(knobs.angles()[3], -18_000);
        rounds[5] = [40_000; 32]; // one bad round
        for round in &mut rounds {
            round.iter_mut().for_each(|reading| *reading += 9);
        }
        knobs.update(3, &rounds);
        assert_eq!(knobs.angles()[3], -18_000);
    }

    fn push(pads: &mut Pads, pushed: &[(usize, u16)], press: i16) -> [u16; 16] {
        let mut round = [0; 32];
        for &(pad, reading) in pushed {
            round[16 + usize::from(PAD_SLOTS[pad])] = reading;
        }
        pads.read(&round);
        core::array::from_fn(|pad| pads.update(pad, press))
    }

    #[test]
    fn each_pad_is_its_own_and_neighbours_dont_ring() {
        for pad in 0..16 {
            let mut pads = Pads::default();
            // What it adds to the others is taken away.
            let mut pushed = vec![(pad, 60_000), (pad ^ 8, 19_000)];
            if pad % 8 < 7 {
                pushed.extend([(pad + 1, 19_000), ((pad ^ 8) + 1, 11_000)]);
            }
            let heard = push(&mut pads, &pushed, 0);
            for (other, &value) in heard.iter().enumerate() {
                assert_eq!(value > 0, other == pad, "pad {other} when {pad} is pushed");
            }
        }
    }

    #[test]
    fn a_push_ends_below_half_and_not_at_once() {
        let mut pads = Pads::default();
        assert_eq!(push(&mut pads, &[(2, 8_000)], 0)[2], 0);
        assert_eq!(push(&mut pads, &[(2, 65_535)], 0)[2], 65_535);
        for _ in 0..15 {
            // It says how hard, even when that is nearly nothing.
            assert_eq!(push(&mut pads, &[(2, 2_000)], 0)[2], 61);
        }
        assert_eq!(push(&mut pads, &[(2, 5_000)], 0)[2], 381);
        assert_eq!(push(&mut pads, &[(2, 4_000)], 0)[2], 0);
        assert_eq!(push(&mut pads, &[(2, 5_000)], 0)[2], 0);
        // The main chip may ask for less.
        assert!(push(&mut pads, &[(2, 5_000)], 4_000)[2] > 0);
    }

    #[test]
    fn lights_are_lit_as_long_as_they_should() {
        let mut lamps = Lamps::DARK;
        for light in 0..16 {
            lamps.buttons[light] = light as u8 + 1;
            lamps.pads[light] = [light as u8, 16, 0];
        }
        let mut count = [[0; 8]; 2 * 5];
        for number in 0..PATTERNS {
            let half = usize::from(number / 16);
            for (byte, bits) in lamps.pattern(number).into_iter().enumerate() {
                for (bit, count) in count[half * 5 + byte].iter_mut().enumerate() {
                    *count += u8::from(bits >> bit & 1 == 0);
                }
            }
        }
        // Only the line of its own half is on.
        assert_eq!(count[0], [0, 0, 0, 0, 0, 0, 16, 0]);
        assert_eq!(count[5], [0, 0, 0, 0, 0, 0, 0, 16]);
        assert_eq!(count[1], [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(count[6], [9, 10, 11, 12, 13, 15, 16, 14]);
        // Blue, green, red, from the last byte's first bit on.
        assert_eq!(count[4], [0, 16, 0, 0, 16, 1, 0, 16]);
        assert_eq!(count[3], [2, 0, 16, 3, 0, 16, 4, 0]);
        assert_eq!(count[9], [0, 16, 8, 0, 16, 9, 0, 16]);
    }

    #[test]
    fn the_switch_changes_one_line_at_a_time() {
        for place in 0..PLACES {
            let next = SWITCH[(place + 1) % PLACES];
            assert_eq!((SWITCH[place] ^ next).count_ones(), 1);
        }
        let mut seen = [false; 32];
        for place in 0..PLACES {
            for input in 0..4 {
                assert!(!core::mem::replace(&mut seen[slot(place, input)], true));
            }
        }
    }
}
