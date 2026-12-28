//! Root and scale (#53): the notes the pads of a track of keys play, and the key that a new
//! project gets.

use super::knobs::note_letter;
use super::{text, Text, SCALES};
use crate::project::Project;

/// "All" is every note.
const ALL: u8 = SCALES.len() as u8 - 1;
const SCALED: u8 = ALL;
/// The choices of a new project's key: each root with each scale, then "All", then one
/// picked at random.
const KEYS_ALL: u8 = 12 * SCALED;
pub const KEYS_RANDOM: u8 = KEYS_ALL + 1;

fn notes(scale: u8) -> u16 {
    SCALES[usize::from(scale) % SCALES.len()].1
}

/// How far above the root a note is, from 0 to 11.
fn above(key: u8, root: u8) -> u8 {
    (key % 12 + 12 - root % 12) % 12
}

pub fn is_root(project: &Project, key: u8) -> bool {
    above(key, project.root) == 0
}

pub fn in_scale(project: &Project, key: u8) -> bool {
    notes(project.scale) >> above(key, project.root) & 1 != 0
}

/// The note of the pad this many places after the first one, which plays the root in this
/// octave. The pads go up the notes of the scale.
pub fn pad_key(project: &Project, place: usize, octave: i8) -> u8 {
    let notes = notes(project.scale);
    let count = notes.count_ones() as usize;
    let mut degrees = (0..12).filter(|note| notes >> note & 1 != 0);
    let degree = degrees.nth(place % count).unwrap_or(0);
    let octaves = i32::from(octave) + (place / count) as i32;
    let key = 48 + i32::from(project.root % 12) + 12 * octaves + degree;
    key.clamp(0, 127) as u8
}

/// The root and scale of a new project, for this choice. `random` is any number.
pub fn new_key(choice: u8, random: u32) -> (u8, u8) {
    let choice = if choice >= KEYS_RANDOM {
        // Never "All".
        (random % u32::from(KEYS_ALL)) as u8
    } else {
        choice
    };
    if choice == KEYS_ALL {
        (0, ALL)
    } else {
        (choice / SCALED, choice % SCALED)
    }
}

pub(super) fn key_name(choice: u8) -> Text {
    if choice >= KEYS_RANDOM {
        return text(format_args!("Random"));
    }
    match new_key(choice, 0) {
        (_, ALL) => text(format_args!("All")),
        (root, scale) => {
            let scale = SCALES[usize::from(scale)].0;
            text(format_args!("{} {scale}", note_letter(root).as_str()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::boxed;

    #[test]
    fn the_pads_go_up_the_scale_from_its_root() {
        let mut project = boxed();
        // D major 5: D, E, F#, A, B.
        (project.root, project.scale) = (2, 4);
        let keys: std::vec::Vec<u8> = (0..7).map(|place| pad_key(&project, place, 0)).collect();
        assert_eq!(keys, [50, 52, 54, 57, 59, 62, 64]);
        assert!(is_root(&project, 62) && !is_root(&project, 60));
        assert!(in_scale(&project, 54) && !in_scale(&project, 53));
        // "All" is chromatic.
        project.scale = ALL;
        assert_eq!(
            [0, 1, 13].map(|place| pad_key(&project, place, 1)),
            [62, 63, 75]
        );
        assert_eq!(pad_key(&project, 15, 6), 127);
    }

    #[test]
    fn a_new_key_is_as_chosen_and_random_is_never_all() {
        assert_eq!(new_key(0, 9), (0, 0));
        assert_eq!(new_key(11, 9), (2, 1));
        assert_eq!(new_key(KEYS_ALL, 9), (0, ALL));
        assert!((0..200).all(|random| new_key(KEYS_RANDOM, random).1 != ALL));
        assert_eq!(key_name(6).as_str(), "C# Major");
        assert_eq!(key_name(KEYS_RANDOM).as_str(), "Random");
    }
}
