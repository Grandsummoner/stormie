//! Loud (#170): peaks are cut off softly instead of the whole mix being turned down.
//!
//! Ported from ClipOnly3 of Airwindows (<https://github.com/airwindows/airwindows>), which
//! comes with this notice:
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
//! Ours: in single precision, for 48 kHz only, and without its dither.

/// Where a peak is cut, and where it is left after coming out of the cut.
const HARD: f32 = 0.908_509_7;
const CEILING: f32 = 0.94;

/// One side of one mix. The sound comes out one moment late.
#[derive(Debug, Clone, Copy)]
pub struct Clipper {
    next: f32,
    up: bool,
    down: bool,
    random: u32,
}

impl Clipper {
    pub const NONE: Self = Self {
        next: 0.0,
        up: false,
        down: false,
        random: 0x9E37_79B9,
    };

    pub fn moment(&mut self, mut input: f32) -> f32 {
        // What follows a cut is a little uneven, as in the original.
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        let noise = 1.0 - (self.random >> 16) as f32 / 65536.0 * 0.076;
        let toward = |edge: f32, other: f32| edge * noise + other * (1.0 - noise);
        if !input.is_finite() {
            input = 0.0;
        }
        let mut out = self.next;
        if self.up {
            out = if input < out {
                toward(HARD, input)
            } else {
                CEILING
            };
        }
        self.up = input > HARD;
        if self.up {
            input = toward(HARD, out);
        }
        if self.down {
            out = if input > out {
                toward(-HARD, input)
            } else {
                -CEILING
            };
        }
        self.down = input < -HARD;
        if self.down {
            input = toward(-HARD, out);
        }
        let limit = CEILING / (1.0 + libm::fabsf(out - input) * 1.398_601_3);
        self.next = input;
        out.clamp(-limit, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_sound_is_only_late_and_a_loud_one_stays_under_the_ceiling() {
        let wave = |n: u32, size: f32| size * libm::sinf(n as f32 * 0.05);
        let mut clipper = Clipper::NONE;
        let mut before = 0.0;
        for n in 0..500 {
            let out = clipper.moment(wave(n, 0.5));
            assert_eq!(out, before);
            before = wave(n, 0.5);
        }
        let mut most = 0.0_f32;
        for n in 0..500 {
            most = most.max(libm::fabsf(clipper.moment(wave(n, 3.0))));
        }
        assert!(most <= CEILING && most > 0.85, "{most}");
        assert!(clipper.moment(f32::NAN).is_finite());
    }
}
