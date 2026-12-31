//! MIDI notes that the sequencer sends, for tracks that have a channel. A queue that the
//! main loop empties.

const QUEUE: usize = 32;
const SOUNDING: usize = 16;

#[derive(Debug)]
pub struct MidiOut {
    queue: [[u8; 3]; QUEUE],
    first: usize,
    count: usize,
    /// Notes to end: status, key and the ticks left. A key of 0 ticks is free.
    sounding: [(u8, u8, u32); SOUNDING],
}

impl MidiOut {
    pub const NEW: Self = Self {
        queue: [[0; 3]; QUEUE],
        first: 0,
        count: 0,
        sounding: [(0, 0, 0); SOUNDING],
    };

    fn push(&mut self, message: [u8; 3]) {
        if self.count < QUEUE {
            self.queue[(self.first + self.count) % QUEUE] = message;
            self.count += 1;
        }
    }

    /// Start a note on a channel from 1 to 16, to end after this many ticks. When too many
    /// sound at once it is left out, so that none is left hanging.
    pub fn note(&mut self, channel: u8, key: u8, velocity: u8, ticks: u32) {
        let off = 0x80 | (channel.clamp(1, 16) - 1);
        let key = key.min(127);
        for note in &mut self.sounding {
            if note.2 > 0 && note.0 == off && note.1 == key {
                note.2 = 0;
                self.push([off, key, 0]);
                break;
            }
        }
        if let Some(free) = self.sounding.iter_mut().find(|note| note.2 == 0) {
            *free = (off, key, ticks.max(1));
            self.push([off | 0x10, key, velocity.clamp(1, 127)]);
        }
    }

    /// A tick of the sequencer went by.
    pub fn tick(&mut self) {
        for n in 0..SOUNDING {
            let (off, key, left) = self.sounding[n];
            if left > 0 {
                self.sounding[n].2 = left - 1;
                if left == 1 {
                    self.push([off, key, 0]);
                }
            }
        }
    }

    /// End every note, as at Stop.
    pub fn silence(&mut self) {
        for n in 0..SOUNDING {
            let (off, key, left) = self.sounding[n];
            if left > 0 {
                self.sounding[n].2 = 0;
                self.push([off, key, 0]);
            }
        }
    }

    pub fn pop(&mut self) -> Option<[u8; 3]> {
        if self.count == 0 {
            return None;
        }
        let message = self.queue[self.first];
        self.first = (self.first + 1) % QUEUE;
        self.count -= 1;
        Some(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_starts_and_ends() {
        let mut out = MidiOut::NEW;
        out.note(2, 60, 100, 2);
        assert_eq!(out.pop(), Some([0x91, 60, 100]));
        out.tick();
        assert_eq!(out.pop(), None);
        out.tick();
        assert_eq!(out.pop(), Some([0x81, 60, 0]));
    }
}
