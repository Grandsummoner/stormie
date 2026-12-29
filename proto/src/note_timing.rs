//! Moving a pattern's notes onto the grid, or loosening them.

use crate::project::{Note, Pattern};

impl Pattern {
    /// Move every note this much of the way to the nearest line of the grid. 100 percent
    /// lands on it. A note that is closest to the pattern's end goes to its start, which is
    /// where it plays next.
    pub fn quantize(&mut self, grid: u32, percent: u8) {
        let ticks = self.ticks() as i32;
        let grid = grid.max(1) as i32;
        let percent = i32::from(percent.min(100));
        self.retime(|note| {
            let start = i32::from(note.start);
            let line = (start + grid / 2) / grid * grid;
            // The end may be less than a whole grid step after the last line.
            let line = line.min(ticks);
            let moved = start + (line - start) * percent / 100;
            note.start = (moved % ticks) as u16;
        });
    }

    /// Shift every note by up to `most_ticks` in time and `most_velocity` in velocity, at
    /// random. `random` is the state of the generator, and must not be 0.
    pub fn humanize(&mut self, most_ticks: u16, most_velocity: u8, random: &mut u32) {
        let ticks = self.ticks() as i32;
        self.retime(|note| {
            let mut by = |most: i32| {
                *random ^= *random << 13;
                *random ^= *random >> 17;
                *random ^= *random << 5;
                (*random % (2 * most as u32 + 1)) as i32 - most
            };
            let start = i32::from(note.start) + by(most_ticks.into());
            note.start = start.clamp(0, ticks - 1) as u16;
            let velocity = i32::from(note.velocity) + by(most_velocity.into());
            note.velocity = velocity.clamp(1, 127) as u8;
        });
    }

    /// Change the notes that the pattern plays. Those beyond its end stay as they are. Two
    /// of a key that now start together become one, the louder.
    fn retime(&mut self, mut change: impl FnMut(&mut Note)) {
        let ticks = self.ticks();
        let count = self.notes().len();
        let mut kept = 0;
        for n in 0..count {
            let mut note = self.notes[n];
            if u32::from(note.start) < ticks {
                change(&mut note);
                let room = ticks - u32::from(note.start);
                note.length = u32::from(note.length).min(room) as u16;
            }
            let twin = self.notes[..kept]
                .iter_mut()
                .find(|there| (there.start, there.key) == (note.start, note.key));
            match twin {
                Some(there) if there.velocity >= note.velocity => {}
                Some(there) => *there = note,
                None => {
                    self.notes[kept] = note;
                    kept += 1;
                }
            }
        }
        self.count = kept as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{boxed, STEP};

    fn note(start: u16, key: u8, velocity: u8) -> Note {
        Note {
            start,
            length: STEP as u16,
            key,
            velocity,
            chance: 100,
            extra: 0,
        }
    }

    fn starts(pattern: &Pattern) -> Vec<u16> {
        pattern.notes().iter().map(|note| note.start).collect()
    }

    #[test]
    fn notes_go_to_the_grid_by_as_much_as_asked() {
        let mut project = boxed();
        let pattern = &mut project.tracks[0].patterns[0];
        pattern.add(note(10, 36, 100));
        pattern.add(note(40, 38, 100));
        pattern.quantize(STEP, 50);
        assert_eq!(starts(pattern), [5, 44]);
        pattern.quantize(STEP, 100);
        assert_eq!(starts(pattern), [0, 48]);
    }

    #[test]
    fn a_note_near_the_end_goes_to_the_start() {
        let mut project = boxed();
        let pattern = &mut project.tracks[0].patterns[0];
        let end = pattern.ticks() as u16;
        pattern.add(note(end - 3, 36, 100));
        pattern.quantize(STEP, 100);
        assert_eq!(starts(pattern), [0]);
    }

    #[test]
    fn notes_that_meet_become_the_louder_one() {
        let mut project = boxed();
        let pattern = &mut project.tracks[0].patterns[0];
        pattern.add(note(0, 36, 60));
        pattern.add(note(5, 36, 90));
        pattern.add(note(5, 38, 70));
        pattern.quantize(STEP, 100);
        assert_eq!(starts(pattern), [0, 0]);
        assert_eq!(pattern.notes()[0].velocity, 90);
    }

    #[test]
    fn loosening_stays_near_and_inside() {
        let mut project = boxed();
        let pattern = &mut project.tracks[0].patterns[0];
        pattern.steps = 32;
        for n in 0..32 {
            pattern.add(note(n * STEP as u16, 36, 126));
        }
        let mut random = 1;
        pattern.humanize(4, 10, &mut random);
        assert_eq!(pattern.notes().len(), 32);
        let mut moved = 0;
        for (n, there) in pattern.notes().iter().enumerate() {
            let was = n as i32 * STEP as i32;
            assert!((i32::from(there.start) - was).abs() <= 4);
            assert!((116..=127).contains(&there.velocity));
            assert!(u32::from(there.start) < pattern.ticks());
            moved += u32::from(i32::from(there.start) != was);
        }
        assert!(moved > 10);
    }
}
