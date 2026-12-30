//! What a controller does to held keys besides holding them (#159): bend, pressure and
//! slide, per note from an MPE controller, or for all of them from any other.

use crate::midi::{self, Message};
use crate::moves::{Express, MIDDLE};

const CHANNELS: usize = 16;
/// Semitones of a whole bend: of one note with MPE, and otherwise. A controller can change
/// both.
const NOTE_RANGE: u8 = 48;
const ZONE_RANGE: u8 = 2;
/// The parameter numbers that we know.
const BEND_RANGE: [u8; 2] = [0, 0];
const CONFIGURATION: [u8; 2] = [0, 6];
const NO_PARAMETER: [u8; 2] = [127, 127];

#[derive(Debug, Clone, Copy)]
struct Channel {
    bend: i16,
    pressure: u8,
    slide: u8,
    /// Which parameter the next data is for.
    parameter: [u8; 2],
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Mpe {
    channels: [Channel; CHANNELS],
    /// The channel whose messages are for all notes, with MPE.
    master: u8,
    note_range: u8,
    zone_range: u8,
    wheel: u8,
    /// The last bend and pressure of any channel, which is what counts without MPE.
    bend: i16,
    pressure: u8,
}

impl Mpe {
    pub(super) const NEW: Self = Self {
        channels: [Channel {
            bend: 0,
            pressure: 0,
            slide: MIDDLE,
            parameter: NO_PARAMETER,
        }; CHANNELS],
        master: 0,
        note_range: NOTE_RANGE,
        zone_range: ZONE_RANGE,
        wheel: 0,
        bend: 0,
        pressure: 0,
    };

    /// Take in a message. False if it moves no key.
    pub(super) fn hear(&mut self, message: Message, mpe: bool) -> bool {
        match message {
            Message::Bend { channel, value } => {
                self.channels[usize::from(channel) % CHANNELS].bend = value;
                self.bend = value;
            }
            Message::Pressure { channel, value } => {
                self.channels[usize::from(channel) % CHANNELS].pressure = value;
                self.pressure = value;
            }
            Message::Control {
                channel,
                number,
                value,
            } => return self.control(channel, number, value, mpe),
            _ => return false,
        }
        true
    }

    fn control(&mut self, channel: u8, number: u8, value: u8, mpe: bool) -> bool {
        let of = &mut self.channels[usize::from(channel) % CHANNELS];
        match number {
            midi::MOD_WHEEL => self.wheel = value,
            midi::TIMBRE => of.slide = value,
            midi::PARAMETER_HIGH => of.parameter[0] = value,
            midi::PARAMETER_LOW => of.parameter[1] = value,
            _ => match of.parameter {
                BEND_RANGE => {
                    // Without MPE there is only the one range.
                    if mpe && channel != self.master {
                        self.note_range = value.min(96);
                    } else {
                        self.zone_range = value.min(96);
                    }
                }
                CONFIGURATION => {
                    (self.note_range, self.zone_range) = (NOTE_RANGE, ZONE_RANGE);
                    self.master = channel;
                }
                _ => return false,
            },
        }
        matches!(number, midi::MOD_WHEEL | midi::TIMBRE)
    }

    /// The pressure of a note ends with it.
    pub(super) fn let_go(&mut self, channel: u8, mpe: bool) {
        if mpe {
            self.channels[usize::from(channel) % CHANNELS].pressure = 0;
        }
    }

    /// What is done to a key on this channel now.
    pub(super) fn express(&self, channel: u8, mpe: bool) -> Express {
        // In 256ths of a semitone: a whole bend is 8192.
        let semitones = |bend: i16, range: u8| i32::from(bend) * i32::from(range) / 32;
        let of = &self.channels[usize::from(channel) % CHANNELS];
        let (bend, pressure, slide) = if mpe {
            let master = &self.channels[usize::from(self.master) % CHANNELS];
            let zone = semitones(master.bend, self.zone_range);
            if channel == self.master {
                (zone, of.pressure, MIDDLE)
            } else {
                let own = semitones(of.bend, self.note_range);
                (own + zone, of.pressure, of.slide)
            }
        } else {
            (semitones(self.bend, self.zone_range), self.pressure, MIDDLE)
        };
        Express {
            bend: bend.clamp(i16::MIN.into(), i16::MAX.into()) as i16,
            pressure,
            // The wheel pushes the same way as a slide upwards.
            slide: slide.saturating_add(self.wheel / 2).min(127),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bend(channel: u8, value: i16) -> Message {
        Message::Bend { channel, value }
    }

    fn control(mpe: &mut Mpe, channel: u8, number: u8, value: u8) {
        mpe.hear(
            Message::Control {
                channel,
                number,
                value,
            },
            true,
        );
    }

    #[test]
    fn a_note_bends_on_its_own_with_mpe_and_all_of_them_without() {
        let mut mpe = Mpe::NEW;
        mpe.hear(bend(2, 4096), true);
        assert_eq!(mpe.express(2, true).bend, 24 * 256);
        assert_eq!(mpe.express(3, true).bend, 0);
        mpe.hear(bend(0, -8192), true);
        assert_eq!(mpe.express(2, true).bend, 22 * 256);
        assert_eq!(mpe.express(3, true).bend, -2 * 256);
        assert_eq!(mpe.express(3, false).bend, -2 * 256);
    }

    #[test]
    fn a_controller_sets_the_ranges_and_a_new_zone_puts_them_back() {
        let mut mpe = Mpe::NEW;
        control(&mut mpe, 1, midi::PARAMETER_HIGH, 0);
        control(&mut mpe, 1, midi::PARAMETER_LOW, 0);
        control(&mut mpe, 1, midi::DATA, 24);
        mpe.hear(bend(1, 4096), true);
        assert_eq!(mpe.express(1, true).bend, 12 * 256);
        control(&mut mpe, 0, midi::PARAMETER_HIGH, 0);
        control(&mut mpe, 0, midi::PARAMETER_LOW, 6);
        control(&mut mpe, 0, midi::DATA, 15);
        assert_eq!(mpe.express(1, true).bend, 24 * 256);
    }
}
