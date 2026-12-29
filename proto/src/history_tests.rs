use super::*;
use crate::project::boxed;

fn leaked(len: usize) -> &'static mut [u8] {
    Box::leak(vec![0; len].into_boxed_slice())
}

fn history(project: &Project, log: usize) -> History {
    History::new(leaked(size_of::<Project>()), leaked(ENDS + log), project)
}

fn note(start: u16) -> Note {
    Note {
        start,
        length: 24,
        key: 36,
        velocity: 100,
        chance: 100,
        extra: 0,
    }
}

/// Turns until the project has been looked through.
fn settle(history: &mut History, project: &Project) {
    for _ in 0..=CHUNKS / EACH_TURN {
        history.turn(project, false, 0);
    }
}

fn starts(project: &Project) -> Vec<u16> {
    let notes = project.tracks[0].patterns[0].notes();
    notes.iter().map(|note| note.start).collect()
}

#[test]
fn each_gesture_is_one_step() {
    let mut project = boxed();
    let mut history = history(&project, 4096);
    for start in [0, 24, 48] {
        project.tracks[0].patterns[0].add(note(start));
        settle(&mut history, &project);
    }
    assert!(history.undo(&mut project).is_some());
    assert_eq!(starts(&project), [0, 24]);
    assert!(history.undo(&mut project).is_some());
    assert!(history.undo(&mut project).is_some());
    assert_eq!(starts(&project), [] as [u16; 0]);
    assert_eq!(history.undo(&mut project), None);
    assert!(history.redo(&mut project).is_some());
    assert!(history.redo(&mut project).is_some());
    assert_eq!(starts(&project), [0, 24]);
}

#[test]
fn a_new_edit_ends_the_redoing() {
    let mut project = boxed();
    let mut history = history(&project, 4096);
    project.tempo = 1300;
    history.capture(&project);
    history.undo(&mut project);
    assert_eq!(project.tempo, 1200);
    project.swing = 60;
    assert_eq!(history.redo(&mut project), None);
    assert!(history.undo(&mut project).is_some());
    assert_eq!((project.tempo, project.swing), (1200, 50));
}

#[test]
fn what_goes_on_under_a_finger_waits() {
    let mut project = boxed();
    let mut history = history(&project, 4096);
    for tempo in [1210, 1220, 1230] {
        project.tempo = tempo;
        (0..50).for_each(|_| history.turn(&project, true, 1));
    }
    settle(&mut history, &project);
    history.undo(&mut project);
    assert_eq!(project.tempo, 1200);
}

#[test]
fn the_mixer_is_left_alone() {
    let mut project = boxed();
    let mut history = history(&project, 4096);
    project.tracks[1].volume = 40;
    project.tracks[1].mute = 1;
    project.sends.reverb[1] = 50;
    history.capture(&project);
    assert_eq!(history.undo(&mut project), None, "nothing to undo");
    // Beside an edit they stay as they are.
    project.tracks[1].voicing = 1;
    project.tracks[1].volume = 70;
    history.capture(&project);
    history.undo(&mut project);
    assert_eq!(project.tracks[1].voicing, 0);
    assert_eq!(
        (project.tracks[1].volume, project.sends.reverb[1]),
        (70, 50)
    );
}

#[test]
fn what_is_absorbed_is_no_step() {
    let mut project = boxed();
    let mut history = history(&project, 4096);
    project.tempo = 1300;
    history.capture(&project);
    history.undo(&mut project);
    project.inserts[0][0].kind = 2;
    history.absorb(&project, effects());
    history.capture(&project);
    assert!(history.redo(&mut project).is_some(), "still there");
    assert_eq!((project.tempo, project.inserts[0][0].kind), (1300, 2));
}

#[test]
fn new_sounds_say_so() {
    let mut project = boxed();
    let mut history = history(&project, 4096);
    project.tracks[2].patterns[0].add(note(0));
    history.capture(&project);
    let number = project.sample("/Kits/A/Kick.wav").unwrap();
    project.tracks[2].slots[0].sample = number as u16 + 1;
    history.capture(&project);
    let changed = history.undo(&mut project).unwrap();
    assert_eq!(
        changed,
        Changed {
            samples: true,
            sounds: true
        }
    );
    assert_eq!(project.sample_count, 0);
    let notes = history.undo(&mut project).unwrap();
    assert_eq!(notes, Changed::default());
}

#[test]
fn only_the_places_asked_for_make_the_quick_step() {
    let mut project = boxed();
    let mut history = history(&project, 4096);
    project.tracks[0].patterns[0].add(note(0));
    project.tempo = 1300;
    history.capture_in(&project, [pattern(0, 0)].into_iter());
    history.undo(&mut project);
    // The tempo's change was found by the undo, as a step of its own, and taken back.
    assert_eq!((project.tempo, starts(&project)), (1200, vec![0]));
    history.undo(&mut project);
    assert_eq!(starts(&project), [] as [u16; 0]);
}

#[test]
fn the_oldest_steps_make_room() {
    let mut project = boxed();
    let mut history = history(&project, 100);
    for tempo in 1201..1240 {
        project.tempo = tempo;
        history.capture(&project);
    }
    let mut undone = 0;
    while history.undo(&mut project).is_some() {
        undone += 1;
    }
    assert_eq!(undone, 100 / (HEADER + 2));
    assert_eq!(project.tempo, 1239 - undone as u16);
    // A step that doesn't fit at all leaves nothing to undo.
    project.samples[..4].fill(SamplePath::new("/a/long/enough/name.wav").unwrap());
    history.capture(&project);
    assert_eq!(history.undo(&mut project), None);
}

#[test]
fn there_is_a_limit_to_the_steps() {
    let mut project = boxed();
    let mut history = history(&project, 1 << 20);
    for tempo in 0..STEPS as u16 + 10 {
        project.tempo = 300 + tempo;
        history.capture(&project);
    }
    let mut undone = 0;
    while history.undo(&mut project).is_some() {
        undone += 1;
    }
    assert_eq!(undone, STEPS);
}
