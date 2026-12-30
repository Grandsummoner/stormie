//! The modulation matrix (#59): what moves a track's settings while it plays, and how much.
//!
//! Eight sources and eight destinations, with an amount for every pair. Each source gives a
//! value from -1 to 1. Everything but the lanes is worked out from a count of moments, so
//! nothing has to be remembered from one block to the next.

use crate::beeps::RATE;
use crate::moves::{Express, MIDDLE};
use crate::project::STEP;
use crate::project::{BAR, BEAT};

pub const SOURCES: usize = 8;
pub const DESTINATIONS: usize = 8;

/// The sources, which are the rows of the matrix.
pub const LFO_1: usize = 0;
pub const LFO_2: usize = 1;
pub const ENVELOPE: usize = 2;
pub const VELOCITY: usize = 3;
pub const NOTE: usize = 4;
pub const RANDOM: usize = 5;
pub const LANE_A: usize = 6;
pub const SOURCE_NAMES: [&str; SOURCES] = [
    "LFO 1", "LFO 2", "Envelope", "Velocity", "Note", "Random", "Lane A", "Lane B",
];

/// The destinations, which are the columns.
pub const PITCH: usize = 0;
pub const VOLUME: usize = 1;
pub const PAN: usize = 2;
pub const CUTOFF: usize = 3;
pub const RESONANCE: usize = 4;
/// Where in its sample a sound starts, or where a wavetable or a grain cloud is.
pub const SHAPE: usize = 5;
pub const REVERB: usize = 6;
pub const DELAY: usize = 7;
pub const DESTINATION_NAMES: [&str; DESTINATIONS] = [
    "Pitch",
    "Volume",
    "Pan",
    "Cutoff",
    "Resonance",
    "Shape",
    "Reverb",
    "Delay",
];

/// The lanes of a pattern, each a source of its own.
pub const LANES: usize = 2;
/// Values of a lane: one for each sixteenth of its pattern, at its longest (#145).
pub const POINTS: usize = 512;
/// A lane's values go from minus this to this.
pub const LANE_MOST: i8 = 100;
pub type Lane = [i8; POINTS];

/// The furthest that pitch moves, in semitones.
const SEMITONES: f32 = 24.0;

/// The shapes of an LFO.
pub const SHAPES: [&str; 6] = ["Sine", "Triangle", "Saw", "Square", "Steps", "Drift"];

/// The rates of an LFO that go with the tempo, as ticks of one round.
const SYNCED: [u32; 9] = [
    8 * BAR,
    4 * BAR,
    2 * BAR,
    BAR,
    BAR / 2,
    BAR / 4,
    BAR / 8,
    BAR / 16,
    BAR / 32,
];
/// The free ones, in tenths of a round a second.
const FREE: [u32; 10] = [1, 2, 5, 10, 20, 40, 60, 80, 120, 200];
pub const RATE_NAMES: [&str; SYNCED.len() + FREE.len()] = [
    "8 bars", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/16", "1/32", "0.1 Hz", "0.2 Hz",
    "0.5 Hz", "1 Hz", "2 Hz", "4 Hz", "6 Hz", "8 Hz", "12 Hz", "20 Hz",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Lfo {
    pub shape: u8,
    /// A number in [`RATE_NAMES`].
    pub rate: u8,
    /// 1 if it starts again with every note.
    pub restart: u8,
}

impl Lfo {
    pub const USUAL: Self = Self {
        shape: 0,
        rate: 3,
        restart: 0,
    };

    /// Moments of one round at this tempo, in tenths of beats a minute.
    pub fn period(&self, tempo: u16) -> u32 {
        let rate = usize::from(self.rate).min(RATE_NAMES.len() - 1);
        match SYNCED.get(rate) {
            Some(&ticks) => {
                let tempo = u64::from(tempo.clamp(200, 3000));
                (u64::from(ticks) * u64::from(RATE) * 600 / (tempo * u64::from(BEAT))) as u32
            }
            None => RATE * 10 / FREE[rate - SYNCED.len()],
        }
    }

    /// Its value this many moments after it started. `seed` tells the random shapes apart.
    pub fn value(&self, moments: u32, tempo: u16, seed: u32) -> f32 {
        let period = self.period(tempo).max(1);
        let round = moments / period;
        let part = (moments % period) as f32 / period as f32;
        match self.shape {
            1 => 1.0 - 4.0 * libm::fabsf(part - 0.5),
            // Falling, so that at the start of each round there is a hit.
            2 => 1.0 - 2.0 * part,
            3 => {
                if part < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            4 => random(seed, round),
            5 => {
                let (from, to) = (random(seed, round), random(seed, round.wrapping_add(1)));
                from + (to - from) * part * part * (3.0 - 2.0 * part)
            }
            _ => sine(part),
        }
    }
}

/// A sine of `rounds` whole turns, good to 3e-7 for 0 and up. `libm::sinf` works in 64 bit
/// maths, which this chip does in software: it takes about ten times as long (#149).
#[inline]
pub(crate) fn sine(rounds: f32) -> f32 {
    let x = rounds - rounds as u32 as f32 - 0.5;
    // The half turn mirrors into a quarter each way, where a short polynomial will do.
    let x = if x > 0.25 {
        0.5 - x
    } else if x < -0.25 {
        -0.5 - x
    } else {
        x
    };
    let square = x * x;
    let inner = 81.602_1 + square * (-76.574_98 + square * 39.710_7);
    -x * (core::f32::consts::TAU + square * (-41.341_68 + square * inner))
}

/// A number from -1 to 1 that is always the same for the same two.
pub fn random(seed: u32, at: u32) -> f32 {
    let mut mixed = seed.wrapping_mul(0x9E37_79B9) ^ at.wrapping_mul(0x85EB_CA6B);
    mixed ^= mixed >> 13;
    mixed = mixed.wrapping_mul(0xC2B2_AE35);
    mixed ^= mixed >> 16;
    (mixed >> 16) as f32 / 32767.5 - 1.0
}

/// The second envelope of a voice, which only rises and falls: its value this many moments
/// after the note started. With no decay it stays up.
pub fn envelope(attack: u16, decay: u16, moments: u32) -> f32 {
    let per_ms = RATE / 1000;
    let up = u32::from(attack) * per_ms;
    if moments < up {
        return moments as f32 / up as f32;
    }
    if decay == 0 {
        return 1.0;
    }
    let down = u32::from(decay) * per_ms;
    1.0 - ((moments - up) as f32 / down as f32).min(1.0)
}

/// The value of a lane this far into its pattern, on the line between its two points there.
pub fn lane_value(lane: &Lane, tick: u32, ticks: u32) -> f32 {
    let ticks = ticks.max(1);
    let tick = tick % ticks;
    let points = ((ticks / STEP) as usize).clamp(1, POINTS);
    let at = (tick / STEP) as usize % points;
    let part = (tick % STEP) as f32 / STEP as f32;
    let (from, to) = (f32::from(lane[at]), f32::from(lane[(at + 1) % points]));
    (from + (to - from) * part) / f32::from(LANE_MOST)
}

/// What a track's matrix holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Modulation {
    /// For each source, how much of it goes to each destination: -100 to 100.
    pub amounts: [[i8; DESTINATIONS]; SOURCES],
    pub lfos: [Lfo; 2],
    /// Of the second envelope, in milliseconds.
    pub attack: u16,
    pub decay: u16,
    /// What a key's pressure and its slide change: 0 is nothing, else a destination plus 1.
    pub pressure: u8,
    pub slide: u8,
}

impl Modulation {
    pub const NONE: Self = Self {
        amounts: [[0; DESTINATIONS]; SOURCES],
        lfos: [Lfo::USUAL; 2],
        attack: 0,
        decay: 500,
        pressure: VOLUME as u8 + 1,
        slide: CUTOFF as u8 + 1,
    };

    /// Does anything move?
    pub fn moves(&self) -> bool {
        // Four amounts at a time: asked for every voice and piece of sound (#153).
        const _: () = assert!((SOURCES * DESTINATIONS).is_multiple_of(4));
        let (fours, _) = self.amounts.as_flattened().as_chunks::<4>();
        let word = |four: &[i8; 4]| u32::from_ne_bytes(four.map(i8::cast_unsigned));
        fours.iter().fold(0, |all, four| all | word(four)) != 0
    }

    /// Add what is done to a held key to where the destinations are moved.
    pub fn express(&self, express: Express, sums: &mut [f32; DESTINATIONS]) {
        sums[PITCH] += f32::from(express.bend) / 256.0;
        let pressure = f32::from(express.pressure) / 127.0;
        let slide = (f32::from(express.slide) - f32::from(MIDDLE)) / 64.0;
        for (to, value) in [(self.pressure, pressure), (self.slide, slide)] {
            let to = usize::from(to).wrapping_sub(1);
            // The filter's settings are moved by half their range.
            let reach = if to == CUTOFF || to == RESONANCE || to == SHAPE {
                0.5
            } else {
                1.0
            };
            if let Some(sum) = sums.get_mut(to).filter(|_| to != PITCH) {
                *sum += value * reach;
            }
        }
    }

    /// Where each destination is moved to by these values of the sources. Pitch is in
    /// semitones, the rest in parts of the setting's whole range.
    pub fn sum(&self, values: &[f32; SOURCES]) -> [f32; DESTINATIONS] {
        let mut sums = [0.0; DESTINATIONS];
        for (row, value) in self.amounts.iter().zip(values) {
            for (destination, (sum, amount)) in sums.iter_mut().zip(row).enumerate() {
                if *amount == 0 {
                    continue;
                }
                let mut share = f32::from(*amount) / 100.0;
                // Fine at the start, for a vibrato, and two octaves at the end.
                if destination == PITCH {
                    share = share * libm::fabsf(share) * SEMITONES;
                }
                *sum += share * value;
            }
        }
        sums
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lfos_go_round_with_the_tempo_or_by_themselves() {
        let synced = Lfo::USUAL;
        assert_eq!(synced.period(1200), 96_000);
        assert_eq!(synced.period(600), 192_000);
        let free = Lfo {
            rate: 12,
            ..Lfo::USUAL
        };
        assert_eq!((free.period(1200), free.period(600)), (48_000, 48_000));
        let at = |shape, moments| Lfo { shape, ..free }.value(moments, 1200, 1);
        assert!(at(0, 0).abs() < 0.001 && (at(0, 12_000) - 1.0).abs() < 0.001);
        assert_eq!((at(1, 0), at(1, 24_000)), (-1.0, 1.0));
        assert_eq!((at(2, 0), at(2, 24_000)), (1.0, 0.0));
        assert_eq!((at(3, 0), at(3, 30_000)), (1.0, -1.0));
        // A new value each round, and drifting there meets it.
        assert_eq!(at(4, 0), at(4, 47_999));
        assert!(at(4, 0) != at(4, 48_000));
        assert!((at(5, 47_999) - at(4, 48_000)).abs() < 0.001);
    }

    #[test]
    fn the_quick_sine_is_a_sine() {
        for n in 0..20_000 {
            let rounds = n as f32 / 10_000.0;
            let want = (f64::from(rounds) * core::f64::consts::TAU).sin() as f32;
            assert!((sine(rounds) - want).abs() < 1e-6, "{rounds}");
        }
    }

    #[test]
    fn the_envelope_rises_and_falls() {
        assert_eq!(envelope(10, 20, 0), 0.0);
        assert_eq!(envelope(10, 20, 480), 1.0);
        assert_eq!(envelope(10, 20, 960), 0.5);
        assert_eq!(envelope(10, 20, 5000), 0.0);
        assert_eq!(envelope(0, 0, 5000), 1.0);
    }

    #[test]
    fn a_lane_is_read_between_its_points() {
        let mut lane = [0; POINTS];
        lane[1] = 100;
        let bar = 16 * STEP;
        assert_eq!(lane_value(&lane, 0, bar), 0.0);
        assert_eq!(lane_value(&lane, STEP / 2, bar), 0.5);
        assert_eq!(lane_value(&lane, STEP, bar), 1.0);
    }

    #[test]
    fn any_one_amount_moves() {
        for source in 0..SOURCES {
            for destination in 0..DESTINATIONS {
                let mut matrix = Modulation::NONE;
                matrix.amounts[source][destination] = -1;
                assert!(matrix.moves());
            }
        }
    }

    #[test]
    fn amounts_add_up() {
        let mut matrix = Modulation::NONE;
        assert!(!matrix.moves());
        matrix.amounts[LFO_1][CUTOFF] = 50;
        matrix.amounts[VELOCITY][CUTOFF] = -20;
        matrix.amounts[LFO_1][PITCH] = -50;
        let mut values = [0.0; SOURCES];
        values[LFO_1] = 1.0;
        values[VELOCITY] = 0.5;
        let sums = matrix.sum(&values);
        assert!((sums[CUTOFF] - 0.4).abs() < 0.001);
        assert!((sums[PITCH] + 6.0).abs() < 0.001);
    }
}
