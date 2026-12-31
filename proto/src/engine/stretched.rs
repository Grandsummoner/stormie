//! A loop played to the tempo without changing its pitch (#68).
//!
//! The sample is played in short grains at its own speed, each starting where the loop
//! should be by then, one fading into the next. Where exactly a grain starts is looked for
//! nearby: where it sounds most like the one before would have gone on.

use super::*;

/// Moments from one grain to the next, and how long one takes over from the one before.
const HOP: u32 = 1024;
/// How far from its place a grain is looked for, and in which steps.
const REACH: i64 = 256;
const REACH_STEP: i64 = 4;
/// The moments that are compared there.
const COMPARED: u32 = 32;
const COMPARE_STEP: u32 = 4;
/// Moments behind where the loop is that a grain may still read, which the card must leave
/// in the ring.
pub(super) const BACK: u32 = 4096;

#[derive(Debug, Clone, Copy)]
pub(super) struct Grains {
    /// Where the newer and the older grain read, counted as a streamed loop counts, in
    /// 2^32nds of a moment.
    new: u64,
    old: u64,
    /// Moments since the newer one started. [`Grains::FRESH`] before the first.
    into: u32,
}

impl Grains {
    pub const FRESH: u32 = u32::MAX;
    pub const NONE: Self = Self {
        new: 0,
        old: 0,
        into: Self::FRESH,
    };
}

/// The sample at a counted moment, going round its loop.
fn sample(playing: &Playing, at: u32) -> [f32; 2] {
    let stereo = playing.channels == 2;
    if playing.streamed() {
        return if stereo {
            playing.moment_streamed::<true>(at)
        } else {
            playing.moment_streamed::<false>(at)
        };
    }
    let at = in_file(at, true, playing.from, playing.to);
    if stereo {
        playing.blended::<true>(at, playing.values::<true>(playing.data, at as usize))
    } else {
        playing.blended::<false>(at, playing.values::<false>(playing.data, at as usize))
    }
}

fn between_two(playing: &Playing, position: u64) -> [f32; 2] {
    let at = (position >> 32) as u32;
    let part = position as u32 as f32 / 4_294_967_296.0;
    let (one, next) = (sample(playing, at), sample(playing, at + 1));
    [0, 1].map(|side| one[side] + (next[side] - one[side]) * part)
}

/// Values that the search reads: every place it may start at, and what is compared there.
const SEARCHED: usize = (2 * REACH as u32 / COMPARE_STEP + COMPARED) as usize;
// The places it looks at and the moments it compares are on the same grid.
const _: () = assert!(REACH_STEP == COMPARE_STEP as i64 && REACH % REACH_STEP == 0);

/// The moment near `near` from which the sample sounds most as it does from `like`.
///
/// The candidates and what is compared of each are all on one grid, so each value of it is
/// read once: reading them anew for every candidate took longer than the sound can wait.
fn best_start(playing: &Playing, near: u32, like: u32) -> u32 {
    let mut wanted = [0.0; COMPARED as usize];
    for (n, value) in wanted.iter_mut().enumerate() {
        *value = sample(playing, like + n as u32 * COMPARE_STEP)[0];
    }
    // Before it gets to its loop, `near` is earlier than `from`.
    let first = (i64::from(near) - REACH).max(i64::from(playing.from.min(near))) as u32;
    let places = (near + REACH as u32 - first) / COMPARE_STEP + 1;
    let mut heard = [0.0; SEARCHED];
    let heard = &mut heard[..(places + COMPARED - 1) as usize];
    for (n, value) in heard.iter_mut().enumerate() {
        *value = sample(playing, first + n as u32 * COMPARE_STEP)[0];
    }
    let apart = |values: &[f32]| {
        let both = wanted.iter().zip(values);
        both.fold(0.0, |sum, (wanted, value)| {
            sum + libm::fabsf(value - wanted)
        })
    };
    // Its own place wins unless another is better.
    let own = near - first;
    let mut best = if own.is_multiple_of(COMPARE_STEP) {
        (near, apart(&heard[(own / COMPARE_STEP) as usize..]))
    } else {
        // Close to the start of the file the grid starts there, and misses it.
        let mut values = [0.0; COMPARED as usize];
        for (n, value) in values.iter_mut().enumerate() {
            *value = sample(playing, near + n as u32 * COMPARE_STEP)[0];
        }
        (near, apart(&values))
    };
    for (n, values) in heard.windows(COMPARED as usize).enumerate() {
        let how = apart(values);
        if how < best.1 {
            best = (first + n as u32 * COMPARE_STEP, how);
        }
    }
    best.0
}

impl Voice {
    /// Where the loop should be goes on by `ratio` each moment, and the grains by the
    /// voice's own speed, which is its pitch.
    pub(super) fn mix_stretched(
        &mut self,
        playing: &Playing,
        ratio: u64,
        gain: [f32; 2],
        out: &mut [[f32; 2]],
    ) {
        let mut raw = [[0.0; 2]; BLOCK];
        let raw = &mut raw[..out.len()];
        let mut grains = self.grains;
        for moment in raw.iter_mut() {
            if grains.into == Grains::FRESH {
                grains = Grains {
                    new: self.position,
                    old: self.position,
                    into: 0,
                };
            } else if grains.into >= HOP {
                let near = (self.position >> 32) as u32;
                let start = best_start(playing, near, (grains.new >> 32) as u32);
                grains = Grains {
                    new: u64::from(start) << 32,
                    old: grains.new,
                    into: 0,
                };
            }
            let share = grains.into as f32 / HOP as f32;
            let new = between_two(playing, grains.new);
            let old = between_two(playing, grains.old);
            *moment = [0, 1].map(|side| old[side] + (new[side] - old[side]) * share);
            grains.new += self.step;
            grains.old += self.step;
            grains.into += 1;
            self.position += ratio;
        }
        self.grains = grains;
        self.shape(raw, gain, out);
    }
}
