//! The Drum insert (#167): punch, drive and a sub bass under the hits.
//!
//! The punch is ported from Point and the sub from OrbitKick of Airwindows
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
//! Ours: in single precision, for 48 kHz only and without dither, how the three are put
//! together, the drive, and everything that the originals let be set.

use crate::modulation::sine;

/// Point's two followers at the middle of its speed control, in moments.
const QUICK: f32 = 5.6;
/// OrbitKick's controls at their middles.
const DROP: f32 = 1.000_46;
const ZONE: f32 = 0.005;
const START: f32 = 0.5;
const ENVELOPE: f32 = 4.8;
const THRESHOLD: f32 = 0.125;
/// A radian, in turns.
const RADIAN: f32 = 0.159_154_94;

#[derive(Debug, Clone, Copy)]
pub struct Drum {
    /// Of each side: how loud it just was, followed quickly and slowly.
    followers: [[f32; 2]; 2],
    speed: f32,
    position: f32,
    orbit: f32,
}

impl Drum {
    pub const NONE: Self = Self {
        followers: [[0.0; 2]; 2],
        speed: 0.0,
        position: 0.0,
        orbit: 0.0,
    };

    /// Punch, drive, sub and mix, in percent.
    #[inline(never)]
    pub fn run(&mut self, settings: [u8; 4], block: &mut [[f32; 2]]) {
        let [punch, drive, sub, mix] = settings.map(|value| f32::from(value.min(100)) / 100.0);
        // The slow follower is this much slower than the quick one.
        let slow = QUICK / (1.001 - punch);
        let gain = 1.0 + 9.0 * drive * drive;
        for moment in block {
            let under = self.sub(*moment) * sub;
            for (value, followers) in moment.iter_mut().zip(&mut self.followers) {
                let size = libm::fabsf(*value);
                for (follower, time) in followers.iter_mut().zip([QUICK, slow]) {
                    *follower = (*follower + size / time) / (1.0 + 1.0 / time);
                }
                let [quick, lagging] = *followers;
                let onset = if lagging > 0.000_000_1 {
                    (quick / lagging).min(4.0)
                } else {
                    1.0
                };
                let hit = *value * onset;
                let pushed = hit * gain / (1.0 + (gain - 1.0) * libm::fabsf(hit).min(1.0));
                *value += (pushed + under - *value) * mix;
            }
        }
    }

    /// A low tone that starts with each hit and falls away.
    fn sub(&mut self, moment: [f32; 2]) -> f32 {
        for value in moment {
            if value > self.speed * START * 2.0 && value > THRESHOLD {
                self.speed = value.min(2.0) * START;
            }
        }
        // In turns, a quarter of one ahead of a sine.
        self.position += self.speed * START * RADIAN;
        self.speed /= DROP + self.speed * ZONE * START;
        if self.position > 1.0 {
            self.position -= 1.0;
        }
        self.orbit = (self.orbit + sine(self.position + 0.25) * 0.001) * 0.998_272;
        let held = cube_root(self.speed) * ENVELOPE;
        if held < 1.0 {
            self.orbit *= held;
        }
        self.orbit * 2.0
    }
}

/// The cube root of 0 and up, good to 1e-4. `libm::cbrtf` works in 64 bit maths, which this
/// chip does in software.
fn cube_root(value: f32) -> f32 {
    if value <= 0.0 {
        return 0.0;
    }
    // A third of the exponent, then Newton's way twice.
    let mut root = f32::from_bits(value.to_bits() / 3 + 0x2A51_4067);
    for _ in 0..2 {
        root = (2.0 * root + value / (root * root)) * (1.0 / 3.0);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A short hit, then silence: the loudest of the start and of what follows.
    fn hit(settings: [u8; 4]) -> (f32, f32) {
        let mut drum = Drum::NONE;
        let (mut first, mut later) = (0.0_f32, 0.0_f32);
        for n in 0..24_000 {
            let value = if n < 2400 {
                0.5 * libm::sinf(n as f32 * 0.2)
            } else {
                0.0
            };
            let mut moment = [[value; 2]];
            drum.run(settings, &mut moment);
            let size = libm::fabsf(moment[0][0]);
            assert!(size.is_finite() && size < 4.0, "{size}");
            if n < 480 {
                first = first.max(size);
            } else if n > 4800 {
                later = later.max(size);
            }
        }
        (first, later)
    }

    #[test]
    fn the_cube_root_is_close() {
        for value in [1e-6, 0.008, 0.5, 1.0, 27.0] {
            let root = cube_root(value);
            assert!(
                (root - libm::cbrtf(value)).abs() < root * 1e-3,
                "{value}: {root}"
            );
        }
        assert_eq!(cube_root(0.0), 0.0);
    }

    #[test]
    fn punch_raises_the_start_and_sub_goes_on_after_it() {
        let plain = hit([0, 0, 0, 100]);
        assert!(
            plain.0 > 0.45 && plain.0 < 0.56 && plain.1 < 0.001,
            "{plain:?}"
        );
        assert!(hit([100, 0, 0, 100]).0 > plain.0 * 1.3);
        assert!(
            hit([0, 0, 100, 100]).1 > 0.01,
            "{:?}",
            hit([0, 0, 100, 100])
        );
        assert!(hit([0, 100, 0, 100]).0 > plain.0 * 1.3);
        let dry = hit([100, 100, 100, 0]);
        assert!((dry.0 - plain.0).abs() < 0.05 && dry.1 < 0.001);
    }
}
