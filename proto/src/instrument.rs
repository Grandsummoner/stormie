//! What [`Track::own`] holds: the settings that a sampler, a granular or a wavetable track has
//! beside its sounds. Percent, unless it says otherwise.

use crate::engine::SampleInfo;
use crate::project::*;

/// A sampler: how its sample was last cut, and into how many slices.
pub const SLICE_AT_HITS: usize = 0;
pub const SLICE_COUNT: usize = 1;

/// A granular track. Where the grains come from, in thousandths of the sample.
pub const POSITION: usize = 0;
pub const GRAIN_SIZE: usize = 1;
pub const DENSITY: usize = 2;
pub const WINDOW: usize = 3;
pub const JITTER: usize = 4;
pub const GRAIN_SPREAD: usize = 5;
/// 1 if the position moves through the sample at its own speed while a note sounds.
pub const MOVES: usize = 6;

/// A wavetable track. Where each oscillator is in its table, in thousandths of it.
pub const FIRST_WAVE: usize = 0;
pub const SECOND_WAVE: usize = 1;
/// How far and how fast both move from there, and which way: one of [`WAYS`].
pub const MOVE: usize = 2;
pub const SPEED: usize = 3;
pub const WAY: usize = 4;
/// 0 is only the first oscillator, 100 only the second.
pub const MIX: usize = 5;
/// How far apart the two are, left and right.
pub const WAVE_SPREAD: usize = 6;

/// A resonator. Which of [`crate::rings::MODELS`] it is, then its four knobs.
pub const MODEL: usize = 0;
pub const STRUCTURE: usize = 1;
pub const BRIGHTNESS: usize = 2;
pub const DAMPING: usize = 3;
pub const POSITION_OF_STRIKE: usize = 4;

/// A Plaits track: which of [`MODELS`], its three settings, and how much of the model's
/// second output is heard in place of the first.
pub const HARMONICS: usize = 1;
pub const TIMBRE: usize = 2;
pub const MORPH: usize = 3;
pub const AUX: usize = 4;

/// The models of a Plaits track, in the order of `engine/plaits.rs`.
pub const MODELS: [&str; 6] = ["Analog", "Shaper", "FM", "Formant", "Additive", "Noise"];

/// Up and down for as long as the note sounds, or up once and then it stays.
pub const WAYS: [&str; 2] = ["Back and forth", "Once"];

/// The most that a setting takes.
pub fn most(kind: u8, setting: usize) -> u16 {
    match (kind, setting) {
        (SAMPLER, SLICE_AT_HITS) | (GRANULAR, MOVES) | (WAVETABLE, WAY) => 1,
        (SAMPLER, SLICE_COUNT) => SLICES as u16,
        (GRANULAR, POSITION) | (WAVETABLE, FIRST_WAVE | SECOND_WAVE) => 1000,
        (RINGS, MODEL) => 2,
        (PLAITS, MODEL) => MODELS.len() as u16 - 1,
        _ => 100,
    }
}

/// What a new track of this kind starts with.
pub fn usual(kind: u8) -> [u16; OWN] {
    let mut own = [0; OWN];
    match kind {
        SAMPLER => own[..2].copy_from_slice(&[1, PADS as u16]),
        GRANULAR => own[..7].copy_from_slice(&[250, 50, 60, 70, 15, 50, 0]),
        WAVETABLE => own[..7].copy_from_slice(&[0, 500, 50, 40, 0, 50, 40]),
        RINGS => own[..5].copy_from_slice(&[0, 30, 50, 40, 30]),
        PLAITS => own[..5].copy_from_slice(&[0, 30, 50, 50, 0]),
        _ => {}
    }
    own
}

/// The settings' names in a preset file, in their order.
pub fn names(kind: u8) -> &'static [&'static str] {
    match kind {
        SAMPLER => &["at_hits", "count"],
        GRANULAR => &[
            "position", "size", "density", "window", "jitter", "spread", "moves",
        ],
        WAVETABLE => &["first", "second", "move", "speed", "once", "mix", "spread"],
        RINGS => &["model", "structure", "brightness", "damping", "position"],
        PLAITS => &["model", "harmonics", "timbre", "morph", "aux"],
        _ => &[],
    }
}

/// How a sample is kept in memory, for the kind of instrument that plays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Only the start of a long one. The rest is read while it plays.
    Start,
    /// All of it: slices and grains start anywhere.
    Whole,
    /// As a wavetable.
    Waves,
}

impl Hold {
    pub fn of(kind: u8) -> Self {
        match kind {
            WAVETABLE => Self::Waves,
            SAMPLER | GRANULAR => Self::Whole,
            _ => Self::Start,
        }
    }

    /// What the tracks of a project need of a sample, by its number from 0.
    pub fn wanted(project: &Project, number: usize) -> Self {
        let mut wanted = Self::Start;
        for track in &project.tracks {
            let hold = Self::of(track.kind);
            if hold == wanted || hold == Self::Start || wanted == Self::Waves {
                continue;
            }
            let slots = track.slots[..most_sounds(track.kind)].iter();
            if slots
                .into_iter()
                .any(|slot| usize::from(slot.sample) == number + 1)
            {
                wanted = hold;
            }
        }
        wanted
    }

    /// Whether this loaded sample will do.
    pub fn fits(self, info: &SampleInfo) -> bool {
        match self {
            Self::Start => info.waves == 0,
            Self::Whole => info.waves == 0 && info.head == 0,
            Self::Waves => info.waves > 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_is_kept_as_its_tracks_need_it() {
        let mut project = boxed();
        for (track, kind, sample) in [
            (0, KEYS, 1),
            (1, SAMPLER, 1),
            (2, KEYS, 2),
            (3, WAVETABLE, 3),
        ] {
            project.tracks[track].kind = kind;
            project.tracks[track].slots[0].sample = sample;
        }
        let wanted = [0, 1, 2].map(|number| Hold::wanted(&project, number));
        assert_eq!(wanted, [Hold::Whole, Hold::Start, Hold::Waves]);
        let streamed = SampleInfo {
            head: 9,
            ..SampleInfo::default()
        };
        assert!(Hold::Start.fits(&streamed) && !Hold::Whole.fits(&streamed));
    }

    #[test]
    fn new_tracks_are_within_the_limits() {
        for kind in [DRUMS, KEYS, SAMPLER, GRANULAR, WAVETABLE, RINGS, PLAITS] {
            let own = usual(kind);
            let named = names(kind).len();
            assert!((0..OWN).all(|n| own[n] <= if n < named { most(kind, n) } else { 0 }));
        }
    }
}
