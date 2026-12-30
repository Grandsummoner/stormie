//! The sounds of a Plaits track: six of the models of Mutable Instruments Plaits, ported to
//! Rust from `plaits/dsp/` of <https://github.com/pichenettes/eurorack> and made smaller. The
//! original's tables are calculated instead, and it isn't oversampled but for FM (twice). A
//! part of engine.rs, so that it runs from the fast memory with the rest
//! of the sound.
//!
//! Copyright 2016 Emilie Gillet.
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in
//! all copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
//! THE SOFTWARE.

use crate::instrument::{AUX, HARMONICS, MODEL, MORPH, TIMBRE};
use crate::project::OWN;

/// The harmonics of the additive model.
const PARTIALS: usize = 24;
/// Which of them the organ on its second output has.
const ORGAN: [usize; 8] = [0, 1, 2, 3, 5, 7, 9, 11];
/// How far the second oscillator of the analog model can be tuned away, in semitones.
const INTERVALS: [f32; 5] = [0.0, 7.01, 12.01, 19.01, 24.01];
/// The modulator of the FM model against its carrier, in semitones.
const RATIOS: [f32; 16] = [
    -12.0, -6.0, -4.18, 0.0, 0.16, 6.0, 7.82, 9.69, 12.0, 12.16, 14.04, 17.51, 19.0, 19.82, 21.51,
    24.0,
];
/// The formant of the grain model doesn't follow the note: from this, in cycles a moment.
const FORMANT: f32 = 32.7 / 48_000.0;

/// What a voice of a Plaits track remembers.
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct Notes {
    /// Where its oscillators are, 0 to 1. The noise keeps its filter in the last two places.
    phases: [f32; 3],
    /// The last sample of the FM model, or the held one of the noise.
    held: f32,
    random: u32,
}

/// The three settings that change the sound, 0 to 1.
struct Knobs {
    harmonics: f32,
    timbre: f32,
    morph: f32,
}

fn part(value: u16) -> f32 {
    f32::from(value.min(100)) / 100.0
}

/// What is behind the decimal point of a number that isn't below 0.
fn fraction(value: f32) -> f32 {
    value - value as u32 as f32
}

/// The sine of so many turns, near enough (0.1 %), and much quicker than the library's.
#[inline(never)]
fn sine(turns: f32) -> f32 {
    // The nearest whole turn, without the library's floor, which would cost more code.
    let whole = (turns + 1024.5) as i32 - 1024;
    let half = 2.0 * (turns - whole as f32);
    let rough = 4.0 * half * (1.0 - libm::fabsf(half));
    rough + 0.225 * (rough * libm::fabsf(rough) - rough)
}

/// 2 to this power. The library's `powf` is in every build already, its `exp2f` isn't.
fn two_to(power: f32) -> f32 {
    libm::powf(2.0, power)
}

/// What rounds off a step of 2 up at phase 0, for an oscillator that moves `step` a moment.
#[inline(never)]
fn blep(phase: f32, step: f32) -> f32 {
    if phase < step {
        let at = phase / step;
        at + at - at * at - 1.0
    } else if phase > 1.0 - step {
        let at = (phase - 1.0) / step;
        at * at + at + at + 1.0
    } else {
        0.0
    }
}

/// From a triangle (`shape` 0) over a saw (0.5) to a pulse (1) of this width, -1 to 1.
fn wave(phase: f32, step: f32, shape: f32, width: f32) -> f32 {
    let width = width.clamp(2.0 * step, 1.0 - 2.0 * step);
    let pulse = (shape - 0.5).max(0.0) * 2.0;
    let triangle = (1.0 - shape * 2.0).max(0.0);
    let square = if phase < width { 0.0 } else { 1.0 };
    let slopes = if phase < width {
        phase / width
    } else {
        1.0 - (phase - width) / (1.0 - width)
    };
    let mut value = phase + (square - phase) * pulse + (slopes - phase) * triangle;
    // Its steps: down where it starts over, and up where the pulse does.
    value -= 0.5 * (1.0 - triangle) * blep(phase, step);
    value += 0.5 * pulse * blep(fraction(phase + 1.0 - width), step);
    2.0 * value - 1.0
}

/// The shape and the pulse width that a knob of the analog model gives.
fn shape_of(knob: f32) -> (f32, f32) {
    let width = (0.5 + (knob - 0.66) * 1.4).clamp(0.5, 0.99);
    ((knob * 1.5).min(1.0), width)
}

/// Semitones between the two oscillators, which stay a while at each of the good intervals.
fn detuning(knob: f32) -> f32 {
    let turned = (2.05 * knob - 1.025).clamp(-1.0, 1.0);
    let along = libm::fabsf(turned) * 3.9999;
    let at = (along as usize).min(3);
    let squash = |value: f32| value * value * (3.0 - 2.0 * value);
    let share = squash(squash(along - at as f32));
    let away = INTERVALS[at] + (INTERVALS[at + 1] - INTERVALS[at]) * share;
    away * turned.signum()
}

/// How much of an effect is left for a note this high, so that it doesn't alias.
fn tame(step: f32, harmonics: f32, order: f32) -> f32 {
    let most = 0.5 / order;
    let left = (1.0 - (step * harmonics - most) / (0.5 - most)).clamp(0.0, 1.0);
    left * left * left
}

/// How loud each harmonic is, together 1.
fn amplitudes(knobs: &Knobs, out: &mut [f32]) {
    let bumps = 16.0 * knobs.harmonics * knobs.harmonics;
    let narrow = (1.0 - 0.6 * knobs.harmonics) * knobs.morph;
    let slope = 0.01 + 1.99 * narrow * narrow * narrow;
    let last = out.len() as f32 - 1.0;
    let margin = (1.0 / slope - 1.0) / (1.0 + bumps);
    let center = knobs.timbre * (last + margin) - 0.5 * margin;
    let mut sum = 0.001;
    for (number, gain) in out.iter_mut().enumerate() {
        let order = libm::fabsf(number as f32 - center) * slope;
        let near = (1.0 - order).max(0.0) * 2.0;
        let bumped = near * near * (1.0 + sine(0.25 + order * bumps));
        let squared = bumped * bumped;
        *gain = squared * squared;
        sum += *gain;
    }
    out.iter_mut().for_each(|gain| *gain /= sum);
}

impl Notes {
    /// All zeros, as the engine is made.
    pub(super) const NEW: Self = Self {
        phases: [0.0; 3],
        held: 0.0,
        random: 0,
    };

    /// For a new note. The noise goes on where it was, so that no two sound the same.
    pub(super) fn begin(&mut self) {
        *self = Self {
            random: self.random,
            ..Self::NEW
        };
    }

    /// The next moments of a note. `step` is from [`crate::wavetable::speed`], and `moved` is
    /// added to the timbre.
    #[inline(never)]
    pub(super) fn render(
        &mut self,
        own: &[u16; OWN],
        (step, moved): (u64, f32),
        out: &mut [[f32; 2]],
    ) {
        let step = (step as f32 / 4_294_967_296.0).clamp(0.000_01, 0.25);
        let knobs = Knobs {
            harmonics: part(own[HARMONICS]),
            timbre: (part(own[TIMBRE]) + moved).clamp(0.0, 1.0),
            morph: part(own[MORPH]),
        };
        let aux = part(own[AUX]);
        let put = |(moment, (main, other)): (&mut [f32; 2], (f32, f32))| {
            *moment = [main + (other - main) * aux; 2];
        };
        match own[MODEL] {
            0 => self.analog(&knobs, step, put, out),
            1 => self.shaper(&knobs, step, put, out),
            2 => self.fm(&knobs, step, put, out),
            3 => self.formants(&knobs, step, put, out),
            4 => self.additive(&knobs, step, put, out),
            _ => self.noise(&knobs, step, put, out),
        }
    }

    /// Where an oscillator is now, and moved on.
    fn turn(&mut self, number: usize, step: f32) -> f32 {
        let phase = self.phases[number];
        self.phases[number] = fraction(phase + step);
        phase
    }

    fn analog(&mut self, knobs: &Knobs, step: f32, mut put: impl Put, out: &mut [[f32; 2]]) {
        let other = (step * two_to(detuning(knobs.harmonics) / 12.0)).min(0.25);
        let synced = two_to(knobs.harmonics * 4.0);
        let (first_shape, first_width) = shape_of(knobs.timbre);
        let (second_shape, second_width) = shape_of(knobs.morph);
        for moment in out {
            let phase = self.turn(0, step);
            let first = wave(phase, step, first_shape, first_width);
            let second = wave(self.turn(1, other), other, second_shape, second_width);
            let slave_step = (step * synced).min(0.25);
            let slave = wave(
                fraction(phase * synced),
                slave_step,
                second_shape,
                second_width,
            );
            put((moment, (0.35 * (first + second), 0.35 * (first + slave))));
        }
    }

    fn shaper(&mut self, knobs: &Knobs, step: f32, mut put: impl Put, out: &mut [[f32; 2]]) {
        let width = (knobs.morph * 0.45 + 0.5).min(1.0 - 2.0 * step);
        let slope = 3.0 + libm::fabsf(knobs.morph - 0.5) * 5.0;
        let bend = libm::fabsf(knobs.harmonics - 0.5) * 2.0 * tame(step, slope, 16.0);
        let folds = knobs.timbre * tame(step, slope * (3.0 + bend * 5.0), 12.0);
        let gain = 0.25 + 1.75 * folds;
        let overtones = knobs.timbre * (2.0 - knobs.timbre);
        for moment in out {
            let phase = self.turn(0, step);
            let ramp = if phase < width {
                2.0 * phase / width - 1.0
            } else {
                1.0 - 2.0 * (phase - width) / (1.0 - width)
            };
            // Above the middle the slopes get rounder, below it pointed.
            let shaped = if knobs.harmonics >= 0.5 {
                let drive = 8.0 * bend;
                ramp * (1.0 + drive) / (1.0 + drive * libm::fabsf(ramp))
            } else {
                ramp + (ramp * ramp * ramp - ramp) * bend
            };
            let pure = sine(0.25 * ramp);
            let second = sine(shaped * gain * 1.5 + 0.25);
            put((
                moment,
                (
                    0.6 * sine(shaped * gain),
                    0.6 * (pure + (second - pure) * overtones),
                ),
            ));
        }
    }

    fn fm(&mut self, knobs: &Knobs, step: f32, mut put: impl Put, out: &mut [[f32; 2]]) {
        // Nearest, so that the middle of the knob is an octave up.
        let ratio = RATIOS[(knobs.harmonics * 15.0 + 0.5) as usize];
        let modulator = (step * two_to(ratio / 12.0)).min(0.5);
        // Less for high notes, or it aliases: from 520 Hz up, none left at 5 kHz.
        let taming = (1.0 - (modulator - 0.011) * 10.0).clamp(0.0, 1.0);
        let amount = 2.0 * knobs.timbre * knobs.timbre * taming * taming;
        let feedback = 2.0 * knobs.morph - 1.0;
        let own = 0.25 * feedback.max(0.0) * feedback;
        let pitch = 0.5 * feedback.min(0.0) * feedback;
        for moment in out {
            let mut sum = (0.0, 0.0);
            // Twice as often as needed, and the mean of both.
            for _ in 0..2 {
                let turned = modulator * 0.5 * (1.0 + self.held * pitch);
                let wobble = sine(self.turn(1, turned.max(0.0)) + own * self.held);
                let carrier = sine(self.turn(0, step * 0.5) + amount * wobble);
                let sub = sine(self.turn(2, step * 0.25) + amount * carrier * 0.25);
                self.held += 0.1 * (carrier - self.held);
                sum = (sum.0 + carrier, sum.1 + sub);
            }
            put((moment, (0.3 * sum.0, 0.3 * sum.1)));
        }
    }

    /// Bursts of a sine at a fixed pitch, once each turn of the note.
    fn formants(&mut self, knobs: &Knobs, step: f32, mut put: impl Put, out: &mut [[f32; 2]]) {
        let formant = (FORMANT * two_to(7.0 * knobs.timbre)).min(0.45);
        let apart = two_to(4.0 * knobs.harmonics - 2.0);
        let count = formant / step;
        // How much of each turn the burst takes, and how late in it the loudest is.
        let skew = 0.05 + 0.9 * knobs.morph;
        for moment in out {
            let phase = self.turn(0, step);
            let along = if phase < skew {
                0.5 * phase / skew
            } else {
                0.5 + 0.5 * (phase - skew) / (1.0 - skew)
            };
            let window = 0.5 - 0.5 * sine(along + 0.25);
            let one = sine(phase * count);
            let two = sine(phase * count * apart);
            put((moment, (0.35 * window * (one + two), 0.6 * window * one)));
        }
    }

    fn additive(&mut self, knobs: &Knobs, step: f32, mut put: impl Put, out: &mut [[f32; 2]]) {
        let mut loud = [0.0; PARTIALS];
        amplitudes(knobs, &mut loud);
        let mut organ = [0.0; 8];
        amplitudes(knobs, &mut organ);
        // None above half the rate.
        let most = ((0.45 / step) as usize).min(PARTIALS);
        for moment in out {
            let phase = self.turn(0, step);
            let twice = 2.0 * sine(phase + 0.25);
            // Each harmonic from the two before it.
            let (mut before, mut this) = (0.0, sine(phase));
            let mut sum = (0.0, 0.0);
            let mut next_organ = 0;
            for (number, gain) in loud[..most].iter().enumerate() {
                sum.0 += this * gain;
                if ORGAN.get(next_organ) == Some(&number) {
                    sum.1 += this * organ[next_organ];
                    next_organ += 1;
                }
                (before, this) = (this, twice * this - before);
            }
            put((moment, (0.7 * sum.0, 0.7 * sum.1)));
        }
    }

    /// Noise that changes at a rate of its own, through a filter at the note.
    fn noise(&mut self, knobs: &Knobs, step: f32, mut put: impl Put, out: &mut [[f32; 2]]) {
        // From 2 Hz to 50 kHz.
        let clock = (0.000_043 * two_to(14.6 * knobs.timbre)).min(1.0);
        let white = (4.0 * (clock - 0.25)).clamp(0.0, 1.0);
        let turns = step.min(0.22);
        // The tangent of half a turn's worth, for the filter.
        let pull = sine(0.5 * turns) / sine(0.5 * turns + 0.25);
        let sharp = 0.5 * two_to(10.0 * knobs.morph);
        let damping = 1.0 / sharp;
        let share = 1.0 / (1.0 + damping * pull + pull * pull);
        let level = 0.3 / libm::sqrtf((0.5 + sharp) * 40.0 * turns).max(0.3);
        // Nothing comes out of 0.
        if self.random == 0 {
            self.random = 0x2545_F491;
        }
        for moment in out {
            self.random ^= self.random << 13;
            self.random ^= self.random >> 17;
            self.random ^= self.random << 5;
            let fresh = self.random as i32 as f32 / 2_147_483_648.0;
            self.phases[0] += clock;
            if self.phases[0] >= 1.0 {
                self.phases[0] -= 1.0;
                self.held = fresh;
            }
            let input = (self.held + (fresh - self.held) * white) * level;
            let [_, first, second] = &mut self.phases;
            let high = (input - (damping + pull) * *first - *second) * share;
            let band = pull * high + *first;
            *first = pull * high + band;
            let low = pull * band + *second;
            *second = pull * band + low;
            // Low pass over to high pass.
            let mixed = low + (high - low) * knobs.harmonics;
            // Loud only for a moment, when it rings at its sharpest.
            put((moment, (mixed.clamp(-1.0, 1.0), band.clamp(-1.0, 1.0))));
        }
    }
}

/// What takes a moment's two outputs.
trait Put: FnMut((&mut [f32; 2], (f32, f32))) {}
impl<Function: FnMut((&mut [f32; 2], (f32, f32)))> Put for Function {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instrument::{usual, MODELS};
    use crate::project::PLAITS;
    use crate::wavetable::speed;

    fn sound(own: &[u16; OWN], key: f32, moments: usize) -> std::vec::Vec<f32> {
        let mut notes = Notes::NEW;
        let mut out = std::vec![[0.0; 2]; moments];
        for part in out.chunks_mut(64) {
            notes.render(own, (speed(key), 0.0), part);
        }
        out.iter().map(|sides| sides[0]).collect()
    }

    #[test]
    fn every_model_stays_finite_and_within_full_scale() {
        for model in 0..MODELS.len() as u16 {
            for corner in 0..16u16 {
                for key in [12.0, 60.0, 127.0] {
                    let mut own = usual(PLAITS);
                    own[MODEL] = model;
                    let at = |bit: u16| if corner & bit == 0 { 0 } else { 100 };
                    (own[HARMONICS], own[TIMBRE]) = (at(1), at(2));
                    (own[MORPH], own[AUX]) = (at(4), at(8));
                    let out = sound(&own, key, 4_800);
                    let loudest = out.iter().fold(0.0f32, |most, value| most.max(value.abs()));
                    assert!(
                        out.iter().all(|value| value.is_finite()) && loudest <= 1.2,
                        "model {model}, corner {corner}, key {key}: {loudest}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_model_is_heard_as_a_new_track_has_it() {
        for model in 0..MODELS.len() as u16 {
            let mut own = usual(PLAITS);
            own[MODEL] = model;
            let out = sound(&own, 60.0, 4_800);
            let energy: f32 = out.iter().map(|value| value * value).sum();
            assert!(energy / 4_800.0 > 0.001, "model {model}: {energy}");
        }
    }

    /// Harmonics once started at 30, which tuned the analog model's second oscillator a
    /// major seventh away from the note.
    #[test]
    fn a_new_track_plays_its_note_in_every_pitched_model() {
        for model in 0..5 {
            let mut own = usual(PLAITS);
            own[MODEL] = model;
            assert!(repeats(&own), "{}", MODELS[usize::from(model)]);
        }
    }

    /// Does the sound come round again 100 periods of 440 Hz later?
    fn repeats(own: &[u16; OWN]) -> bool {
        // 440 Hz is 1100 periods in 2.5 s.
        let out = sound(own, 69.0, 24_000);
        let period = 48_000.0 / 440.0;
        let later = (period * 100.0f32).round() as usize;
        let differs: f32 = (1_000..5_000)
            .map(|n| (out[n] - out[n + later]).abs())
            .sum();
        let loud: f32 = (1_000..5_000).map(|n| out[n].abs()).sum();
        differs < 0.15 * loud
    }

    /// The pitched models repeat once each period of their note.
    #[test]
    fn the_pitched_models_are_in_tune() {
        // Model, harmonics, timbre, morph.
        for knobs in [
            [0, 50, 50, 50],
            [1, 50, 30, 50],
            [2, 20, 30, 50],
            [3, 50, 50, 50],
            [4, 0, 0, 50],
        ] {
            let mut own = usual(PLAITS);
            (own[MODEL], own[HARMONICS]) = (knobs[0], knobs[1]);
            (own[TIMBRE], own[MORPH]) = (knobs[2], knobs[3]);
            assert!(repeats(&own), "{knobs:?}");
        }
    }
}
