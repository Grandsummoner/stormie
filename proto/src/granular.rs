//! A note as a cloud of short, overlapping grains of a sample.
//!
//! How a grain's window is made, when the next one starts, how it is panned and how the cloud
//! is kept equally loud are ported from the grain player of Mutable Instruments Clouds
//! (<https://github.com/pichenettes/eurorack>, `clouds/dsp/grain.h` and
//! `clouds/dsp/granular_sample_player.h`), which comes with this notice:
//!
//! Copyright 2014 Emilie Gillet.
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
//! Ours: the grains read a loaded sample and not a running recording, each held note has a
//! cloud of its own, and they start regularly, with the jitter shaking when and where.

use crate::instrument::*;
use crate::project::OWN;

/// Grains at once, of all notes together. When they run out a cloud gets thinner.
pub const GRAINS: usize = 48;
/// The most that one note aims for.
const THICKEST: f32 = 16.0;
/// Not even the thinnest cloud has less than this much of a grain at a time.
const THINNEST: f32 = 0.2;
/// The shortest and the longest grain, in moments at 48 kHz.
const SHORTEST: f32 = 480.0;
const LONGEST: f32 = 48_000.0;
/// Full jitter takes a grain from up to this many moments away.
const FARTHEST: f32 = 48_000.0;
/// Voices count from 1 here, so that all zeros is a good start.
const NOBODY: u8 = 0;
const SEED: u32 = 0x1357_9BDF;

/// The sample that grains are taken from.
pub struct Buffer<'a> {
    pub data: &'a [i16],
    pub channels: usize,
    /// Moments, all of them in `data`.
    pub frames: u32,
    /// Its moments in one of ours, when it is played as it is.
    pub rate: f32,
}

#[derive(Debug, Clone, Copy)]
struct Grain {
    /// The voice whose note it belongs to, plus one, or [`NOBODY`].
    voice: u8,
    /// Moments until it starts.
    delay: u8,
    /// Moment in the sample, in 2^32nds.
    at: u64,
    step: u64,
    /// The window goes from 0 to 2, up and down again.
    phase: f32,
    phase_step: f32,
    smoothness: f32,
    slope: f32,
    gain: [f32; 2],
}

const NONE: Grain = Grain {
    voice: NOBODY,
    delay: 0,
    at: 0,
    step: 0,
    phase: 0.0,
    phase_step: 0.0,
    smoothness: 0.0,
    slope: 0.0,
    gain: [0.0; 2],
};

/// What a note remembers about its cloud.
#[derive(Debug, Clone, Copy)]
struct Note {
    /// Moments until the next grain.
    until: f32,
    /// Moments since it started, for a position that moves.
    played: u32,
    /// How many grains there are, and what evens out their loudness, both smoothed.
    grains: f32,
    gain: f32,
}

const FRESH: Note = Note {
    until: 0.0,
    played: 0,
    grains: 0.0,
    gain: 0.0,
};

#[cfg_attr(test, derive(Debug))]
pub struct Clouds<const VOICES: usize> {
    grains: [Grain; GRAINS],
    notes: [Note; VOICES],
    random: u32,
}

/// How long a grain is at this setting, in moments at 48 kHz.
fn length(percent: u16) -> f32 {
    let part = f32::from(percent.min(100)) / 100.0;
    SHORTEST * libm::powf(LONGEST / SHORTEST, part)
}

/// How long a grain is at this setting, in milliseconds.
pub fn milliseconds(percent: u16) -> u32 {
    (length(percent) / 48.0 + 0.5) as u32
}

fn share(own: &[u16; OWN], setting: usize) -> f32 {
    f32::from(own[setting].min(100)) / 100.0
}

impl<const VOICES: usize> Clouds<VOICES> {
    pub const NEW: Self = Self {
        grains: [NONE; GRAINS],
        notes: [FRESH; VOICES],
        random: 0,
    };

    /// A new note on this voice: the grains of the one before go.
    pub fn begin(&mut self, voice: usize) {
        self.notes[voice] = FRESH;
        self.end(voice);
    }

    /// This voice's note is over. Its grains are free for others.
    pub fn end(&mut self, voice: usize) {
        for grain in &mut self.grains {
            if usize::from(grain.voice) == voice + 1 {
                grain.voice = NOBODY;
            }
        }
    }

    /// Every note is over.
    pub fn clear(&mut self) {
        for grain in &mut self.grains {
            grain.voice = NOBODY;
        }
    }

    /// How many grains are sounding.
    pub fn count(&self) -> usize {
        self.grains
            .iter()
            .filter(|grain| grain.voice != NOBODY)
            .count()
    }

    /// -1 to 1.
    fn chance(&mut self) -> f32 {
        if self.random == 0 {
            self.random = SEED;
        }
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.random as i32 as f32 / 2_147_483_648.0
    }

    /// The next moments of a note. `step` is how fast its grains go through the sample, in
    /// 2^32nds of its moments.
    pub fn render(
        &mut self,
        voice: usize,
        buffer: &Buffer,
        own: &[u16; OWN],
        step: u64,
        out: &mut [[f32; 2]],
    ) {
        let density = share(own, DENSITY);
        let overlap = density * density * density;
        let wanted = (THICKEST * overlap).max(THINNEST);
        let size = length(own[GRAIN_SIZE]);
        let apart = (size / wanted).max(1.0);
        let jitter = share(own, JITTER);
        let mut until = self.notes[voice].until;
        while until < out.len() as f32 {
            self.seed(voice, buffer, own, (step, size), until as u8);
            until += apart * (1.0 + 0.8 * jitter * self.chance());
        }
        self.notes[voice].until = until - out.len() as f32;
        self.notes[voice].played = self.notes[voice].played.wrapping_add(out.len() as u32);

        let mut sounding = 0;
        for grain in &mut self.grains {
            if usize::from(grain.voice) == voice + 1 {
                sounding += 1;
                if buffer.channels == 2 {
                    grain.add::<true>(buffer, out);
                } else {
                    grain.add::<false>(buffer, out);
                }
            }
        }

        // The more grains lie over each other, the quieter each. A smooth window lets less
        // of them through.
        let note = &mut self.notes[voice];
        let target = sounding as f32;
        note.grains += (target - note.grains) * if target > note.grains { 0.9 } else { 0.2 };
        let thinned = if note.grains > 2.0 {
            1.0 / libm::sqrtf(note.grains - 1.0)
        } else {
            1.0
        };
        let window = 1.0 + share(own, WINDOW).min(0.5) * 2.0;
        let target = thinned * (1.0 + (window - 1.0) * density);
        if note.gain == 0.0 {
            note.gain = target;
        }
        let slope = (target - note.gain) * 0.25 / out.len().max(1) as f32;
        for moment in out {
            note.gain += slope;
            *moment = moment.map(|side| side * note.gain);
        }
    }

    /// Start a grain, if one is free.
    fn seed(
        &mut self,
        voice: usize,
        buffer: &Buffer,
        own: &[u16; OWN],
        (step, size): (u64, f32),
        delay: u8,
    ) {
        let (shift, side) = (self.chance(), self.chance());
        let played = self.notes[voice].played;
        let Some(grain) = self.grains.iter_mut().find(|grain| grain.voice == NOBODY) else {
            return;
        };
        let frames = buffer.frames as f32;
        let speed = step as f32 / 4_294_967_296.0;
        // Never more than the sample has, however fast it goes.
        let size = size.min(frames * 0.9 / speed.max(0.001)).max(16.0);
        let free = (frames - size * speed - 2.0).max(0.0);
        let mut from = f32::from(own[POSITION].min(1000)) / 1000.0 * free;
        if own[MOVES] != 0 && free > 0.0 {
            from = libm::fmodf(from + played as f32 * buffer.rate, free);
        }
        let jitter = share(own, JITTER);
        let from = from + shift * jitter * jitter * FARTHEST * buffer.rate;
        let from = from.clamp(0.0, free);

        let pan = 0.5 + 0.5 * side * share(own, GRAIN_SPREAD);
        let gain = if buffer.channels == 2 {
            [(2.0 * (1.0 - pan)).min(1.0), (2.0 * pan).min(1.0)]
        } else {
            // Equally loud wherever it is, and at full in the middle.
            [1.0 - pan, pan].map(|part| libm::sqrtf(2.0 * part))
        };
        let window = share(own, WINDOW);
        let (smoothness, slope) = if window >= 0.5 {
            ((window - 0.5) * 2.0, 1.0)
        } else {
            (0.0, 0.5 / (window + 0.01))
        };
        *grain = Grain {
            voice: voice as u8 + 1,
            delay,
            at: (from as u64) << 32,
            step,
            phase: 0.0,
            phase_step: 2.0 / size,
            smoothness,
            slope: slope.max(1.0),
            gain,
        };
    }
}

impl Grain {
    #[inline(always)]
    fn add<const STEREO: bool>(&mut self, buffer: &Buffer, out: &mut [[f32; 2]]) {
        let wait = usize::from(self.delay).min(out.len());
        self.delay -= wait as u8;
        let (mut at, mut phase) = (self.at, self.phase);
        let [left_gain, right_gain] = self.gain.map(|gain| gain / 32768.0);
        let last = buffer.frames.saturating_sub(2) as usize;
        for moment in &mut out[wait..] {
            if phase >= 2.0 {
                self.voice = NOBODY;
                break;
            }
            let up = if phase >= 1.0 { 2.0 - phase } else { phase };
            let flat = (up * self.slope).min(1.0);
            // A bell, for the smoother windows.
            let bell = up * up * (3.0 - 2.0 * up);
            let window = flat + self.smoothness * (bell - flat);
            phase += self.phase_step;

            let whole = ((at >> 32) as usize).min(last);
            let part = at as u32 as f32 * (1.0 / 4_294_967_296.0);
            at += self.step;
            let between = |from: i16, to: i16| {
                let from = f32::from(from);
                (from + (f32::from(to) - from) * part) * window
            };
            if STEREO {
                let Some(&[l0, r0, l1, r1]) = buffer.data[whole * 2..].first_chunk() else {
                    break;
                };
                let (left, right) = (between(l0, l1), between(r0, r1));
                moment[0] += left * left_gain + right * (1.0 / 32768.0 - right_gain);
                moment[1] += right * right_gain + left * (1.0 / 32768.0 - left_gain);
            } else {
                let Some(&[from, to]) = buffer.data[whole..].first_chunk() else {
                    break;
                };
                let value = between(from, to);
                moment[0] += value * left_gain;
                moment[1] += value * right_gain;
            }
        }
        (self.at, self.phase) = (at, phase);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::GRANULAR;

    const PLAIN: u64 = 1 << 32;

    fn sine(frames: usize) -> Vec<i16> {
        let wave = |n: usize| libm::sinf(n as f32 * 0.05) * 20_000.0;
        (0..frames).map(|n| wave(n) as i16).collect()
    }

    /// The loudest of the left and the right side over a second.
    fn second(own: &[u16; OWN], data: &[i16], step: u64) -> ([f32; 2], usize) {
        let buffer = Buffer {
            data,
            channels: 1,
            frames: data.len() as u32,
            rate: 1.0,
        };
        let mut clouds = Clouds::<4>::NEW;
        clouds.begin(1);
        let (mut loudest, mut most) = ([0.0f32; 2], 0);
        for _ in 0..1500 {
            let mut out = [[0.0; 2]; 32];
            clouds.render(1, &buffer, own, step, &mut out);
            most = most.max(clouds.count());
            for moment in out {
                assert!(moment.iter().all(|side| side.is_finite()));
                loudest = [0, 1].map(|side| loudest[side].max(moment[side].abs()));
            }
        }
        (loudest, most)
    }

    #[test]
    fn clouds_of_every_kind_stay_within_reason() {
        let data = sine(96_000);
        for size in [0, 50, 100] {
            for density in [0, 50, 100] {
                for window in [0, 40, 100] {
                    let mut own = usual(GRANULAR);
                    (own[GRAIN_SIZE], own[DENSITY], own[WINDOW]) = (size, density, window);
                    let (loudest, most) = second(&own, &data, PLAIN);
                    assert!(loudest[0] > 0.1, "{size} {density} {window}: {loudest:?}");
                    assert!(loudest[0] < 4.0, "{size} {density} {window}: {loudest:?}");
                    assert!(most <= GRAINS);
                }
            }
        }
    }

    #[test]
    fn a_thicker_cloud_has_more_grains() {
        let data = sine(96_000);
        let most = |density| {
            let mut own = usual(GRANULAR);
            own[DENSITY] = density;
            second(&own, &data, PLAIN).1
        };
        assert!(most(10) <= 2);
        assert!((14..=20).contains(&most(100)), "{}", most(100));
    }

    #[test]
    fn a_grain_never_leaves_the_sample() {
        // Shorter than a grain, and played four octaves up: it must not read past the end.
        for frames in [2, 50, 3000] {
            let data = sine(frames);
            let mut own = usual(GRANULAR);
            (own[POSITION], own[GRAIN_SIZE], own[JITTER]) = (1000, 100, 100);
            own[MOVES] = 1;
            second(&own, &data, 16 * PLAIN);
        }
    }

    #[test]
    fn spread_pans_the_grains() {
        let data = sine(96_000);
        let sides = |spread| {
            let mut own = usual(GRANULAR);
            own[GRAIN_SPREAD] = spread;
            let buffer = Buffer {
                data: &data,
                channels: 1,
                frames: 96_000,
                rate: 1.0,
            };
            let mut clouds = Clouds::<1>::NEW;
            let mut apart = 0.0;
            for _ in 0..200 {
                let mut out = [[0.0f32; 2]; 32];
                clouds.render(0, &buffer, &own, PLAIN, &mut out);
                apart += out
                    .iter()
                    .map(|sides| (sides[0] - sides[1]).abs())
                    .sum::<f32>();
            }
            apart
        };
        assert!(sides(0) < 0.001);
        assert!(sides(100) > 10.0);
    }

    #[test]
    fn a_new_note_takes_the_old_ones_grains() {
        let data = sine(96_000);
        let own = usual(GRANULAR);
        let buffer = Buffer {
            data: &data,
            channels: 1,
            frames: 96_000,
            rate: 1.0,
        };
        let mut clouds = Clouds::<2>::NEW;
        for _ in 0..50 {
            clouds.render(0, &buffer, &own, PLAIN, &mut [[0.0; 2]; 32]);
        }
        assert!(clouds.count() > 0);
        clouds.begin(0);
        assert_eq!(clouds.count(), 0);
    }
}
