//! The reverb of the send: eight delays that feed each other, so that echoes soon become too
//! many to tell apart. The size sets how long it rings, from a small room to nearly endless.
//!
//! Its other type, Cloud (#99), rings three times as long, sways more, can feed its tail back
//! an octave up (shimmer), and can hold what rings for good (freeze).
//!
//! It works on every second moment, which halves what it costs. That leaves out everything above
//! about 10 kHz, where a room gives little back anyway.

use crate::beeps::RATE;
use crate::effects::{one_pole, part};
use crate::modulation::sine;

const LINES: usize = 8;
/// Steps of the reverb in a second: one for two moments of the sound.
const STEPS: f32 = RATE as f32 / 2.0;
/// Steps that each delay can hold.
const LINE: usize = 2400;
/// How many steps long the delays are at the middle size, with no common factors, so that
/// their echoes don't pile up.
const LENGTHS: [f32; LINES] = [719.0, 797.0, 937.0, 1021.0, 1129.0, 1201.0, 1307.0, 1399.0];
/// The short delays that smear what comes in before it gets to the long ones.
const SMEARS: [usize; 4] = [71, 53, 191, 139];
const SMEAR: usize = 256;
/// One over the square root of [`LINES`].
const SHARE: f32 = core::f32::consts::FRAC_1_SQRT_2 / 2.0;
/// The filter that halves and doubles the rate: how much the values next to the middle count,
/// and those three away from it. The ones between count for nothing.
const INNER: f32 = 0.562_5;
const OUTER: f32 = -0.062_5;
/// Values that the reverb keeps, which [`crate::engine::Engine`] is given.
pub const MEMORY: usize = LINES * LINE + SMEARS.len() * SMEAR + SHIFT;
/// Steps that the octave up works over: a twelfth of a second.
const SHIFT: usize = 2048;

/// The sway moves on after this many moments, however short the pieces are that come in. The
/// second chip gets two at a time (#79), and would work all of it out 24,000 times a second.
const SWAY_EVERY: usize = 32;

/// What the Cloud type adds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cloud {
    /// How much of the tail comes back an octave up, in percent.
    pub shimmer: u8,
    /// Nothing goes in and nothing dies away.
    pub freeze: bool,
}

/// What follows from the settings and the sway.
#[derive(Debug, Clone, Copy)]
struct Worked {
    /// Of these settings.
    settings: ([u8; 2], Option<Cloud>),
    lengths: [f32; LINES],
    keeps: [f32; LINES],
    open: f32,
    shimmer: f32,
}

impl Worked {
    const NONE: Self = Self {
        settings: ([0; 2], None),
        lengths: [0.0; LINES],
        keeps: [0.0; LINES],
        open: 0.0,
        shimmer: 0.0,
    };

    fn out(size: u8, tone: u8, cloud: Option<Cloud>, sway: f32) -> Self {
        let frozen = cloud.is_some_and(|cloud| cloud.freeze);
        let scale = 0.3 + 1.2 * part(size);
        // Seconds until a sound is 60 dB quieter.
        let (longer, depth) = if cloud.is_some() {
            (3.0, 14.0)
        } else {
            (1.0, 3.0)
        };
        let seconds = 0.3 * libm::powf(400.0, part(size) * part(size)) * longer;
        let swayed = sine(sway) * depth;
        let lengths: [f32; LINES] = core::array::from_fn(|line| {
            let way = if line % 2 == 0 { swayed } else { -swayed };
            let length = LENGTHS[line] * scale + way;
            // Held, the echoes are read on the step, which loses nothing.
            if frozen {
                length as usize as f32
            } else {
                length
            }
        });
        let keeps = lengths.map(|length| {
            if frozen {
                1.0
            } else {
                libm::powf(0.001, length / (seconds * STEPS))
            }
        });
        // Two moments of the low pass in one step.
        let closed = 1.0 - one_pole(tone);
        let open = if frozen { 1.0 } else { 1.0 - closed * closed };
        // The longer the tail, the less of it goes round again, or it would grow for good.
        let shimmer = cloud.filter(|_| !frozen).map_or(0.0, |cloud| {
            let lost = 1.0 - keeps[0] * keeps[0];
            part(cloud.shimmer) * 0.25 * libm::sqrtf(lost)
        });
        Self {
            settings: ([size, tone], cloud),
            lengths,
            keeps,
            open,
            shimmer,
        }
    }
}

/// What the reverb remembers, apart from its memory.
#[derive(Debug, Clone, Copy)]
pub struct State {
    /// Where the next step goes in the long delays, and in the short ones.
    at: usize,
    short_at: usize,
    /// Steps that have gone in. Nothing older is read, so the memory is never wiped.
    filled: usize,
    /// The last moments that came in, and the last steps that came out, for the filters.
    came: [f32; 7],
    went: [[f32; 2]; 4],
    dull: [f32; LINES],
    /// Where in its slow sway the lengths are, 0 to 1.
    sway: f32,
    /// Steps of the octave up, and how many of its memory are filled.
    shift_at: usize,
    shifted: usize,
    worked: Worked,
    /// Moments until the sway moves on and all of that is worked out again.
    due: usize,
}

impl State {
    pub const NONE: Self = Self {
        at: 0,
        short_at: 0,
        filled: 0,
        came: [0.0; 7],
        went: [[0.0; 2]; 4],
        dull: [0.0; LINES],
        sway: 0.0,
        shift_at: 0,
        shifted: 0,
        worked: Worked::NONE,
        due: 0,
    };

    /// Take `block` in, and leave what rings in its place. `memory` holds [`MEMORY`] values.
    /// The block must have an even length.
    pub fn run(
        &mut self,
        [size, tone]: [u8; 2],
        cloud: Option<Cloud>,
        block: &mut [[f32; 2]],
        memory: &mut [f32],
    ) {
        if memory.len() < MEMORY {
            return;
        }
        let frozen = cloud.is_some_and(|cloud| cloud.freeze);
        let (long, rest) = memory.split_at_mut(LINES * LINE);
        let (short, shift) = rest.split_at_mut(SMEARS.len() * SMEAR);
        let (long, short) = (long.as_chunks_mut::<LINE>().0, short.as_chunks_mut().0);
        if self.due == 0 {
            // A longer piece is one step of the sway.
            self.due = block.len().max(SWAY_EVERY);
            if !frozen {
                self.sway = (self.sway + 0.4 * self.due as f32 / RATE as f32) % 1.0;
            }
            self.worked = Worked::out(size, tone, cloud, self.sway);
        } else if self.worked.settings != ([size, tone], cloud) {
            self.worked = Worked::out(size, tone, cloud, self.sway);
        }
        self.due = self.due.saturating_sub(block.len());
        let Worked {
            lengths,
            keeps,
            open,
            shimmer,
            ..
        } = self.worked;
        for pair in block.as_chunks_mut::<2>().0 {
            let input = self.halve(pair[0][0] + pair[0][1], pair[1][0] + pair[1][1]);
            let mut input = input * 0.15;
            if shimmer > 0.0 {
                let [left, right] = self.went[3];
                input += self.octave_up((left + right) * 0.5, shift) * shimmer;
            }
            let mut input = self.smear(input, short);
            if frozen {
                input = 0.0;
            }
            let mut out = [0.0; LINES];
            for (line, delay) in long.iter().enumerate() {
                let echo = self.echo(delay, lengths[line]);
                self.dull[line] += (echo - self.dull[line]) * open;
                out[line] = self.dull[line] * keeps[line];
            }
            self.went.rotate_left(1);
            self.went[3] = [
                (out[0] - out[2] + out[4] - out[6]) * 0.7,
                (out[1] - out[3] + out[5] - out[7]) * 0.7,
            ];
            // One step as it is, then the moment halfway to the next one.
            let [first, second, third, fourth] = self.went;
            pair[0] = second;
            pair[1] = [0, 1].map(|side| {
                (first[side] + fourth[side]) * OUTER + (second[side] + third[side]) * INNER
            });
            mix_all(&mut out);
            for (line, delay) in long.iter_mut().enumerate() {
                let way = if line % 2 == 0 { input } else { -input };
                delay[self.at] = out[line] + way;
            }
            self.at = if self.at + 1 == LINE { 0 } else { self.at + 1 };
            self.short_at = (self.short_at + 1) % SMEAR;
            self.filled = self.filled.saturating_add(1);
        }
    }

    /// What came a moment ago, read twice as fast: by two readers half the memory apart,
    /// each loudest when it is furthest from where the new steps go in.
    fn octave_up(&mut self, value: f32, memory: &mut [f32]) -> f32 {
        let at = self.shift_at;
        // Held below 1, so that it can't run away.
        memory[at] = value / (1.0 + libm::fabsf(value));
        self.shift_at = (at + 1) % SHIFT;
        self.shifted = (self.shifted + 1).min(SHIFT);
        let mut out = 0.0;
        for half in [0, SHIFT / 2] {
            // Behind the new step by one less each step, which is twice the speed.
            let ago = (SHIFT + half - 1 - at % SHIFT) % SHIFT;
            if ago < self.shifted {
                let share = ago.min(SHIFT - ago) as f32 / (SHIFT / 2) as f32;
                out += memory[(at + SHIFT - ago) % SHIFT] * share;
            }
        }
        out
    }

    /// Two more moments came: what is left of them at half the rate.
    fn halve(&mut self, one: f32, other: f32) -> f32 {
        self.came.rotate_left(2);
        (self.came[5], self.came[6]) = (one, other);
        let [first, _, before, middle, after, _, last] = self.came;
        0.5 * (middle + (before + after) * INNER + (first + last) * OUTER)
    }

    /// What went into a long delay this many steps ago.
    fn echo(&self, line: &[f32; LINE], length: f32) -> f32 {
        let whole = length as usize;
        let between = length - whole as f32;
        let read = |ago: usize| {
            if ago > self.filled {
                return 0.0;
            }
            let place = if ago > self.at {
                self.at + LINE - ago
            } else {
                self.at - ago
            };
            line[place]
        };
        let near = read(whole);
        near + (read(whole + 1) - near) * between
    }

    /// Through the short delays, one after another.
    fn smear(&self, mut value: f32, memory: &mut [[f32; SMEAR]]) -> f32 {
        for (line, &length) in memory.iter_mut().zip(&SMEARS) {
            let then = if length > self.filled {
                0.0
            } else {
                line[(self.short_at + SMEAR - length) % SMEAR]
            };
            let into = value + then * 0.6;
            line[self.short_at] = into;
            value = then - into * 0.6;
        }
        value
    }
}

/// Every delay gets a share of every other, and no sound is gained or lost on the way.
fn mix_all(values: &mut [f32; LINES]) {
    for apart in [1, 2, 4] {
        for first in 0..LINES {
            if first & apart == 0 {
                let (one, other) = (values[first], values[first + apart]);
                values[first] = one + other;
                values[first + apart] = one - other;
            }
        }
    }
    values.iter_mut().for_each(|value| *value *= SHARE);
}

#[cfg(test)]
#[path = "reverb_tests.rs"]
mod tests;
