//! A struck string, plate or tube: the resonator of Mutable Instruments Rings (#173).
//!
//! The resonator of modes, the strings, the strike that starts them and the notes of the
//! sympathetic strings are ported from Rings, and the filters and delay lines they use from
//! stmlib (<https://github.com/pichenettes/eurorack>, `rings/dsp/` and `stmlib/dsp/`), which
//! come with this notice:
//!
//! Copyright 2015 Emilie Gillet.
//!
//! Author: Emilie Gillet (emilie.o.gillet@gmail.com)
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
//!
//! Ours: three of its models, always struck by itself and never from an input. A note at a
//! time is one channel, what Rings gives for one of several notes. The modes and the strings
//! work a piece of sound at a time, and the tables are sums here.

use crate::instrument::{BRIGHTNESS, DAMPING, MODEL, POSITION_OF_STRIKE, STRUCTURE};
use crate::modulation::sine;
use crate::project::OWN;

/// Notes that ring at once, of all resonator tracks together, as on Rings. One more takes the
/// oldest one's place.
pub const NOTES: usize = 4;
/// The longest piece of sound that [`Rings::render`] makes.
pub const PIECE: usize = 32;
/// Modes of a plate or tube. Rings has 60 for one note, and 12 for each of four.
const MODES: usize = 32;
/// Values of a string's delay line, which sets the lowest note: 24 Hz.
const LINE: usize = 2048;
/// And of the delay that stretches the partials of one.
const STIFF: usize = 1024;
/// And of the comb that shapes a strike.
const COMB: usize = 256;
/// Strings of a note with sympathetic strings.
const STRINGS: usize = 2;
const NOTE_MEMORY: usize = STRINGS * LINE + STIFF + COMB;
/// Values of the big memory that [`Rings::set_memory`] is given.
pub const MEMORY: usize = NOTES * NOTE_MEMORY;

/// Modes, as a plate or a tube has.
pub const MODAL: u16 = 0;
/// A string with a second one that rings along.
pub const SYMPATHETIC: u16 = 1;
/// A string that is stiff, or whose bridge buzzes.
pub const STRING: u16 = 2;
/// The models' names, on the screen and in this order.
pub const MODELS: [&str; 3] = ["Plate", "Sympathetic", "String"];

const RATE: f32 = 48_000.0;
/// How loud each model is, as in Rings, and its limiter's own share.
const GAINS: [f32; 3] = [1.4 * 0.8, 1.0 * 0.8, 1.4 * 0.8];

/// The pitch of a key, in turns a moment, as 2^32nds.
pub fn speed(key: u8, tune: i16) -> u64 {
    let away = (f32::from(key) - 69.0 + f32::from(tune) / 100.0) / 12.0;
    let turns = 440.0 / RATE * libm::exp2f(away.clamp(-6.0, 5.0));
    (f64::from(turns) * 4_294_967_296.0) as u64
}

/// Semitones as a ratio.
fn ratio(semitones: f32) -> f32 {
    libm::exp2f(semitones / 12.0)
}

/// The knobs of a track, from 0 to 1.
#[derive(Debug, Clone, Copy)]
struct Patch {
    structure: f32,
    brightness: f32,
    damping: f32,
    position: f32,
}

impl Patch {
    fn of(own: &[u16; OWN]) -> Self {
        let part = |which: usize| f32::from(own[which].min(100)) / 100.0;
        Self {
            structure: part(STRUCTURE).min(0.9995),
            brightness: part(BRIGHTNESS),
            damping: part(DAMPING).min(0.9995),
            position: part(POSITION_OF_STRIKE).min(0.9995),
        }
    }
}

/// The settings of a state variable filter, from the cutoff's tangent and its quality.
#[derive(Debug, Clone, Copy)]
struct Svf {
    /// The cutoff's tangent, the damping, and one over what the two make.
    tan: f32,
    damping: f32,
    scale: f32,
}

impl Svf {
    fn new(tan: f32, quality: f32) -> Self {
        let damping = 1.0 / quality;
        Self {
            tan,
            damping,
            scale: 1.0 / (1.0 + damping * tan + tan * tan),
        }
    }

    /// The high, band and low pass of one moment.
    #[inline(always)]
    fn run(&self, [one, two]: &mut [f32; 2], x: f32) -> [f32; 3] {
        let high = (x - (self.damping + self.tan) * *one - *two) * self.scale;
        let band = self.tan * high + *one;
        *one = self.tan * high + band;
        let low = self.tan * band + *two;
        *two = self.tan * band + low;
        [high, band, low]
    }
}

/// A tangent of half turns, good for the whole range.
fn tangent(turns: f32) -> f32 {
    const PI: f32 = core::f32::consts::PI;
    let square = turns * turns * PI * PI;
    let series = 0.333_331_4
        + square * (0.133_392_4 + square * (0.053_374 + square * (0.002_9 + square * 0.009_517)));
    turns * PI * (1.0 + square * series)
}

/// The same, for frequencies below a sixth of the rate.
fn rough_tangent(turns: f32) -> f32 {
    turns * (core::f32::consts::PI + 11.584 * turns * turns)
}

/// What has died away is nothing, not ever smaller numbers, which are slow to work with.
#[inline]
fn settle(state: &mut [f32; 2]) {
    if libm::fabsf(state[0]) + libm::fabsf(state[1]) < 1e-15 {
        *state = [0.0; 2];
    }
}

/// What a string keeps.
#[derive(Debug, Clone, Copy)]
struct Wire {
    /// Turns a moment, which glides.
    frequency: f32,
    /// Its delay at the end of the last piece: only that one is eased to the next.
    delay: f32,
    write: u32,
    stiff_write: u32,
    /// The last two moments of the damping filter.
    past: [f32; 2],
    low: [f32; 2],
    /// The last input and output of the filter that takes the offset away.
    blocker: [f32; 2],
    noise: f32,
    bridge: f32,
}

impl Wire {
    const NONE: Self = Self {
        frequency: 0.0,
        delay: 0.0,
        write: 0,
        stiff_write: 0,
        past: [0.0; 2],
        low: [0.0; 2],
        blocker: [0.0; 2],
        noise: 0.0,
        bridge: 0.0,
    };
}

/// A delay line of a power of two, written backwards: a delay is added to where the next
/// value goes.
struct Line<'a> {
    values: &'a mut [f32],
    at: u32,
}

impl Line<'_> {
    #[inline(always)]
    fn get(&self, offset: u32) -> f32 {
        self.values[(self.at.wrapping_add(offset) as usize) & (self.values.len() - 1)]
    }

    #[inline(always)]
    fn write(&mut self, value: f32) {
        let mask = self.values.len() - 1;
        self.values[self.at as usize & mask] = value;
        self.at = (self.at.wrapping_sub(1)) & mask as u32;
    }

    #[inline(always)]
    fn read(&self, delay: f32) -> f32 {
        let whole = delay as u32;
        let part = delay - whole as f32;
        let (near, far) = (self.get(whole), self.get(whole + 1));
        near + (far - near) * part
    }

    /// The same along a smooth curve.
    #[inline(always)]
    fn read_smooth(&self, delay: f32) -> f32 {
        let whole = delay as u32;
        let part = delay - whole as f32;
        let before = self.get(whole.wrapping_sub(1));
        let (here, next) = (self.get(whole), self.get(whole + 1));
        let after = self.get(whole + 2);
        let slope = (next - before) * 0.5;
        let fall = here - next;
        let bend = slope + fall;
        let cube = bend + fall + (after - here) * 0.5;
        (((cube * part) - (bend + cube)) * part + slope) * part + here
    }

    #[inline(always)]
    fn allpass(&mut self, value: f32, delay: f32, gain: f32) -> f32 {
        let read = self.get(delay as u32);
        let write = value + gain * read;
        self.write(write);
        read - write * gain
    }
}

/// What a string is told, for a piece.
#[derive(Debug, Clone, Copy)]
struct Pluck {
    frequency: f32,
    /// How much of the way the frequency glides there in one piece.
    glide: f32,
    dispersion: f32,
    patch: Patch,
}

/// How a string's damping comes out of its knobs, for a piece.
struct Damping {
    loss: f32,
    brightness: f32,
    /// The cutoff of its low pass, in semitones above the string's note.
    cutoff: f32,
    low: f32,
}

fn damping_of(told: &Pluck, frequency: f32, delay: f32) -> Damping {
    let Patch {
        damping,
        brightness,
        ..
    } = told.patch;
    let slow = damping * (2.0 - damping);
    let fall = 0.07 * ratio(slow * 96.0) * RATE;
    let mut loss = ratio((-120.0 * delay / fall).max(-127.0));
    let mut bright = brightness * brightness;
    let mut cutoff = (24.0 + damping * damping * 48.0 + brightness * brightness * 24.0).min(84.0);
    let mut low = (frequency * ratio(cutoff)).min(0.499);
    // At the top of the knob it rings for good.
    if damping >= 0.95 {
        let part = 20.0 * (damping - 0.95);
        loss += part * (1.0 - loss);
        bright += part * (1.0 - bright);
        low += part * (0.4999 - low);
        cutoff += part * (128.0 - cutoff);
    }
    Damping {
        loss,
        brightness: bright,
        cutoff,
        low,
    }
}

/// How much shorter a delay must be, for what the low pass adds to it.
fn lag_of(cutoff: f32) -> f32 {
    let inverse = libm::exp2f(-cutoff / 12.0);
    let square = inverse * inverse;
    // The arc tangent of a small number, over half a turn.
    let angle = inverse * (1.0 - square * (1.0 / 3.0 - square * 0.2));
    1.0 - angle * core::f32::consts::FRAC_1_PI
}

/// How a stiff string's partials stretch, or how its bridge buzzes.
struct Stiffness {
    noise_filter: f32,
    stretch: f32,
    noise: f32,
    buzz: f32,
    curve: f32,
    gain: f32,
}

impl Stiffness {
    fn new(dispersion: f32, brightness: f32) -> Self {
        let noise = if dispersion > 0.75 {
            4.0 * (dispersion - 0.75)
        } else {
            0.0
        };
        let buzz = if dispersion < 0.0 { -dispersion } else { 0.0 };
        Self {
            noise_filter: ratio((brightness - 1.0) * 48.0),
            stretch: if dispersion <= 0.0 {
                0.0
            } else {
                dispersion * (2.0 - dispersion) * 0.475
            },
            noise: noise * noise * 0.025,
            buzz,
            curve: buzz * buzz * 0.01,
            gain: -0.618 * dispersion / (0.15 + libm::fabsf(dispersion)),
        }
    }
}

impl Wire {
    /// The string's next moment, out of its delay line and a stiff one's allpass.
    #[inline]
    fn stiff(
        &mut self,
        line: &Line,
        stiff: &mut Line,
        mut delay: f32,
        how: &Stiffness,
        random: &mut u32,
    ) -> f32 {
        let white = (2.0 * next_random(random) - 1.0) / (0.2 + how.noise_filter);
        self.noise += how.noise_filter * (white - self.noise);
        delay *= 1.0 + self.noise * how.noise - self.bridge * how.curve;
        let allpass = delay * how.stretch;
        let main = delay - allpass;
        let mut value = if allpass >= 4.0 && main >= 4.0 && allpass < (STIFF - 4) as f32 {
            stiff.allpass(line.read_smooth(main), allpass, how.gain)
        } else {
            line.read_smooth(delay.clamp(2.0, (LINE - 4) as f32))
        };
        let [before, last] = self.blocker;
        let steady = last * (1.0 - 20.0 / RATE) + value - before;
        self.blocker = [value, steady];
        value += how.buzz * (steady - value);
        let over = libm::fabsf(value) - 0.025;
        let side = if value > 0.0 { 1.0 } else { -1.5 };
        self.bridge = (libm::fabsf(over) + over) * side;
        value
    }

    /// Add a piece of this string to `main`, and of its pickup to `pickup`.
    fn run(
        &mut self,
        told: &Pluck,
        line: &mut [f32],
        stiff: Option<(&mut [f32], &mut u32)>,
        input: &[f32],
        (main, pickup): (&mut [f32], &mut [f32]),
    ) {
        let moments = input.len();
        self.frequency += told.glide * (told.frequency - self.frequency);
        let frequency = self.frequency.max(1.0 / (LINE - 4) as f32);
        let delay = (1.0 / frequency).clamp(4.0, (LINE - 4) as f32);
        let damping = damping_of(told, frequency, delay);
        let position = 0.5 - 0.98 * libm::fabsf(told.patch.position - 0.5);
        if self.delay == 0.0 {
            // Just plucked: nothing to come from.
            self.delay = delay;
        }
        let step = (delay - self.delay) / moments.max(1) as f32;
        let lag = lag_of(damping.cutoff);
        let (bright, loss) = (damping.brightness, damping.loss);
        let low = Svf::new(tangent(damping.low), 0.5);
        let how = Stiffness::new(told.dispersion, told.patch.brightness);
        let mut line = Line {
            values: line,
            at: self.write,
        };
        let mut stiff = stiff.map(|(values, random)| {
            let at = self.stiff_write;
            (Line { values, at }, random)
        });
        for (n, input) in input.iter().enumerate() {
            self.delay += step;
            let comb = self.delay * position;
            let short = (self.delay * lag - 1.0).max(1.0);
            let value = match &mut stiff {
                Some((stiff, random)) => self.stiff(&line, stiff, short, &how, random),
                None => line.read_smooth(short),
            } + input;
            let [last, before] = self.past;
            let damped =
                loss * ((1.0 + bright) * 0.5 * last + (1.0 - bright) * 0.25 * (value + before));
            self.past = [value, last];
            let [_, _, value] = low.run(&mut self.low, damped);
            line.write(value);
            main[n] += value;
            pickup[n] += line.read(comb);
        }
        self.write = line.at;
        if let Some((stiff, _)) = stiff {
            self.stiff_write = stiff.at;
        }
    }
}

fn next_random(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *state as f32 * (1.0 / 4_294_967_296.0)
}

/// The noise that plucks a string: what is left to make of it, and its comb.
#[derive(Debug, Clone, Copy)]
struct Burst {
    remaining: u32,
    period: f32,
    gain: f32,
    cutoff: f32,
    write: u32,
}

/// One note that rings.
#[derive(Debug, Clone, Copy)]
struct Note {
    /// The voice that plays it, plus one. 0 is none, but it may still ring.
    voice: u8,
    /// The track whose sound it holds, plus one. 0 is nothing.
    track: u8,
    model: u8,
    /// It was just struck.
    struck: bool,
    age: u32,
    modes: [[f32; 2]; MODES],
    /// The filter of what strikes it.
    exciter: [f32; 2],
    blocker: [f32; 2],
    burst: Burst,
    wires: [Wire; STRINGS],
    /// Where the slow sway of the second string's pickup is, 0 to 1.
    sway: f32,
    random: u32,
}

impl Note {
    const NONE: Self = Self {
        voice: 0,
        track: 0,
        model: 0,
        struck: false,
        age: 0,
        modes: [[0.0; 2]; MODES],
        exciter: [0.0; 2],
        blocker: [0.0; 2],
        burst: Burst {
            remaining: 0,
            period: 0.0,
            gain: 0.0,
            cutoff: 0.0,
            write: 0,
        },
        wires: [Wire::NONE; STRINGS],
        sway: 0.0,
        random: 0x21,
    };

    /// Ring the plate: its modes, the odd ones against the even ones, added to `out`.
    fn plate(&mut self, patch: Patch, frequency: f32, out: &mut [f32]) {
        let mut input = [0.0; PIECE];
        let input = &mut input[..out.len()];
        let cutoff = patch.brightness * (2.0 - patch.brightness);
        let cutoff = (frequency * ratio((cutoff - 0.5) * 96.0)).min(0.499);
        if self.struck {
            input[0] = 0.25 * ratio(cutoff * cutoff * 24.0) / cutoff.max(0.000_1);
        }
        let exciter = Svf::new(rough_tangent(cutoff), 1.5);
        for value in input.iter_mut() {
            *value = exciter.run(&mut self.exciter, *value)[2] * 0.125;
        }
        settle(&mut self.exciter);
        self.ring_modes(patch, frequency, input, out);
    }

    fn ring_modes(&mut self, patch: Patch, frequency: f32, input: &[f32], out: &mut [f32]) {
        let mut stiffness = stiffness(patch.structure);
        let mut quality = 500.0 * libm::powf(10.0, 4.0 * patch.damping);
        let mut narrow = 1.0 - patch.structure;
        narrow *= narrow;
        narrow *= narrow;
        narrow *= narrow;
        let brightness = patch.brightness * patch.brightness;
        let brightness = brightness * (1.0 - 0.2 * narrow);
        let mut loss = brightness * (2.0 - brightness) * 0.85 + 0.15;
        let loss_rate = patch.structure * (2.0 - patch.structure) * 0.1;
        // Where the plate is struck, as how much of each mode it gets.
        let (mut before, mut here, turn) = cosines(patch.position);
        let (mut harmonic, mut stretch) = (frequency, 1.0);
        for (n, mode) in self.modes.iter_mut().enumerate() {
            let partial = harmonic * stretch;
            if partial >= 0.49 {
                break;
            }
            let shape = here + 0.5;
            (before, here) = (here, turn * here - before);
            let square = partial * partial * 9.8696;
            let tan = partial
                * (core::f32::consts::PI
                    + square * core::f32::consts::PI * (0.326 + 0.1823 * square));
            let filter = Svf::new(tan, 1.0 + partial * quality);
            let amount = if n % 2 == 0 { shape } else { -shape };
            let [mut one, mut two] = *mode;
            for (value, out) in input.iter().zip(out.iter_mut()) {
                let mut state = [one, two];
                let [_, band, _] = filter.run(&mut state, *value);
                [one, two] = state;
                *out += amount * band;
            }
            *mode = [one, two];
            settle(mode);
            stretch += stiffness;
            // The partials don't fold back below nothing, and a few more fit at the top.
            stiffness *= if stiffness < 0.0 { 0.93 } else { 0.98 };
            loss += loss_rate * (1.0 - loss);
            harmonic += frequency;
            quality *= loss;
        }
    }

    /// The noise of a pluck, filtered and without an offset.
    fn pluck(&mut self, patch: Patch, frequency: f32, comb: &mut [f32], out: &mut [f32]) {
        if self.struck {
            let cutoff = patch.brightness * (2.0 - patch.brightness);
            let cutoff = (frequency * ratio((cutoff - 0.5) * 96.0)).min(0.499);
            let mut period = (patch.position * 0.9 + 0.05) / frequency;
            self.burst.remaining = period as u32;
            while period >= (COMB - 1) as f32 {
                period *= 0.5;
            }
            (self.burst.period, self.burst.gain) = (period, (1.0 - patch.position) * 0.8);
            self.burst.cutoff = (cutoff * 8.0).min(0.499);
        }
        let filter = Svf::new(rough_tangent(self.burst.cutoff), 1.0);
        let mut line = Line {
            values: comb,
            at: self.burst.write,
        };
        for value in out.iter_mut() {
            let mut noise = 0.0;
            if self.burst.remaining > 0 {
                noise = 2.0 * next_random(&mut self.random) - 1.0;
                self.burst.remaining -= 1;
            }
            noise += self.burst.gain * line.read(self.burst.period);
            line.write(noise);
            let low = filter.run(&mut self.exciter, noise)[2];
            let [before, last] = self.blocker;
            *value = last * (1.0 - 10.0 / RATE) + low - before;
            self.blocker = [low, *value];
        }
        self.burst.write = line.at;
    }

    /// Ring the strings, each against its pickup, added to `out`.
    fn strings(&mut self, patch: Patch, frequency: f32, memory: &mut [f32], out: &mut [f32]) {
        let moments = out.len();
        let (lines, rest) = memory.split_at_mut(STRINGS * LINE);
        let (stiff, comb) = rest.split_at_mut(STIFF);
        let mut noise = [0.0; PIECE];
        self.pluck(patch, frequency, comb, &mut noise[..moments]);
        let dispersion = if patch.structure < 0.24 {
            (patch.structure - 0.24) * 4.166
        } else if patch.structure > 0.26 {
            (patch.structure - 0.26) * 1.35135
        } else {
            0.0
        };
        let first = Pluck {
            frequency,
            glide: 1.0,
            dispersion,
            patch,
        };
        let (mut main, mut pickup) = ([0.0; PIECE], [0.0; PIECE]);
        let (main, pickup) = (&mut main[..moments], &mut pickup[..moments]);
        let (one, other) = lines.split_at_mut(LINE);
        if u16::from(self.model) == STRING {
            let stiff = Some((stiff, &mut self.random));
            self.wires[0].run(&first, one, stiff, &noise[..moments], (main, pickup));
        } else {
            self.wires[0].run(&first, one, None, &noise[..moments], (main, pickup));
            // The second string only rings because the first one does.
            let mut pushed = [0.0; PIECE];
            for (to, (main, pickup)) in pushed.iter_mut().zip(main.iter().zip(pickup.iter())) {
                *to = 0.1 * (main - pickup);
            }
            let second = self.second(patch, frequency, moments);
            self.wires[1].run(&second, other, None, &pushed[..moments], (main, pickup));
        }
        for (out, (main, pickup)) in out.iter_mut().zip(main.iter().zip(pickup.iter())) {
            *out += main - pickup;
        }
    }

    /// What the string that rings along is told.
    fn second(&mut self, patch: Patch, frequency: f32, moments: usize) -> Pluck {
        self.sway += moments as f32 * 0.2 / RATE;
        self.sway -= self.sway as u32 as f32;
        let sway = 0.5 + 0.5 * sine(self.sway);
        let mut brightness = patch.brightness;
        brightness *= 2.0 - brightness;
        brightness *= 2.0 - brightness;
        let damping = 0.7 + patch.damping * 0.27;
        let amount = (0.5 - libm::fabsf(0.5 - patch.position)) * 0.9;
        Pluck {
            frequency: frequency * ratio(interval(patch.structure)),
            glide: ratio((brightness - 1.0) * 36.0),
            dispersion: 0.0,
            patch: Patch {
                brightness,
                damping: damping + 0.5 * (0.95 - damping),
                position: patch.position + sway * amount,
                ..patch
            },
        }
    }
}

/// How far the second string is from the first, in semitones: the Structure knob goes from
/// two octaves down over fifths to two up, and sticks a little at each.
fn interval(structure: f32) -> f32 {
    const STEPS: [f32; 9] = [
        -24.0, -12.0, -7.019_55, 0.0, 7.019_55, 12.0, 19.019_55, 24.0, 24.0,
    ];
    let at = structure.clamp(0.0, 0.999) * 7.0;
    let whole = at as usize;
    let mut part = at - whole as f32;
    // Squashed towards the ends.
    let low = part < 0.5;
    part = if low { 2.0 * part } else { 2.0 - 2.0 * part };
    part *= part;
    part *= part;
    part *= part;
    part *= part;
    part = if low { 0.5 * part } else { 1.0 - 0.5 * part };
    STEPS[whole] + (STEPS[whole + 1] - STEPS[whole]) * part
}

/// How far apart the modes are, as Rings' table has it.
fn stiffness(structure: f32) -> f32 {
    if structure < 0.25 {
        (structure - 0.25) * 0.25
    } else if structure < 0.3 {
        0.0
    } else if structure < 0.9 {
        0.01 * libm::powf(10.0, (structure - 0.3) / 0.6 * 2.005) - 0.01
    } else if structure < 0.99 {
        let part = (structure - 0.9) / 0.1;
        // Its cosine of half turns.
        1.5 - 0.5 * sine(part * part * 0.5 + 0.25)
    } else {
        2.0
    }
}

/// How much each mode gets when struck here: a cosine of so many turns a mode, from the
/// first one on. The last value, this one and what turns one into the next.
fn cosines(position: f32) -> (f32, f32, f32) {
    let turn = 2.0 * sine(position + 0.25);
    (turn * 0.25, 0.5, turn)
}

/// The notes of all resonator tracks, and their memory.
#[cfg_attr(test, derive(Debug))]
pub struct Rings {
    notes: [Note; NOTES],
    struck: u32,
    /// [`MEMORY`] values of the big memory. Without it there is no sound.
    memory: Option<&'static mut [f32]>,
}

impl Rings {
    /// All zeros, as the engine is built in place.
    pub const NEW: Self = Self {
        notes: [Note {
            random: 0,
            ..Note::NONE
        }; NOTES],
        struck: 0,
        memory: None,
    };

    pub fn set_memory(&mut self, memory: &'static mut [f32]) {
        self.memory = Some(memory);
    }

    /// A voice starts a note of this track. `alone` if the track plays one note at a time.
    /// Returns the voice that loses its note to it, which has to stop.
    pub fn strike(&mut self, voice: usize, track: usize, alone: bool) -> Option<usize> {
        self.end(voice);
        let held = track as u8 + 1;
        let same = |note: &Note| alone && note.track == held;
        let notes = self.notes.iter().enumerate();
        // A track's own last note, then a free one, then the one struck longest ago.
        let (chosen, _) = notes.min_by_key(|(_, note)| (!same(note), note.voice != 0, note.age))?;
        self.struck = self.struck.wrapping_add(1);
        let note = &mut self.notes[chosen];
        let robbed = usize::from(note.voice).checked_sub(1);
        if note.track != held {
            // Another track's sound doesn't ring on in this one.
            (note.track, note.model) = (held, u8::MAX);
        }
        (note.voice, note.struck, note.age) = (voice as u8 + 1, true, self.struck);
        robbed
    }

    /// This voice is over. Its note is free for another.
    pub fn end(&mut self, voice: usize) {
        for note in &mut self.notes {
            if usize::from(note.voice) == voice + 1 {
                note.voice = 0;
            }
        }
    }

    /// Forget every note and what rings.
    pub fn clear(&mut self) {
        for note in &mut self.notes {
            (note.voice, note.track) = (0, 0);
        }
    }

    /// The next piece of this voice's note, at most [`PIECE`] long, `turns` of it a moment.
    pub fn render(&mut self, voice: usize, own: &[u16; OWN], turns: f32, out: &mut [[f32; 2]]) {
        out.fill([0.0; 2]);
        let found = self
            .notes
            .iter()
            .position(|note| usize::from(note.voice) == voice + 1);
        let (Some(number), Some(memory)) = (found, self.memory.as_deref_mut()) else {
            return;
        };
        let memory = &mut memory[number * NOTE_MEMORY..][..NOTE_MEMORY];
        let note = &mut self.notes[number];
        let model = own[MODEL].min(STRING) as u8;
        if note.model != model {
            let kept = *note;
            *note = Note {
                voice: kept.voice,
                track: kept.track,
                model,
                struck: kept.struck,
                age: kept.age,
                ..Note::NONE
            };
            memory.fill(0.0);
        }
        let patch = Patch::of(own);
        let frequency = turns.clamp(0.000_5, 0.24);
        let mut mono = [0.0; PIECE];
        let mono = &mut mono[..out.len()];
        if u16::from(model) == MODAL {
            note.plate(patch, frequency, mono);
        } else {
            note.strings(patch, frequency, memory, mono);
        }
        note.struck = false;
        let gain = GAINS[usize::from(model)];
        for (out, value) in out.iter_mut().zip(mono) {
            // A soft limit, as Rings' own.
            let x = (*value * gain).clamp(-3.0, 3.0);
            let soft = x * (27.0 + x * x) / (27.0 + 9.0 * x * x);
            // Rounding can put the very top a hair above one.
            *out = [soft.clamp(-1.0, 1.0); 2];
        }
    }
}

#[cfg(test)]
#[path = "rings_tests.rs"]
mod tests;
