//! A glitch of one note (#96): struck several times within its length, started further into
//! its sound, played backwards, or falling and rising in pitch.

/// How many different glitches the notes of one pattern can have.
pub const GLITCHES: usize = 15;
/// Repeats of a note that is cut off dead after a quarter of its length.
pub const CUT: u8 = 0;
/// The most times a note is struck.
pub const MOST_REPEATS: u8 = 16;
/// The furthest the pitch goes, in semitones.
pub const MOST_DROP: i8 = 24;
/// The furthest into its sound a note starts, in percent.
pub const MOST_START: u8 = 95;

/// Repeats that come at even times, closer and closer, or further apart.
pub const EVEN: u8 = 0;
pub const FASTER: u8 = 1;
pub const SLOWER: u8 = 2;
/// Repeats as loud as the note, or growing or falling away.
pub const SAME: u8 = 0;
pub const LOUDER: u8 = 1;
pub const SOFTER: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Glitch {
    /// Times it is struck, 1 is once, or [`CUT`].
    pub repeats: u8,
    pub spacing: u8,
    pub level: u8,
    /// How far into its sound it starts, in percent.
    pub start: u8,
    pub backwards: u8,
    /// Semitones the pitch has moved by when it ends.
    pub drop: i8,
}

impl Glitch {
    pub const NONE: Self = Self {
        repeats: 1,
        spacing: EVEN,
        level: SAME,
        start: 0,
        backwards: 0,
        drop: 0,
    };

    /// Whether it changes anything. Spacing and level say nothing about a note struck once.
    pub fn is_none(&self) -> bool {
        self.repeats == 1 && self.start == 0 && self.backwards == 0 && self.drop == 0
    }

    /// Kept within what the knobs can set.
    pub fn fitted(self) -> Self {
        Self {
            repeats: self.repeats.min(MOST_REPEATS),
            spacing: self.spacing.min(SLOWER),
            level: self.level.min(SOFTER),
            start: self.start.min(MOST_START),
            backwards: self.backwards.min(1),
            drop: self.drop.clamp(-MOST_DROP, MOST_DROP),
        }
    }

    /// When strike number `n` comes, counted from 0, in a note `length` ticks long.
    /// Number `repeats` is its end.
    pub fn time(&self, n: u8, length: u32) -> u32 {
        let of = u32::from(self.repeats.clamp(1, MOST_REPEATS));
        let n = u32::from(n).min(of);
        match self.spacing {
            FASTER => length - length * (of - n) * (of - n) / (of * of),
            SLOWER => length * n * n / (of * of),
            _ => length * n / of,
        }
    }

    /// How hard strike number `n` is, of a note this hard.
    pub fn velocity(&self, n: u8, velocity: u8) -> u8 {
        let of = u32::from(self.repeats.clamp(1, MOST_REPEATS));
        let n = u32::from(n).min(of - 1);
        let share = match self.level {
            LOUDER => n + 1,
            SOFTER => of - n,
            _ => of,
        };
        (u32::from(velocity) * share / of).max(1) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_come_evenly_or_closer_or_further_apart() {
        let times = |spacing| {
            let glitch = Glitch {
                repeats: 4,
                spacing,
                ..Glitch::NONE
            };
            [0, 1, 2, 3, 4].map(|n| glitch.time(n, 96))
        };
        assert_eq!(times(EVEN), [0, 24, 48, 72, 96]);
        assert_eq!(times(FASTER), [0, 42, 72, 90, 96]);
        assert_eq!(times(SLOWER), [0, 6, 24, 54, 96]);
    }

    #[test]
    fn repeats_grow_and_fall_away() {
        let hard = |level| {
            let glitch = Glitch {
                repeats: 4,
                level,
                ..Glitch::NONE
            };
            [0, 1, 2, 3].map(|n| glitch.velocity(n, 100))
        };
        assert_eq!(hard(SAME), [100; 4]);
        assert_eq!(hard(LOUDER), [25, 50, 75, 100]);
        assert_eq!(hard(SOFTER), [100, 75, 50, 25]);
    }
}
