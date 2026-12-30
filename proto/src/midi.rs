//! MIDI as it comes in on a wire (#58): bytes, turned into what the groovebox does with
//! them. One [`Parser`] for each wire.

const SUSTAIN: u8 = 64;

/// What we listen to. Every channel counts the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    NoteOn {
        key: u8,
        velocity: u8,
    },
    NoteOff {
        key: u8,
    },
    /// The sustain pedal went down or up.
    Sustain(bool),
    /// 24 of these to a beat.
    Clock,
    Start,
    Continue,
    Stop,
}

#[derive(Debug, Clone, Copy)]
pub struct Parser {
    /// The last status byte of a channel, which further data belongs to. 0 for none.
    status: u8,
    first: Option<u8>,
}

impl Parser {
    pub const NEW: Self = Self {
        status: 0,
        first: None,
    };

    pub fn push(&mut self, byte: u8) -> Option<Message> {
        // Clock and the like may come between the bytes of another message.
        if byte >= 0xF8 {
            return match byte {
                0xF8 => Some(Message::Clock),
                0xFA => Some(Message::Start),
                0xFB => Some(Message::Continue),
                0xFC => Some(Message::Stop),
                _ => None,
            };
        }
        if byte >= 0x80 {
            // What isn't for a channel ends the running status, and its data is skipped.
            self.status = if byte < 0xF0 { byte } else { 0 };
            self.first = None;
            return None;
        }
        let kind = self.status >> 4;
        // Program change and channel pressure have one data byte.
        if self.status == 0 || kind == 0xC || kind == 0xD {
            return None;
        }
        let Some(first) = self.first.take() else {
            self.first = Some(byte);
            return None;
        };
        match kind {
            0x9 if byte > 0 => Some(Message::NoteOn {
                key: first,
                velocity: byte,
            }),
            0x8 | 0x9 => Some(Message::NoteOff { key: first }),
            0xB if first == SUSTAIN => Some(Message::Sustain(byte >= 64)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Vec<Message> {
        let mut parser = Parser::NEW;
        bytes.iter().filter_map(|&byte| parser.push(byte)).collect()
    }

    fn on(key: u8, velocity: u8) -> Message {
        Message::NoteOn { key, velocity }
    }

    #[test]
    fn notes_with_and_without_their_status() {
        let off = Message::NoteOff { key: 60 };
        assert_eq!(read(&[0x90, 60, 100, 61, 1]), [on(60, 100), on(61, 1)]);
        assert_eq!(read(&[0x83, 60, 64]), [off]);
        assert_eq!(read(&[0x9F, 60, 0]), [off]);
        // Data without a status is nothing.
        assert_eq!(read(&[60, 100]), []);
    }

    #[test]
    fn other_messages_stay_out_of_the_way() {
        // A clock tick inside a note.
        let ticked = [Message::Clock, on(60, 100)];
        assert_eq!(read(&[0x90, 0xF8, 60, 0xFE, 100]), ticked);
        // System exclusive, a program change and another controller.
        assert_eq!(read(&[0xF0, 1, 2, 3, 0xF7, 4, 5]), []);
        assert_eq!(read(&[0xC0, 5, 6, 0xB0, 1, 127]), []);
        assert_eq!(
            read(&[0xB0, 64, 127, 64, 0]),
            [Message::Sustain(true), Message::Sustain(false)]
        );
    }
}
