//! The modulation matrix at work (#59): where it moves each voice, once for every piece of
//! sound that is made.

use super::*;
use crate::modulation::{self as matrix, DESTINATIONS, SOURCES};

/// How far a voice is moved from where its settings put it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Moved {
    /// Its speed is this many times what it would be.
    pub pitch: f32,
    pub volume: f32,
    /// -1 to 1, added to where it is.
    pub pan: f32,
    /// Added to the filter's settings, in percent.
    pub cutoff: f32,
    pub resonance: f32,
    /// A part of the whole sample or table.
    pub shape: f32,
}

impl Moved {
    pub const STILL: Self = Self {
        pitch: 1.0,
        volume: 1.0,
        pan: 0.0,
        cutoff: 0.0,
        resonance: 0.0,
        shape: 0.0,
    };

    fn from(sums: [f32; DESTINATIONS]) -> Self {
        Self {
            pitch: if sums[matrix::PITCH] == 0.0 {
                1.0
            } else {
                libm::powf(2.0, sums[matrix::PITCH] / 12.0)
            },
            volume: (1.0 + sums[matrix::VOLUME]).clamp(0.0, 2.0),
            pan: sums[matrix::PAN],
            cutoff: sums[matrix::CUTOFF] * 100.0,
            resonance: sums[matrix::RESONANCE] * 100.0,
            shape: sums[matrix::SHAPE],
        }
    }

    /// The filter of a sound, moved.
    #[inline]
    pub fn filter(&self, slot: &Slot) -> (u8, u8, u8) {
        let moved = |setting: u8, by: f32| (f32::from(setting) + by).clamp(0.0, 100.0) as u8;
        (
            slot.filter,
            moved(slot.cutoff, self.cutoff),
            moved(slot.resonance, self.resonance),
        )
    }
}

/// The note that the sources of one voice go by.
#[derive(Debug, Clone, Copy)]
pub(super) struct Played {
    /// The engine's count of moments when it started.
    pub born: u32,
    pub velocity: u8,
    pub key: u8,
    /// Which voice it was, for its random number.
    pub age: u32,
    /// How its key is bent and pressed.
    pub express: Express,
}

impl Played {
    pub const NONE: Self = Self {
        born: 0,
        velocity: 0,
        key: 60,
        age: 0,
        express: Express::STILL,
    };
}

impl Engine {
    /// The values of the sources that all voices of a track share: the LFOs that run by
    /// themselves and the lanes of its pattern.
    fn shared(&self, project: &Project, track: usize) -> [f32; SOURCES] {
        let of = &project.tracks[track];
        let mut values = [0.0; SOURCES];
        for (n, lfo) in of.modulation.lfos.iter().enumerate() {
            let seed = (track * 2 + n) as u32;
            values[matrix::LFO_1 + n] = lfo.value(self.clock, project.tempo, seed);
        }
        if self.playing && self.counting == 0 {
            let pattern = &of.patterns[usize::from(self.lanes[track].pattern)];
            let at = self.position(project, track);
            for (n, lane) in pattern.lanes.iter().enumerate() {
                values[matrix::LANE_A + n] = matrix::lane_value(lane, at, pattern.ticks());
            }
        }
        values
    }

    /// The values of every source for one note.
    fn values(&self, project: &Project, track: usize, note: Played) -> [f32; SOURCES] {
        let of = &project.tracks[track].modulation;
        let mut values = self.shared(project, track);
        let since = self.clock.saturating_sub(note.born);
        for (n, lfo) in of.lfos.iter().enumerate() {
            if lfo.restart != 0 {
                let seed = (track * 2 + n) as u32;
                values[matrix::LFO_1 + n] = lfo.value(since, project.tempo, seed);
            }
        }
        values[matrix::ENVELOPE] = matrix::envelope(of.attack, of.decay, since);
        values[matrix::VELOCITY] = f32::from(note.velocity) / 127.0;
        values[matrix::NOTE] = (f32::from(note.key) - 60.0).clamp(-48.0, 48.0) / 48.0;
        values[matrix::RANDOM] = matrix::random(track as u32, note.age);
        values
    }

    /// Where a voice of this note is moved to now.
    pub(super) fn moved(&self, project: &Project, track: usize, note: Played) -> Moved {
        let of = &project.tracks[track].modulation;
        let moves = of.moves();
        if !moves && note.express == Express::STILL {
            return Moved::STILL;
        }
        let mut sums = if moves {
            of.sum(&self.values(project, track, note))
        } else {
            [0.0; DESTINATIONS]
        };
        of.express(note.express, &mut sums);
        Moved::from(sums)
    }

    /// What a track sends to the reverb and to the delay now, in percent. The sources of a
    /// note are those of the last one that started.
    pub(super) fn sends_of(&self, project: &Project, track: usize) -> [u8; 2] {
        let sends = [project.sends.reverb[track], project.sends.delay[track]];
        let of = &project.tracks[track].modulation;
        let reaches = |to: usize| of.amounts.iter().any(|row| row[to] != 0);
        if !reaches(matrix::REVERB) && !reaches(matrix::DELAY) {
            return sends;
        }
        let sums = of.sum(&self.values(project, track, self.last[track]));
        let moved = |send: u8, by: f32| (f32::from(send) + by * 100.0).clamp(0.0, 100.0) as u8;
        [
            moved(sends[0], sums[matrix::REVERB]),
            moved(sends[1], sums[matrix::DELAY]),
        ]
    }
}
