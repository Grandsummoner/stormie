//! Low, Mid and High on each track and the master (#169), without taking an effect slot.
//!
//! Ported from SmoothEQ3 of Airwindows (<https://github.com/airwindows/airwindows>), which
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
//! Ours: in single precision, for 48 kHz only, and without its dither. The knobs go from
//! -100 (that band is gone) through 0 to 100 (twice as loud, 6 dB).

/// One band split: a filter of second order and then one of first order, 3 together.
struct Crossover {
    a0: f32,
    b1: f32,
    b2: f32,
    one: f32,
}

/// Between mid and high, at 4 kHz.
const HIGH: Crossover = Crossover {
    a0: 0.053_589_84,
    b1: -1.385_640_6,
    b2: 0.6,
    one: 0.599_279_93,
};
/// Between low and mid, at 200 Hz.
const LOW: Crossover = Crossover {
    a0: 0.000_169_123_94,
    b1: -1.973_484_8,
    b2: 0.974_161_24,
    one: 0.974_161_24,
};

impl Crossover {
    fn second(&self, state: &mut [f32; 2], input: f32) -> f32 {
        let out = input * self.a0 + state[0];
        state[0] = input * (2.0 * self.a0) - out * self.b1 + state[1];
        state[1] = input * self.a0 - out * self.b2;
        out
    }

    fn first(&self, state: &mut f32, input: f32) -> f32 {
        *state = *state * self.one + input * (1.0 - self.one);
        *state
    }
}

/// What one side of a strip carries over: the second order filters, then the first order.
#[derive(Debug, Clone, Copy)]
struct Side {
    high: [f32; 2],
    low: [f32; 2],
    high_one: f32,
    low_one: f32,
}

impl Side {
    const NONE: Self = Self {
        high: [0.0; 2],
        low: [0.0; 2],
        high_one: 0.0,
        low_one: 0.0,
    };

    fn moment(&mut self, input: f32, [low, mid, high]: [f32; 3]) -> f32 {
        let under = HIGH.second(&mut self.high, input);
        let bass = LOW.second(&mut self.low, under);
        let shaped = bass * low + (under - bass) * mid + (input - under) * high;
        let under = HIGH.first(&mut self.high_one, shaped);
        let bass = LOW.first(&mut self.low_one, under);
        bass * low + (under - bass) * mid + (shaped - under) * high
    }
}

/// The EQ of one track, or of the master.
#[derive(Debug, Clone, Copy)]
pub struct Eq {
    sides: [Side; 2],
}

/// How much of a band comes through: 1 as it is.
fn gain(setting: i8) -> f32 {
    let turned = f32::from(setting.clamp(-100, 100)) / 100.0;
    1.0 + turned * turned * turned
}

/// Low, mid and high all as they are: nothing to do.
pub fn is_flat(settings: [i8; 3]) -> bool {
    settings == [0; 3]
}

impl Eq {
    pub const NONE: Self = Self {
        sides: [Side::NONE; 2],
    };

    /// Kept out of line: it is run for tracks and master alike.
    #[inline(never)]
    pub fn run(&mut self, settings: [i8; 3], block: &mut [[f32; 2]]) {
        if is_flat(settings) {
            *self = Self::NONE;
            return;
        }
        // Each gain is applied twice, so the square root of what is wanted.
        let gains = settings.map(|setting| libm::sqrtf(gain(setting)));
        for moment in block {
            for (side, value) in self.sides.iter_mut().zip(moment) {
                *value = side.moment(*value, gains);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How loud a wave of this many hertz comes out, 1 going in.
    fn loudness(settings: [i8; 3], hertz: f32) -> f32 {
        let mut eq = Eq::NONE;
        let mut most = 0.0_f32;
        for n in 0..48_000 {
            let wave = libm::sinf(n as f32 * hertz * core::f32::consts::TAU / 48_000.0);
            let mut moment = [[wave; 2]];
            eq.run(settings, &mut moment);
            if n > 24_000 {
                most = most.max(libm::fabsf(moment[0][0]));
            }
        }
        most
    }

    #[test]
    fn each_knob_moves_its_own_band() {
        for hertz in [50.0, 1000.0, 12_000.0] {
            assert!((loudness([0; 3], hertz) - 1.0).abs() < 0.01);
        }
        assert!(loudness([-100, 0, 0], 40.0) < 0.2);
        assert!(loudness([-100, 0, 0], 12_000.0) > 0.8);
        assert!(loudness([0, -100, 0], 900.0) < 0.5);
        assert!(loudness([0, 0, -100], 16_000.0) < 0.2);
        assert!(loudness([0, 0, -100], 40.0) > 0.8);
        assert!(loudness([100, 0, 0], 40.0) > 1.6);
        assert!(loudness([0, 0, 100], 16_000.0) > 1.6);
    }
}
