//! The 16 pads as steps. A trig is an ordinary [`Note`] that starts on its step, so the
//! piano roll, the engine and saved projects keep working.

use crate::project::{Note, Pattern, STEP};

/// Steps shown at once.
pub const PAGE: u8 = 16;
/// Pages in the longest pattern.
pub const PAGES: u8 = 4;

/// The step of a page that a pad stands for: two rows of 8, pad 0 top left.
pub const fn step_of(page: u8, pad: u8) -> u8 {
    page * PAGE + pad
}

/// Which notes count: one key, as for one sound of a kit, or with None all of them.
fn on_step(note: &Note, step: u8, lane: Option<u8>) -> bool {
    u32::from(note.start) / STEP == u32::from(step) && lane.is_none_or(|key| note.key == key)
}

pub fn has_trig(pattern: &Pattern, step: u8, lane: Option<u8>) -> bool {
    pattern.notes().iter().any(|note| on_step(note, step, lane))
}

/// Take the step's trig away, or put one there. False when the pattern is full.
pub fn toggle(pattern: &mut Pattern, step: u8, key: u8, lane: Option<u8>) -> bool {
    if pattern.remove(|note| on_step(note, step, lane)) > 0 {
        return true;
    }
    pattern.add(Note {
        start: u16::from(step) * STEP as u16,
        length: STEP as u16,
        key,
        velocity: 100,
        chance: 100,
        extra: 0,
    })
}

/// How long a press on a trig can be and still take it away.
pub const TAP_MS: u32 = 300;

/// A pad held in grid recording, as in the Digitakt manual (10.2.2): pressing an empty step
/// places a trig at once, a quick tap on a trig removes it, and holding it edits it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub step: u8,
    remove_on_tap: bool,
    key: u8,
    lane: Option<u8>,
}

impl Held {
    pub fn press(pattern: &mut Pattern, step: u8, key: u8, lane: Option<u8>) -> Self {
        let remove_on_tap = has_trig(pattern, step, lane);
        if !remove_on_tap {
            pattern.locks.clear_step(step, lane.unwrap_or(0));
            toggle(pattern, step, key, lane);
        }
        Self {
            step,
            remove_on_tap,
            key,
            lane,
        }
    }

    /// A knob was turned, so this press is an edit.
    pub fn knob(&mut self) {
        self.remove_on_tap = false;
    }

    /// `held_ms` is how long the pad was down.
    pub fn release(self, pattern: &mut Pattern, held_ms: u32) {
        if self.remove_on_tap && held_ms < TAP_MS {
            toggle(pattern, self.step, self.key, self.lane);
            pattern.locks.clear_step(self.step, self.lane.unwrap_or(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern() -> Pattern {
        Pattern {
            steps: 64,
            count: 0,
            notes: [Note {
                start: 0,
                length: 0,
                key: 0,
                velocity: 0,
                chance: 0,
                extra: 0,
            }; crate::project::NOTES],
            locks: crate::digi::locks::Locks::EMPTY,
            direction: 0,
            glitches: [crate::glitch::Glitch::NONE; crate::glitch::GLITCHES],
            lanes: [[0; crate::modulation::POINTS]; crate::modulation::LANES],
        }
    }

    #[test]
    fn two_rows_of_eight() {
        assert_eq!(step_of(0, 8), 8);
        assert_eq!(step_of(3, 15), 63);
    }

    #[test]
    fn a_tap_places_and_removes() {
        let mut pattern = pattern();
        Held::press(&mut pattern, 5, 60, None).release(&mut pattern, 100);
        assert!(has_trig(&pattern, 5, None));
        Held::press(&mut pattern, 5, 60, None).release(&mut pattern, 100);
        assert!(!has_trig(&pattern, 5, None));
    }

    #[test]
    fn holding_or_turning_keeps_the_trig() {
        let mut pattern = pattern();
        Held::press(&mut pattern, 2, 60, None).release(&mut pattern, 100);
        Held::press(&mut pattern, 2, 60, None).release(&mut pattern, 900);
        let mut held = Held::press(&mut pattern, 2, 60, None);
        held.knob();
        held.release(&mut pattern, 100);
        assert!(has_trig(&pattern, 2, None));
        assert_eq!(pattern.notes().len(), 1);
    }
}
