//! How much of a sample the waveform of a kit or a sampler shows (#127). Zoomed in, it
//! keeps the point that was last turned in the middle.

use super::*;

/// Each level shows half as much as the one before.
const LEVELS: u8 = 7;
/// No closer than this many moments, about a moment for each column of the waveform.
const FEWEST: u32 = 320;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Point {
    Start,
    End,
    LoopStart,
    LoopEnd,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Zoom {
    level: u8,
    /// The track and sample that were zoomed. Any other is shown whole.
    of: (u8, u16),
    around: Point,
}

impl Zoom {
    pub(super) const NONE: Self = Self {
        level: 0,
        of: (0, 0),
        around: Point::Start,
    };
}

/// A part of a sample: its first moment and how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct View {
    pub from: u32,
    pub len: u32,
}

impl Ui {
    fn zoom_key(&self, project: &Project) -> (u8, u16) {
        let chosen = usize::from(self.chosen[self.track]);
        let sample = project.tracks[self.track].slots[chosen].sample;
        (self.track as u8, sample)
    }

    /// Only the waveforms of a kit and a sampler can be zoomed.
    pub(super) fn zoom_level(&self, project: &Project) -> u8 {
        let kind = project.tracks[self.track].kind;
        if (kind == DRUMS || kind == SAMPLER) && self.zoom.of == self.zoom_key(project) {
            self.zoom.level
        } else {
            0
        }
    }

    /// The part of the chosen sound's sample that the waveform shows.
    pub(super) fn view_of(&self, studio: &Studio) -> View {
        let frames = self.sample_info(studio).map_or(0, |info| info.frames);
        let level = self.zoom_level(studio.project);
        let len = (frames >> level).max(FEWEST.min(frames));
        let chosen = usize::from(self.chosen[self.track]);
        let slot = studio.project.tracks[self.track].slots[chosen];
        let end = if slot.end > 0 { slot.end } else { frames };
        let looped = slot.loop_to > slot.loop_from;
        let middle = match self.zoom.around {
            Point::Start => slot.start,
            Point::End => end,
            Point::LoopStart if looped => slot.loop_from,
            Point::LoopEnd if looped => slot.loop_to,
            Point::LoopStart => slot.start,
            Point::LoopEnd => end,
        };
        View {
            from: middle.saturating_sub(len / 2).min(frames - len),
            len,
        }
    }

    /// One step closer, or further away.
    pub(super) fn zoom_by(&mut self, closer: bool, studio: &Studio) {
        let frames = self.sample_info(studio).map_or(0, |info| info.frames);
        let level = self.zoom_level(studio.project);
        let level = if !closer {
            level.saturating_sub(1)
        } else if level < LEVELS && frames >> level > FEWEST {
            level + 1
        } else {
            level
        };
        self.zoom.level = level;
        self.zoom.of = self.zoom_key(studio.project);
    }

    /// A point of the sound is being turned: the waveform stays there.
    pub(super) fn zoom_around(&mut self, point: Point) {
        self.zoom.around = point;
    }
}
