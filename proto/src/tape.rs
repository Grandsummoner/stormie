//! The Tape insert (#166): a tape's saturation, and the wobble of its speed.
//!
//! The saturation is ported from TapeHack2 and the wobble from Flutter2 of Airwindows
//! (<https://github.com/airwindows/airwindows>), which come with this notice:
//!
//! Copyright (c) 2018 Chris Johnson
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.
//!
//! Ours: in single precision, for 48 kHz only and without dither. The wobble's speed is fixed,
//! its memory is in 16 bits, and the tone and the drive's making up for level are ours.

use crate::modulation::sine;

/// The wobble's memory, in moments. Each keeps both sides.
pub const LINE: usize = 1000;
/// A value of 1 in that memory, which leaves room for four times full scale.
const KEPT: f32 = 8192.0;
/// How far the sweep moves in a moment at most, in turns: Flutter2's frequency at its middle.
const SWEEP: f32 = 0.000_365_6;
/// Where the series that stands in for a sine has its top.
const BEND_MOST: f32 = 2.305_929;

#[derive(Debug, Clone, Copy)]
struct Side {
    /// Before the bend, and after it: the last moment, and the last average.
    before: [f32; 2],
    after: [f32; 2],
    sweep: f32,
    speed: f32,
    tone: f32,
}

impl Side {
    const NONE: Self = Self {
        before: [0.0; 2],
        after: [0.0; 2],
        sweep: 0.5,
        speed: 0.5,
        tone: 0.0,
    };
}

#[derive(Debug, Clone, Copy)]
pub struct Tape {
    sides: [Side; 2],
    /// Where the next moment goes, and how many have gone in.
    at: usize,
    filled: usize,
    random: u32,
}

/// Toward the average of this moment and the last, the more the faster the sound moves.
fn dulled(state: &mut [f32; 2], input: f32) -> f32 {
    let average = (input + state[0]) * 0.5;
    state[0] = input;
    let share = 2.0 * (libm::fabsf(state[1] - input) * 0.13).min(1.0);
    state[1] = average;
    input + (average - input) * share.min(1.0)
}

fn bent(input: f32) -> f32 {
    let x = input.clamp(-BEND_MOST, BEND_MOST);
    let square = x * x;
    let rest =
        1.0 / 69.0 - square * (1.0 / 2530.08 - square * (1.0 / 224_985.6 - square / 9_979_200.0));
    x * (1.0 - square * (1.0 / 6.0 - square * rest))
}

impl Tape {
    pub const NONE: Self = Self {
        sides: [Side::NONE; 2],
        at: 0,
        filled: 0,
        random: 0x9E37_79B9,
    };

    /// The knobs in percent: drive, how open the tone is (0 to 1), wobble and mix. `line`
    /// holds [`LINE`] moments of both sides.
    #[inline(never)]
    pub fn run(
        &mut self,
        [drive, wobble, mix]: [u8; 3],
        open: f32,
        block: &mut [[f32; 2]],
        line: &mut [i16],
    ) {
        if line.len() < 2 * LINE {
            return;
        }
        let part = |value: u8| f32::from(value.min(100)) / 100.0;
        let gain = 1.0 + 9.0 * part(drive) * part(drive);
        let level = 0.923_9 / libm::sqrtf(gain);
        let square = part(wobble) * part(wobble);
        let depth = 98.0 * square * square;
        let mix = part(mix);
        for moment in block {
            let at = self.at % LINE;
            for (side, value) in moment.iter().enumerate() {
                let sound = dulled(&mut self.sides[side].before, value * gain);
                let sound = dulled(&mut self.sides[side].after, bent(sound)) * level;
                line[2 * at + side] = (sound * KEPT).clamp(-32767.0, 32767.0) as i16;
            }
            self.at = (at + 1) % LINE;
            self.filled = (self.filled + 1).min(LINE);
            for (side, value) in moment.iter_mut().enumerate() {
                let late = self.late(side, depth);
                let whole = late as usize;
                let read = |back: usize| {
                    if back < self.filled {
                        f32::from(line[2 * ((at + LINE - back) % LINE) + side]) / KEPT
                    } else {
                        0.0
                    }
                };
                let between = late - whole as f32;
                let mut sound = read(whole) * (1.0 - between) + read(whole + 1) * between;
                let tone = &mut self.sides[side].tone;
                *tone += (sound - *tone) * open;
                sound = *tone;
                *value += (sound - *value) * mix;
            }
        }
    }

    /// How many moments late this side is heard now, and on to the next.
    fn late(&mut self, side: usize, depth: f32) -> f32 {
        let one = &mut self.sides[side];
        let late = (depth + depth * sine(one.sweep)).max(0.0);
        one.sweep += one.speed * SWEEP;
        if one.sweep > 1.0 {
            one.sweep -= 1.0;
            self.random ^= self.random << 13;
            self.random ^= self.random >> 17;
            self.random ^= self.random << 5;
            one.speed = 0.24 + (self.random >> 16) as f32 / 65536.0 * 0.74;
        }
        late
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_quiet_things_as_they_are_and_bounds_loud_ones() {
        let mut line = std::vec![0i16; 2 * LINE];
        for (size, drive, wobble) in [(0.05, 0, 0), (1.0, 100, 100)] {
            let mut tape = Tape::NONE;
            let mut most = 0.0_f32;
            for n in 0..48_000 {
                let wave = size * libm::sinf(n as f32 * 0.03);
                let mut moment = [[wave; 2]];
                tape.run([drive, wobble, 100], 1.0, &mut moment, &mut line);
                most = most.max(libm::fabsf(moment[0][0]));
            }
            if drive == 0 {
                assert!(most > 0.04 && most < 0.055, "{most}");
            } else {
                assert!(most > 0.1 && most < 0.5, "{most}");
            }
        }
    }
}
