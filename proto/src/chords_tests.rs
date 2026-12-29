use super::*;
use crate::project::boxed;

/// The notes of this key's chord.
fn chord(project: &Project, key: u8) -> std::vec::Vec<u8> {
    keys(project, &project.tracks[0], key).as_slice().to_vec()
}

fn with(change: impl FnOnce(&mut Play)) -> Box<Project> {
    let mut project = boxed();
    project.tracks[0].kind = KEYS;
    change(&mut project.tracks[0].play);
    project
}

#[test]
fn chords_come_from_the_scale() {
    let mut project = with(|play| play.chords = true);
    // C minor: minor on C, diminished on D, major on E flat.
    assert_eq!(chord(&project, 60), [60, 63, 67]);
    assert_eq!(chord(&project, 62), [62, 65, 68]);
    assert_eq!(chord(&project, 63), [63, 67, 70]);
    // A flat, across the octave.
    assert_eq!(chord(&project, 68), [68, 72, 75]);
    // A major: root and scale count.
    (project.root, project.scale) = (9, 1);
    assert_eq!(chord(&project, 69), [69, 73, 76]);
    assert_eq!(chord(&project, 71), [71, 74, 78]);
}

#[test]
fn five_notes_borrow_from_seven_and_all_twelve_are_major() {
    let mut project = with(|play| play.chords = true);
    project.scale = 3;
    assert_eq!(chord(&project, 60), [60, 63, 67]);
    project.scale = 4;
    assert_eq!(chord(&project, 60), [60, 64, 67]);
    assert_eq!(chord(&project, 62), [62, 65, 69]);
    project.scale = 5;
    assert_eq!(chord(&project, 61), [61, 65, 68]);
    assert_eq!(chord(&project, 62), [62, 66, 69]);
}

#[test]
fn a_key_outside_the_scale_moves_the_chord_below() {
    let project = with(|play| play.chords = true);
    assert_eq!(chord(&project, 61), [61, 64, 68]);
}

#[test]
fn chord_types_and_inversions() {
    let mut project = with(|play| play.chords = true);
    let shapes = [
        &[60, 63, 67][..],
        &[60, 63, 67, 70],
        &[60, 62, 67],
        &[60, 65, 67],
        &[60, 67],
    ];
    for (n, shape) in shapes.into_iter().enumerate() {
        project.tracks[0].play.chord = n as u8;
        assert_eq!(chord(&project, 60), shape);
    }
    (
        project.tracks[0].play.chord,
        project.tracks[0].play.inversion,
    ) = (0, 1);
    assert_eq!(chord(&project, 60), [63, 67, 72]);
    project.tracks[0].play.inversion = 2;
    assert_eq!(chord(&project, 60), [67, 72, 75]);
    // Too high notes are left out, and a kit has no chords.
    assert_eq!(chord(&project, 115), [122, 127]);
    project.tracks[0].kind = DRUMS;
    assert_eq!(chord(&project, 40), [40]);
}

/// The keys that the arpeggiator plays in this many ticks, and when.
fn run(project: &Project, arp: &mut Arp, from: u32, ticks: u32, swing: u32) -> Vec<(u32, u8)> {
    let track = &project.tracks[0];
    let mut random = 77_u32;
    let mut played = Vec::new();
    for tick in from..from + ticks {
        if tick > from {
            arp.pass(track.play.hold);
        }
        random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        if let Some(next) = arp.next(project, track, tick, swing, random >> 8) {
            played.push((tick, next.0));
        }
    }
    played
}

fn held(project: &Project, keys: &[u8]) -> Arp {
    let mut arp = Arp::NONE;
    for key in keys {
        arp.press(*key, 100, 0, &project.tracks[0].play);
    }
    arp
}

fn order(project: &Project, count: usize) -> Vec<u8> {
    let mut arp = held(project, &[64, 60, 67]);
    let played = run(project, &mut arp, 0, count as u32 * STEP, 0);
    let times: Vec<u32> = played.iter().map(|note| note.0).collect();
    let expected: Vec<u32> = (0..count as u32).map(|n| n * STEP).collect();
    assert_eq!(times, expected);
    played.into_iter().map(|note| note.1).collect()
}

#[test]
fn the_modes_go_their_ways() {
    let mut project = with(|play| (play.arp, play.octaves) = (true, 2));
    assert_eq!(order(&project, 7), [60, 64, 67, 72, 76, 79, 60]);
    project.tracks[0].play.mode = 1;
    assert_eq!(order(&project, 7), [79, 76, 72, 67, 64, 60, 79]);
    project.tracks[0].play.mode = 4;
    assert_eq!(order(&project, 4), [64, 60, 67, 76]);
    (project.tracks[0].play.mode, project.tracks[0].play.octaves) = (2, 1);
    assert_eq!(order(&project, 6), [60, 64, 67, 64, 60, 64]);
    project.tracks[0].play.mode = 3;
    let random = order(&project, 60);
    assert!(random.windows(2).all(|two| two[0] != two[1]));
    assert!([60, 64, 67].iter().all(|key| random.contains(key)));
}

#[test]
fn it_runs_through_chords_without_doubled_notes() {
    let project = with(|play| (play.arp, play.chords, play.octaves) = (true, true, 1));
    // C minor and E flat major share two notes.
    let mut arp = held(&project, &[60, 63]);
    let played = run(&project, &mut arp, 0, 5 * STEP, 0);
    let keys: Vec<u8> = played.iter().map(|note| note.1).collect();
    assert_eq!(keys, [60, 63, 67, 70, 60]);
}

#[test]
fn every_rate_is_on_time_and_swings() {
    let mut project = with(|play| (play.arp, play.octaves) = (true, 1));
    for (rate, times) in [
        &[0, 96, 192][..],
        &[0, 48, 96],
        &[0, 32, 64],
        &[0, 30, 48, 78],
        &[0, 16, 32],
        &[0, 12, 30, 42, 48],
    ]
    .into_iter()
    .enumerate()
    {
        project.tracks[0].play.rate = rate as u8;
        let mut arp = held(&project, &[60]);
        let played = run(&project, &mut arp, 0, 193, 6);
        let starts = played.iter().take(times.len()).map(|note| note.0);
        assert_eq!(starts.collect::<Vec<_>>(), times, "rate {rate}");
    }
}

#[test]
fn a_finger_joins_the_beat_and_a_pattern_starts_its_own() {
    let project = with(|play| (play.arp, play.octaves) = (true, 1));
    let play = project.tracks[0].play;
    let first = |arp: &mut Arp, from| run(&project, arp, from, 60, 0)[..2].to_vec();
    // A bit late: right now, then on the beat.
    let mut arp = Arp::NONE;
    arp.press(60, 100, 5, &play);
    assert_eq!(first(&mut arp, 5), [(5, 60), (24, 60)]);
    // Too late: the next step.
    let mut arp = Arp::NONE;
    arp.press(60, 100, 15, &play);
    assert_eq!(first(&mut arp, 15), [(24, 60), (48, 60)]);
    // A note of a pattern, between two steps.
    let note = Note {
        start: 10,
        length: 48,
        key: 60,
        velocity: 100,
        chance: 100,
        extra: 0,
    };
    let mut arp = Arp::NONE;
    arp.play(&note, 10, 0);
    assert_eq!(run(&project, &mut arp, 10, 90, 0), [(10, 60), (34, 60)]);
    assert!(!arp.runs());
}

#[test]
fn hold_keeps_the_keys_until_the_next_ones() {
    let mut project = with(|play| (play.arp, play.hold, play.octaves) = (true, true, 1));
    let play = project.tracks[0].play;
    let mut arp = held(&project, &[60, 64]);
    arp.let_go(60, true);
    arp.let_go(64, true);
    assert_eq!(run(&project, &mut arp, 0, 48, 0), [(0, 60), (24, 64)]);
    // The first new key takes the place of all of them, the second joins it.
    arp.press(70, 100, 48, &play);
    arp.press(72, 100, 48, &play);
    assert_eq!(run(&project, &mut arp, 48, 48, 0), [(48, 70), (72, 72)]);
    arp.let_go(70, true);
    arp.let_go(72, true);
    project.tracks[0].play.hold = false;
    arp.pass(false);
    assert!(!arp.runs(), "Hold was turned off");
}

#[test]
fn many_keys_and_any_settings_are_fine() {
    let mut project = with(|play| (play.arp, play.chords) = (true, true));
    for value in 0..=255 {
        let play = &mut project.tracks[0].play;
        (play.chord, play.inversion, play.mode) = (value, value, value);
        (play.rate, play.octaves, play.gate) = (value, value, value);
        project.scale = value;
        let mut arp = Arp::NONE;
        for key in 0..30 {
            arp.press(key * 4 + value % 12, 1, 0, &project.tracks[0].play);
        }
        assert!(arp.count <= PRESSES);
        run(&project, &mut arp, 0, 300, 12);
    }
}
