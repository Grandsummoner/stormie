use super::*;
use crate::instrument;
use crate::project::RINGS;
use std::vec::Vec;

fn rings() -> Rings {
    let mut rings = Rings::NEW;
    rings.set_memory(std::vec![0.0; MEMORY].leak());
    rings
}

fn settings(model: u16) -> [u16; OWN] {
    let mut own = instrument::usual(RINGS);
    own[MODEL] = model;
    own
}

/// A second of a struck note.
fn struck(own: &[u16; OWN], key: u8) -> Vec<f32> {
    let mut rings = rings();
    assert_eq!(rings.strike(0, 0, false), None);
    let turns = speed(key, 0) as f32 / 4_294_967_296.0;
    let mut sound = Vec::new();
    let mut piece = [[0.0; 2]; PIECE];
    while sound.len() < 48_000 {
        rings.render(0, own, turns, &mut piece);
        sound.extend(piece.iter().map(|moment| moment[0]));
    }
    sound
}

fn peak(sound: &[f32]) -> f32 {
    sound.iter().fold(0.0, |most, value| most.max(value.abs()))
}

/// How much of the sound is at this frequency.
fn strength(sound: &[f32], hertz: f32) -> f32 {
    let turns = core::f64::consts::TAU * f64::from(hertz) / 48_000.0;
    let (mut real, mut other) = (0.0, 0.0);
    for (n, value) in sound.iter().enumerate() {
        let (sine, cosine) = (turns * n as f64).sin_cos();
        real += f64::from(*value) * cosine;
        other += f64::from(*value) * sine;
    }
    (real * real + other * other).sqrt() as f32
}

#[test]
fn every_setting_gives_finite_and_bounded_sound() {
    for model in [MODAL, SYMPATHETIC, STRING] {
        for value in [0, 25, 50, 95, 100] {
            for key in [0, 36, 60, 96, 127] {
                let mut own = settings(model);
                for which in [STRUCTURE, BRIGHTNESS, DAMPING, POSITION_OF_STRIKE] {
                    own[which] = value;
                }
                let sound = struck(&own, key);
                let bounded = sound.iter().all(|value| value.abs() <= 1.0);
                assert!(bounded, "model {model}, {value}, key {key}");
            }
        }
    }
}

#[test]
fn a_new_note_is_heard_and_dies_away() {
    for model in [MODAL, SYMPATHETIC, STRING] {
        let sound = struck(&settings(model), 57);
        let (start, end) = (peak(&sound[..4800]), peak(&sound[43_200..]));
        std::println!("model {model}: {start} to {end}");
        assert!(start > 0.05 && end < start * 0.7, "model {model}");
    }
}

#[test]
fn strings_and_plates_are_in_tune() {
    for model in [MODAL, SYMPATHETIC, STRING] {
        for key in [45, 57, 69, 81] {
            let hertz = 440.0 * libm::exp2f((f32::from(key) - 69.0) / 12.0);
            let mut own = settings(model);
            // Harmonic partials: the string isn't stiff, the second one is in unison.
            own[STRUCTURE] = if model == SYMPATHETIC { 43 } else { 26 };
            let sound = &struck(&own, key)[..24_000];
            let at = |cents: f32| strength(sound, hertz * libm::exp2f(cents / 1200.0));
            let best = (-100..=100)
                .step_by(5)
                .max_by(|one, other| at(*one as f32).total_cmp(&at(*other as f32)));
            let off: i32 = best.unwrap_or(100);
            assert!(off.abs() <= 15, "model {model}, key {key}: {off} cents");
        }
    }
}

#[test]
fn four_notes_ring_and_the_fifth_takes_the_oldest() {
    let mut rings = rings();
    for voice in 0..NOTES {
        assert_eq!(rings.strike(voice, 0, false), None);
    }
    assert_eq!(rings.strike(9, 0, false), Some(0));
    rings.end(2);
    assert_eq!(rings.strike(10, 0, false), None);
    // A track of one note at a time strikes its own again.
    assert_eq!(rings.strike(11, 1, true), Some(1));
    assert_eq!(rings.strike(12, 1, true), Some(11));
}
