//! Recording a live jam into Song (#90): while it runs, what every track plays is noted bar
//! by bar, and when it ends that becomes the song's parts, made of scenes.

use super::*;
use crate::project::{Part, SceneMix, BAR, PATTERNS, SCENES, SONG, TRACKS};

type Patterns = [u8; TRACKS];

/// Bars in a row in which every track played the same.
#[derive(Debug, Clone, Copy)]
struct Run {
    patterns: Patterns,
    bars: u16,
}

const NO_RUN: Run = Run {
    patterns: [0; TRACKS],
    bars: 0,
};

#[derive(Debug)]
pub(super) struct Jam {
    on: bool,
    /// The sequencer has played since it was switched on.
    running: bool,
    /// Bars that have been noted, counted as the transport does.
    heard: u32,
    runs: [Run; SONG],
    count: usize,
    /// Tracks that were noted as silent for being muted, a bit each.
    silenced: u8,
}

impl Jam {
    pub(super) const NONE: Self = Self {
        on: false,
        running: false,
        heard: 0,
        runs: [NO_RUN; SONG],
        count: 0,
        silenced: 0,
    };

    pub(super) fn on(&self) -> bool {
        self.on
    }

    fn start(&mut self) {
        (self.on, self.running, self.count, self.silenced) = (true, false, 0, 0);
    }

    /// One more bar that sounded like this. False when there is no room for another part.
    fn note(&mut self, patterns: Patterns) -> bool {
        if let Some(last) = self.runs[..self.count].last_mut() {
            if last.patterns == patterns {
                last.bars = last.bars.saturating_add(1);
                return true;
            }
        }
        let Some(free) = self.runs.get_mut(self.count) else {
            return false;
        };
        *free = Run { patterns, bars: 1 };
        self.count += 1;
        true
    }
}

impl Ui {
    /// The menu's "Record jam" and "End jam".
    pub(super) fn toggle_jam(&mut self, studio: &mut Studio) {
        if self.jam.on {
            self.end_jam(studio);
        } else {
            self.jam.start();
            self.say("The jam becomes the song. Play and launch");
        }
    }

    /// Call all the time. Each bar is noted in its middle.
    pub(super) fn follow_jam(&mut self, studio: &mut Studio) {
        if !self.jam.on {
            return;
        }
        // The song playing itself is no jam.
        if !studio.engine.playing() || studio.engine.part().is_some() {
            if self.jam.running {
                self.end_jam(studio);
            }
            return;
        }
        let now = played::now(studio.engine);
        if !self.jam.running {
            (self.jam.running, self.jam.heard) = (true, now / BAR);
        }
        while self.jam.heard < (now + BAR / 2) / BAR {
            self.jam.heard += 1;
            let patterns = self.patterns_heard(studio);
            if !self.jam.note(patterns) {
                self.end_jam(studio);
                self.say("The song is full: the jam ends here");
                return;
            }
        }
    }

    /// The pattern of each track now. A muted track is one that plays an empty pattern.
    fn patterns_heard(&mut self, studio: &Studio) -> Patterns {
        core::array::from_fn(|number| {
            let track = &studio.project.tracks[number];
            let playing = studio.engine.pattern(number);
            let empty = |pattern: &usize| track.patterns[*pattern].count == 0;
            // From H back, which is least likely to be written in next.
            match (0..PATTERNS).rev().find(empty).filter(|_| track.mute != 0) {
                Some(silent) => {
                    self.jam.silenced |= 1 << number;
                    silent as u8
                }
                None => playing as u8,
            }
        })
    }

    /// Lay what was noted out as the song.
    fn end_jam(&mut self, studio: &mut Studio) {
        self.jam.on = false;
        self.hands.touched();
        if self.jam.count == 0 {
            self.say("No jam was recorded: the song is as it was");
            return;
        }
        let mut parts = 0;
        let mut short = false;
        for run in &self.jam.runs[..self.jam.count] {
            let Some(scene) = scene_of(&mut self.extras, studio.project, run.patterns) else {
                short = true;
                break;
            };
            let repeats = repeats_of(studio.project, &run.patterns, run.bars);
            studio.project.song[parts] = Part {
                scene: scene as u8,
                repeats,
            };
            parts += 1;
        }
        if parts == 0 {
            self.say("No room for more scenes: the song is as it was");
            return;
        }
        (studio.project.song_len, studio.project.song_from) = (parts as u8, 0);
        studio.project.song_to = 0;
        self.part = 0;
        // What was muted is in the song now, so it sounds as the jam did without the mutes.
        if self.jam.silenced != 0 {
            (self.muted, self.soloed) = (self.muted & !self.jam.silenced, 0);
            self.apply_mutes(studio.project);
        }
        if short {
            self.say("No room for more scenes: the song ends early");
        } else {
            let message = text(format_args!("The jam is the song now, parts: {parts}"));
            self.say(message.as_str());
        }
    }
}

/// The scene with these patterns, or a new one. None when there is no room.
fn scene_of(extras: &mut Extras, project: &mut Project, patterns: Patterns) -> Option<usize> {
    let count = usize::from(project.scene_count).min(SCENES);
    if let Some(there) = project.scenes[..count]
        .iter()
        .position(|scene| *scene == patterns)
    {
        return Some(there);
    }
    let free = (count < SCENES).then_some(count)?;
    project.scenes[free] = patterns;
    // It only picks patterns: it brings no mix or effects with it.
    project.mixes[free] = SceneMix::EMPTY;
    extras.scene_sounds[free] = SceneSound::EMPTY;
    extras.scene_names[free] = Text::EMPTY;
    project.scene_count += 1;
    Some(free)
}

/// A part lasts so many times its scene's longest pattern, as near to `bars` as that goes.
fn repeats_of(project: &Project, patterns: &Patterns, bars: u16) -> u8 {
    let longest = (0..TRACKS)
        .map(|track| {
            let pattern = usize::from(patterns[track]) % PATTERNS;
            project.tracks[track].patterns[pattern].steps.div_ceil(16)
        })
        .max()
        .unwrap_or(1)
        .max(1);
    ((bars + longest / 2) / longest).clamp(1, u16::from(u8::MAX)) as u8
}
