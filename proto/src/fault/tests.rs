use super::*;
use crate::project::DRUMS;

fn note(start: u16, key: u8) -> Note {
    Note {
        start,
        length: 24,
        key,
        velocity: 100,
        chance: 100,
        extra: 0,
    }
}

#[test]
fn accidents_come_as_often_as_the_knob_says_and_again_the_same() {
    let mut project = crate::project::boxed();
    let track = &mut project.tracks[0];
    track.kind = DRUMS;
    (track.slots[0].sample, track.slots[3].sample) = (1, 2);
    let count = |track: &Track| {
        let notes = (0..1000).map(|n| note(n * 24 % 960, FIRST_PAD));
        let rounds = notes.enumerate();
        rounds
            .filter(|(round, note)| of(track, 0, *round as u32, note).is_some())
            .count()
    };
    assert_eq!(count(track), 0);
    track.fault = 30;
    assert!((250..350).contains(&count(track)));
    track.fault = 100;
    assert_eq!(count(track), 1000);
    let first = note(0, FIRST_PAD);
    let drawn = |round| of(track, 0, round, &first).unwrap();
    assert_eq!(drawn(5), drawn(5));
    assert!((0..200).any(|round| drawn(round).glitch.repeats == CUT));
    // The wrong sound is one that the kit has.
    assert!((0..200).all(|round| [FIRST_PAD, FIRST_PAD + 3].contains(&drawn(round).key)));
    assert!((0..200).any(|round| drawn(round).key == FIRST_PAD + 3));
}

#[test]
fn what_was_heard_is_kept_in_the_pattern() {
    let mut project = crate::project::boxed();
    let track = &mut project.tracks[2];
    track.kind = DRUMS;
    (track.slots[0].sample, track.slots[1].sample) = (1, 2);
    track.fault = 100;
    for step in 0..16 {
        assert!(track.patterns[1].add(note(step * 24, FIRST_PAD)));
    }
    let heard: [Accident; 16] =
        core::array::from_fn(|step| of(track, 2, 7, &track.patterns[1].notes()[step]).unwrap());
    assert_eq!(keep(track, 2, 1, 7), (16, 0));
    let pattern = &track.patterns[1];
    for (note, accident) in pattern.notes().iter().zip(heard) {
        assert_eq!(
            (note.key, pattern.glitch(note)),
            (accident.key, accident.glitch)
        );
    }
    // What is kept no longer has accidents of its own, where it has a glitch.
    let glitched = pattern
        .notes()
        .iter()
        .filter(|note| note.glitch_number() != 0);
    assert!(glitched.clone().all(|note| of(track, 2, 8, note).is_none()));
}
