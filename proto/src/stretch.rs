//! Loops that follow the tempo (#68): how long one is meant to be, and how fast it then has
//! to go through its sample.

use crate::beeps::RATE;

/// The settings of a sound's `beats`: 0 is worked out from how long it is.
pub const BEATS: [u32; 8] = [0, 1, 2, 4, 8, 16, 32, 64];
pub const BEAT_NAMES: [&str; BEATS.len()] = [
    "Auto", "1 beat", "2 beats", "1 bar", "2 bars", "4 bars", "8 bars", "16 bars",
];

/// The beats that a loop `frames` moments long, at `rate` moments a second, is meant to
/// last. Left to us it is the number that keeps it closest to its own speed at this tempo,
/// in tenths of beats a minute.
pub fn beats(setting: u8, frames: u32, rate: u32, tempo: u16) -> u32 {
    if let Some(&beats) = BEATS.get(usize::from(setting)).filter(|beats| **beats > 0) {
        return beats;
    }
    let seconds = frames.max(1) as f32 / rate.max(1) as f32;
    let tempo = f32::from(tempo.clamp(200, 3000)) / 10.0;
    let off = |beats: u32| libm::fabsf(libm::log2f(beats as f32 * 60.0 / seconds / tempo));
    BEATS[1..]
        .iter()
        .copied()
        .min_by(|one, other| off(*one).total_cmp(&off(*other)))
        .unwrap_or(4)
}

/// Moments of the sample for each moment of sound, in 2^32nds, so that `frames` of it last
/// this many beats.
pub fn ratio(frames: u32, beats: u32, tempo: u16) -> u64 {
    let tempo = u64::from(tempo.clamp(200, 3000));
    let lasts = u64::from(beats.max(1)) * u64::from(RATE) * 600 / tempo;
    (u64::from(frames) << 32) / lasts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_takes_the_beats_nearest_its_own_speed() {
        // Two seconds are a bar at 120.
        assert_eq!(beats(0, 96_000, 48_000, 1200), 4);
        assert_eq!(beats(0, 96_000, 48_000, 1400), 4);
        // A break of one bar at 170, in a project at 90, is still a bar.
        assert_eq!(beats(0, 67_765, 48_000, 900), 2);
        assert_eq!(beats(3, 96_000, 48_000, 900), 4);
    }

    #[test]
    fn the_ratio_makes_it_last_that_long() {
        assert_eq!(ratio(96_000, 4, 1200), 1 << 32);
        assert_eq!(ratio(96_000, 4, 600), 1 << 31);
        assert_eq!(ratio(96_000, 2, 1200), 2 << 32);
    }
}
