//! Keys played over MIDI (#58). They play the chosen track, and record like the pads.

use super::*;
use crate::midi::Message;
use crate::midi_clock::{self, Follower};

/// What a clock from outside has said so far.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sync {
    follower: Follower,
    /// Start or Continue came: the next clock starts the sequencer.
    armed: bool,
    /// Clocks since the sequencer started with one.
    clocks: Option<u32>,
}

impl Sync {
    pub(super) const NONE: Self = Self {
        follower: Follower::NEW,
        armed: false,
        clocks: None,
    };
}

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
    /// Is a clock from outside coming in?
    pub fn follows_clock(&self, now: u32) -> bool {
        self.sync.follower.follows(now)
    }

    /// `now` is in milliseconds.
    pub fn midi(&mut self, message: Message, now: u32, studio: &mut Studio) {
        // A clock that runs all the time mustn't count as somebody playing.
        if message != Message::Clock {
            self.hands.touched();
            self.splash_until = 0;
        }
        match message {
            Message::Clock => self.clock(now, studio),
            Message::Start => {
                if studio.engine.playing() {
                    studio.engine.stop();
                }
                (self.playhead, self.sync.armed) = (0, true);
            }
            Message::Continue => self.sync.armed = true,
            Message::Stop => {
                (self.sync.armed, self.sync.clocks) = (false, None);
                if studio.engine.playing() {
                    studio.engine.stop();
                }
            }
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

    fn clock(&mut self, now: u32, studio: &mut Studio) {
        if let Some(tempo) = self.sync.follower.clock(now) {
            let tempo = tempo.clamp(400, 2400);
            // Not for every tenth that the measuring wobbles.
            if studio.project.tempo.abs_diff(tempo) > 1 {
                studio.project.tempo = tempo;
            }
        }
        if core::mem::take(&mut self.sync.armed) {
            // No count-in: whoever sends the clock is already playing.
            self.start_playing(false, studio);
            self.sync.clocks = Some(0);
            return;
        }
        let playing = studio.engine.playing() && studio.engine.counting() == 0;
        let Some(clocks) = self.sync.clocks.as_mut().filter(|_| playing) else {
            return;
        };
        *clocks += 1;
        // Where the song itself started, as the clock did.
        let ticks = studio.engine.ticks().saturating_sub(self.playhead * BAR);
        studio.engine.set_nudge(midi_clock::nudge(*clocks, ticks));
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
