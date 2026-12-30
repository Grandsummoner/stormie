//! Keys played over MIDI (#58). They play the chosen track, and record like the pads.

use super::*;
use crate::midi::Message;

/// Keys held at once. One more lets the oldest go.
const HELD: usize = 16;

/// The keys that are down, or sounding on under the sustain pedal.
#[derive(Debug, Clone, Copy)]
pub(super) struct Keys {
    held: [Pad; HELD],
    /// Let go while the pedal was down: a bit for each of `held`.
    waiting: u16,
    pedal: bool,
    /// Where the next key goes if all are taken.
    oldest: u8,
}

impl Keys {
    pub(super) const NONE: Self = Self {
        held: [Pad::UP; HELD],
        waiting: 0,
        pedal: false,
        oldest: 0,
    };

    fn place_of(&self, key: u8) -> Option<usize> {
        let is = |held: &Pad| held.sounding.is_some_and(|(_, sounding)| sounding == key);
        self.held.iter().position(is)
    }
}

impl Ui {
    pub fn midi(&mut self, message: Message, studio: &mut Studio) {
        self.hands.touched();
        self.splash_until = 0;
        match message {
            Message::NoteOn { key, velocity } => self.key_down(key, velocity, studio),
            Message::NoteOff { key } => {
                let Some(place) = self.keys.place_of(key) else {
                    return;
                };
                if self.keys.pedal {
                    self.keys.waiting |= 1 << place;
                } else {
                    self.key_up(place, studio);
                }
            }
            Message::Sustain(down) => {
                self.keys.pedal = down;
                for place in 0..HELD {
                    if !down && self.keys.waiting >> place & 1 != 0 {
                        self.key_up(place, studio);
                    }
                }
            }
        }
    }

    #[cfg(test)]
    pub(super) fn keys_down(&self) -> usize {
        self.keys.held.iter().filter(|held| held.down).count()
    }

    fn key_down(&mut self, key: u8, velocity: u8, studio: &mut Studio) {
        if let Some(place) = self.keys.place_of(key) {
            self.key_up(place, studio);
        }
        let free = self.keys.held.iter().position(|held| !held.down);
        let place = free.unwrap_or_else(|| {
            let place = usize::from(self.keys.oldest) % HELD;
            self.keys.oldest = self.keys.oldest.wrapping_add(1);
            self.key_up(place, studio);
            place
        });
        // A kit's sounds are keys from 36 up, as most controllers' pads send them.
        self.keys.held[place] = self.sound(self.track, key, velocity, studio);
    }

    fn key_up(&mut self, place: usize, studio: &mut Studio) {
        self.keys.waiting &= !(1 << place);
        let held = core::mem::replace(&mut self.keys.held[place], Pad::UP);
        if held.down {
            self.silence(held, studio);
        }
    }
}
