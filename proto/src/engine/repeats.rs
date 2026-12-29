//! The repeats of a glitched note (#96), which come after its first strike.

use super::*;
use crate::glitch::Glitch;

/// Notes that are being repeated at once.
pub(super) const ROLLS: usize = 12;

#[derive(Debug, Clone, Copy)]
pub(super) struct Roll {
    track: u8,
    /// The note as written, with its whole length.
    struck: Struck,
    /// Ticks since its first strike.
    at: u32,
    /// The strike that comes next.
    next: u8,
}

impl Engine {
    /// Strike a note of the sequencer, and remember what of it is still to come.
    pub(super) fn strike_note(&mut self, source: &Source, track: usize, struck: Struck) {
        if struck.glitch.repeats <= 1 {
            self.strike(source, track, struck);
            return;
        }
        let mut roll = Roll {
            track: track as u8,
            struck,
            at: 0,
            next: 0,
        };
        self.strike_of(source, &mut roll);
        // When all are taken, the oldest note only loses the rest of its repeats.
        let free = self.rolls.iter().position(Option::is_none).unwrap_or(0);
        self.rolls[free] = Some(roll);
    }

    /// The strike of a roll that is due: it cuts the one before off.
    fn strike_of(&mut self, source: &Source, roll: &mut Roll) {
        let Roll { struck, at, .. } = *roll;
        let glitch = struck.glitch;
        let length = struck.ticks;
        // Of repeats that fall on one tick, the last counts.
        while roll.next + 1 < glitch.repeats && glitch.time(roll.next + 1, length) <= at {
            roll.next += 1;
        }
        let number = roll.next;
        roll.next += 1;
        if number > 0 {
            let track = usize::from(roll.track);
            for voice in &mut self.voices {
                if usize::from(voice.track) == track && voice.key == struck.by {
                    kill(voice);
                }
            }
        }
        let long = glitch.time(roll.next, length) - glitch.time(number, length);
        let strike = Struck {
            velocity: glitch.velocity(number, struck.velocity),
            ticks: long.max(1),
            over: struck.over && number == 0,
            ..struck
        };
        self.strike(source, roll.track.into(), strike);
    }

    /// A tick of the sequencer has passed: strike what is due.
    pub(super) fn run_rolls(&mut self, source: &Source) {
        for n in 0..ROLLS {
            let Some(mut roll) = self.rolls[n] else {
                continue;
            };
            roll.at += 1;
            let glitch: Glitch = roll.struck.glitch;
            if roll.at >= glitch.time(roll.next, roll.struck.ticks) {
                self.strike_of(source, &mut roll);
            }
            self.rolls[n] = (roll.next < glitch.repeats).then_some(roll);
        }
    }
}
