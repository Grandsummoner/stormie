//! The pads split between two tracks (#95): the left four columns play the chosen track, the
//! right four another. A half is an octave of a track of keys, or eight sounds of a kit.

use super::*;
use crate::project::{pads, FIRST_PAD};

/// Columns of a half, and so its sounds in a row.
const WIDE: usize = 4;
/// Sounds of a half, and how far a kit's half moves by Up and Down.
const HALF: u8 = 8;

#[derive(Debug, Clone, Copy)]
pub(super) struct Split {
    /// The track of the right half.
    right: Option<u8>,
    /// Waiting for that track to be tapped.
    asked: bool,
    /// Which eight sounds of a kit each half has, from 0.
    bank: [u8; 2],
    /// The half that was played last.
    last: usize,
}

impl Split {
    pub(super) const NONE: Self = Self {
        right: None,
        asked: false,
        bank: [0; 2],
        last: 0,
    };

    pub(super) fn on(&self) -> bool {
        self.right.is_some() || self.asked
    }
}

impl Ui {
    /// The menu's "Split pads" and "One track".
    pub(super) fn toggle_split(&mut self) {
        if self.split.on() {
            self.split = Split::NONE;
            self.say("All pads play one track");
        } else {
            self.split.asked = true;
            self.say("Now tap the track for the right half");
        }
    }

    /// A tap on a track of the Tracks page.
    pub(super) fn tap_track(&mut self, track: usize) {
        if !self.split.asked || self.page != Page::Tracks {
            self.choose_track(track);
        } else if track != self.track {
            self.split = Split {
                right: Some(track as u8),
                ..Split::NONE
            };
            let message = text(format_args!(
                "Left pads: track {}, right: track {}",
                self.track + 1,
                track + 1
            ));
            self.say(message.as_str());
        }
    }

    /// The track of the right half, where the pads are split: on the pages where they play,
    /// but not while they try a preset.
    pub(super) fn right_track(&self) -> Option<usize> {
        let plays = matches!(self.page, Page::Tracks | Page::Inst | Page::Seq | Page::Fx);
        let right = self.split.right.filter(|_| plays && !self.browsing());
        right.map(usize::from)
    }

    /// The half of the pads that this one is in.
    fn half(pad: usize) -> usize {
        usize::from(pad % (2 * WIDE) >= WIDE)
    }

    /// The track that a pad plays, and the note.
    pub(super) fn voice(&self, project: &Project, pad: usize) -> (usize, u8) {
        let Some(right) = self.right_track() else {
            return (self.track, self.key(project, pad));
        };
        let half = Self::half(pad);
        let track = if half == 0 { self.track } else { right };
        let (top, column) = (pad < 2 * WIDE, pad % WIDE);
        let key = if pads(project.tracks[track].kind) > 0 {
            // A kit's first sounds are on top, as on all pads.
            let place = if top { column } else { WIDE + column };
            FIRST_PAD + self.split.bank[half] * HALF + place as u8
        } else {
            // Low notes are on the bottom row.
            let place = if top { WIDE + column } else { column };
            scale::pad_key(project, place, self.octave[track])
        };
        (track, key)
    }

    /// Remember which half was played.
    pub(super) fn played_half(&mut self, pad: usize) {
        self.split.last = Self::half(pad);
    }

    /// Up and Down on the Tracks page move the half that was played last. False when the
    /// pads aren't split.
    pub(super) fn move_half(&mut self, up: bool, project: &Project) -> bool {
        let Some(right) = self.right_track() else {
            return false;
        };
        let half = self.split.last;
        let track = if half == 0 { self.track } else { right };
        if pads(project.tracks[track].kind) > 0 {
            self.split.bank[half] = u8::from(up);
            let first = self.split.bank[half] * HALF + 1;
            let message = text(format_args!("Sounds {first} to {}", first + HALF - 1));
            self.say(message.as_str());
        } else {
            let octave = &mut self.octave[track];
            *octave = (*octave + if up { 1 } else { -1 }).clamp(-3, 4);
            let message = text(format_args!("Octave {octave} on track {}", track + 1));
            self.say(message.as_str());
        }
        true
    }
}
