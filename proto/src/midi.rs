//! MIDI as it comes in on a wire (#58): bytes, turned into what the groovebox does with
//! them. One [`Parser`] for each wire.

const SUSTAIN: u8 = 64;
pub const MOD_WHEEL: u8 = 1;
pub const DATA: u8 = 6;
pub const TIMBRE: u8 = 74;
pub const PARAMETER_LOW: u8 = 100;
pub const PARAMETER_HIGH: u8 = 101;

/// What we listen to. Channels count from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    NoteOn {
        channel: u8,
        key: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        key: u8,
    },
    /// -8192 to 8191.
    Bend {
        channel: u8,
        value: i16,
    },
    /// Of the whole channel.
    Pressure {
        channel: u8,
        value: u8,
    },
    /// The mod wheel, the timbre, and what sets the bend ranges.
    Control {
        channel: u8,
        number: u8,
        value: u8,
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
        let channel = self.status & 0x0F;
        // Program change and channel pressure have one data byte.
        if self.status == 0 || kind == 0xC {
            return None;
        }
        if kind == 0xD {
            return Some(Message::Pressure {
                channel,
                value: byte,
            });
        }
        let Some(first) = self.first.take() else {
            self.first = Some(byte);
            return None;
        };
        match kind {
            0x9 if byte > 0 => Some(Message::NoteOn {
                channel,
                key: first,
                velocity: byte,
            }),
            0x8 | 0x9 => Some(Message::NoteOff {
                channel,
                key: first,
            }),
            0xB if first == SUSTAIN => Some(Message::Sustain(byte >= 64)),
            0xB => [MOD_WHEEL, DATA, TIMBRE, PARAMETER_LOW, PARAMETER_HIGH]
                .contains(&first)
                .then_some(Message::Control {
                    channel,
                    number: first,
                    value: byte,
                }),
            0xE => Some(Message::Bend {
                channel,
                value: (i16::from(byte) << 7 | i16::from(first)) - 8192,
            }),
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
        Message::NoteOn {
            channel: 0,
            key,
            velocity,
        }
    }

    #[test]
    fn notes_with_and_without_their_status() {
        let off = Message::NoteOff {
            channel: 0,
            key: 60,
        };
        assert_eq!(read(&[0x90, 60, 100, 61, 1]), [on(60, 100), on(61, 1)]);
        let on_the_fourth = Message::NoteOff {
            channel: 3,
            key: 60,
        };
        assert_eq!(read(&[0x83, 60, 64]), [on_the_fourth]);
        assert_eq!(read(&[0x90, 60, 0]), [off]);
        // Data without a status is nothing.
        assert_eq!(read(&[60, 100]), []);
    }

    #[test]
    fn what_shapes_a_note_has_its_channel() {
        let pressure = Message::Pressure {
            channel: 2,
            value: 90,
        };
        let bend = |value| Message::Bend { channel: 1, value };
        let slide = Message::Control {
            channel: 0,
            number: TIMBRE,
            value: 5,
        };
        assert_eq!(read(&[0xD2, 90]), [pressure]);
        assert_eq!(
            read(&[0xE1, 0, 64, 127, 127, 0, 0]),
            [bend(0), bend(8191), bend(-8192)]
        );
        assert_eq!(read(&[0xB0, 74, 5]), [slide]);
    }

    #[test]
    fn other_messages_stay_out_of_the_way() {
        // A clock tick inside a note.
        let ticked = [Message::Clock, on(60, 100)];
        assert_eq!(read(&[0x90, 0xF8, 60, 0xFE, 100]), ticked);
        // System exclusive, a program change and another controller.
        assert_eq!(read(&[0xF0, 1, 2, 3, 0xF7, 4, 5]), []);
        assert_eq!(read(&[0xC0, 5, 6, 0xB0, 7, 127]), []);
        assert_eq!(
            read(&[0xB0, 64, 127, 64, 0]),
            [Message::Sustain(true), Message::Sustain(false)]
        );
    }
}
