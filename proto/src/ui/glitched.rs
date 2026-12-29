//! The Glitch tab of Seq (#96): what the knobs do to the selected note there.

use super::knobs::{turned, Setting};
use super::*;
use crate::glitch::*;
use crate::project::Pattern;

const SPACINGS: [&str; 3] = ["Even", "Speed up", "Slow down"];
const LEVELS: [&str; 3] = ["Same", "Louder", "Softer"];

impl Ui {
    /// The place of the selected note in its pattern's list.
    fn selected_place(&self, pattern: &Pattern) -> Option<usize> {
        let chosen = self.note?;
        let mut notes = pattern.notes().iter();
        notes.position(|note| (note.start, note.key) == chosen)
    }

    pub(super) fn turn_glitch(&mut self, setting: Setting, steps: i32, pattern: &mut Pattern) {
        let Some(place) = self.selected_place(pattern) else {
            self.say("Tap a note first");
            return;
        };
        let mut glitch = pattern.glitch(&pattern.notes[place]);
        let step = |now: u8, by: i32, low: u8, high: u8| {
            turned(now.into(), steps, by, low.into(), high.into()) as u8
        };
        match setting {
            Setting::Strikes => glitch.repeats = step(glitch.repeats, 1, CUT, MOST_REPEATS),
            Setting::Spacing => glitch.spacing = step(glitch.spacing, 1, EVEN, SLOWER),
            Setting::Fade => glitch.level = step(glitch.level, 1, SAME, SOFTER),
            Setting::Into => glitch.start = step(glitch.start, 5, 0, MOST_START),
            Setting::Backwards => glitch.backwards = step(glitch.backwards, 1, 0, 1),
            _ => {
                let most = i32::from(MOST_DROP);
                glitch.drop = turned(glitch.drop.into(), steps, 1, -most, most) as i8;
            }
        }
        if !pattern.set_glitch(place, glitch) {
            self.say("A pattern holds 15 different glitches");
        }
    }

    pub(super) fn show_glitch(
        &self,
        setting: Setting,
        studio: &Studio,
    ) -> (&'static str, Text, u8) {
        let number = studio.engine.pattern(self.track);
        let pattern = &studio.project.tracks[self.track].patterns[number];
        let glitch = self
            .selected_place(pattern)
            .map(|place| pattern.glitch(&pattern.notes[place]));
        let name = match setting {
            Setting::Strikes => "Repeats",
            Setting::Spacing => "Timing",
            Setting::Fade => "Loudness",
            Setting::Into => "Start at",
            Setting::Backwards => "Direction",
            _ => "Pitch drop",
        };
        let Some(glitch) = glitch else {
            return (name, text(format_args!("-")), 0);
        };
        let (value, amount) = match setting {
            Setting::Strikes => (
                match glitch.repeats {
                    CUT => text(format_args!("Cut off")),
                    times => text(format_args!("{times}")),
                },
                u32::from(glitch.repeats) * 100 / u32::from(MOST_REPEATS),
            ),
            Setting::Spacing => (
                text(format_args!("{}", SPACINGS[usize::from(glitch.spacing)])),
                u32::from(glitch.spacing) * 50,
            ),
            Setting::Fade => (
                text(format_args!("{}", LEVELS[usize::from(glitch.level)])),
                u32::from(glitch.level) * 50,
            ),
            Setting::Into => (
                text(format_args!("{} %", glitch.start)),
                u32::from(glitch.start),
            ),
            Setting::Backwards => (
                text(format_args!(
                    "{}",
                    ["Forwards", "Backwards"][usize::from(glitch.backwards)]
                )),
                u32::from(glitch.backwards) * 100,
            ),
            _ => {
                let from_low = i32::from(glitch.drop) + i32::from(MOST_DROP);
                (
                    text(format_args!("{:+} st", glitch.drop)),
                    (from_low * 100 / (2 * i32::from(MOST_DROP))) as u32,
                )
            }
        };
        (name, value, amount as u8)
    }
}
