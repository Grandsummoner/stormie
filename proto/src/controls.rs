//! The messages between the main chip and the second chip, which reads the pads, knobs and
//! buttons and drives their lights. 72 bytes each way, at the same time:
//!
//! | Bytes | To the second chip | From the second chip |
//! |---|---|---|
//! | 0-1 | kind, 2 | kind, 3 |
//! | 2-3 | length, 66 | length, 60 |
//! | 4-5 | a counter that stock never counts | the same |
//! | 8 | brightness, 0 to 1000 (4 bytes) | buttons, the first in the top bit (2 bytes) |
//! | 10 | | 8 knobs, hundredths of a degree from -18000, less to the right (2 bytes each) |
//! | 12 | lights on or off, buttons in the order of [`BUTTON_LIGHTS`], then pads (4 bytes) | |
//! | 16, 32, 48 | red, green, blue of the 16 pads | |
//! | 26 | | 16 pads, 0 to 65535 (2 bytes each) |
//! | 64 | how hard a pad must be pushed, 0 = its own default | |
//! | 68-71 | [`checksum`] of the rest | the same |
//!
//! The bento2.bin of tools/patch_controller.py also answers a question of ours, kind 0x5A01,
//! with 32 bytes of the second chip's memory. The address is at bytes 8-11. The reply is a
//! normal one, except: the bytes read at 26-57, where the pads are, the address at 60-63, and
//! at 64-67 whether it was read. Stock's bento2.bin ignores the question and has 0 there.
//!
//! After the second chip started over it only listens to the first message, so the answer
//! to that one means nothing. Then come a few empty messages.

use crate::second_chip::Lamps;

pub const MESSAGE_LEN: usize = 72;
pub type Message = [u8; MESSAGE_LEN];
const CRC_AT: usize = 68;
const COUNTER: core::ops::Range<usize> = 4..6;
const PEEK_KIND: u16 = 0x5A01;
/// How much one question gets.
pub const PEEK_LEN: usize = 32;
const PEEK_DATA: core::ops::Range<usize> = 26..58;
const PEEK_ADDRESS: core::ops::Range<usize> = 60..64;
const PEEK_STATUS: core::ops::Range<usize> = 64..68;
const PEEK_READ: u32 = 0x5244_0001;
const PEEK_REFUSED: u32 = 0x5244_0002;

/// What is printed on each button.
pub const BUTTON_NAMES: [&str; 16] = [
    "Left", "Up", "Tracks", "Launch", "Song", "Mixer", "FX", "Proj", "Down", "Right", "Inst",
    "Seq", "Scene", "Rec", "Stop", "Play",
];

/// The number of each button's light. Measured, and the same as in stock's disk mode, which
/// counts them from the other end.
const BUTTON_LIGHTS: [u8; 16] = [8, 9, 10, 11, 12, 14, 15, 13, 0, 1, 2, 3, 4, 7, 5, 6];

/// Stock's own kind of CRC-32: it shifts signed numbers, so the result is not the common one.
pub fn checksum(data: &[u8]) -> u32 {
    let mut crc = -1i32;
    for byte in data {
        crc ^= i32::from(*byte);
        for _ in 0..8 {
            let flip = if crc & 1 != 0 {
                0xEDB8_8320u32 as i32
            } else {
                0
            };
            crc = crc >> 1 ^ flip;
        }
    }
    !crc as u32
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Controls {
    /// Bit n is button n.
    pub buttons: u16,
    /// Hundredths of a degree, 0 to 35999, more to the right. They turn without end, and
    /// start at 0 wherever they are when the second chip starts.
    pub knobs: [u16; 8],
    /// How hard each pad is pushed. 0 is not at all.
    pub pads: [u16; 16],
}

/// Stock fills in the counter after the checksum, so that was made with a 0 there, unless
/// the same message is sent again.
fn undamaged(message: &Message) -> bool {
    let good = |message: &Message| checksum(&message[..CRC_AT]).to_le_bytes() == message[CRC_AT..];
    let mut without_counter = *message;
    without_counter[COUNTER].fill(0);
    good(message) || good(&without_counter)
}

/// Asks a patched second chip for the [`PEEK_LEN`] bytes at `address`, a multiple of that.
pub fn peek_question(address: u32) -> Message {
    let mut message = [0; MESSAGE_LEN];
    message[..2].copy_from_slice(&PEEK_KIND.to_le_bytes());
    message[2] = 4;
    message[COUNTER].copy_from_slice(&1u16.to_le_bytes());
    message[8..12].copy_from_slice(&address.to_le_bytes());
    let crc = checksum(&message[..CRC_AT]);
    message[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
    message
}

/// None: this is not the answer to the question about `address`, or not yet. Some(None):
/// the chip refused to read there.
pub fn peek_answer(message: &Message, address: u32) -> Option<Option<[u8; PEEK_LEN]>> {
    if !undamaged(message) || message[PEEK_ADDRESS] != address.to_le_bytes() {
        return None;
    }
    let status = u32::from_le_bytes(message[PEEK_STATUS].try_into().ok()?);
    match status {
        PEEK_READ => Some(Some(message[PEEK_DATA].try_into().ok()?)),
        PEEK_REFUSED => Some(None),
        _ => None,
    }
}

/// What stock's bento2.bin 1.0.15 and ours put into the counter's place: who it is.
pub const STOCK_SECOND: u16 = 15;
pub const OUR_SECOND: u16 = 1000;

/// The second chip's side: the message with what it read. The angles are as it counts them.
pub fn reading(buttons: u16, angles: &[i16; 8], pads: &[u16; 16]) -> Message {
    let mut message = [0; MESSAGE_LEN];
    (message[0], message[2]) = (3, 60);
    message[8..10].copy_from_slice(&buttons.reverse_bits().to_le_bytes());
    for (to, angle) in message[10..26].as_chunks_mut().0.iter_mut().zip(angles) {
        *to = angle.to_le_bytes();
    }
    for (to, pad) in message[26..58].as_chunks_mut().0.iter_mut().zip(pads) {
        *to = pad.to_le_bytes();
    }
    let crc = checksum(&message[..CRC_AT]);
    message[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
    // As stock does: not in the checksum.
    message[COUNTER].copy_from_slice(&OUR_SECOND.to_le_bytes());
    message
}

/// Where our second chip says in [`reading`] that its sends stopped, in bytes that are
/// otherwise 0.
pub const REPORT: core::ops::Range<usize> = 58..68;

/// [`reading`] with that in it.
pub fn with_report(mut message: Message, report: [u8; 10]) -> Message {
    message[REPORT].copy_from_slice(&report);
    message[COUNTER].copy_from_slice(&[0; 2]);
    let crc = checksum(&message[..CRC_AT]);
    message[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
    message[COUNTER].copy_from_slice(&OUR_SECOND.to_le_bytes());
    message
}

/// The second chip's side of [`Lights::message`]: how long each light is lit, and how hard a
/// pad must be pushed. None if it is damaged or something else, as stock's reverb settings.
pub fn parse_lights(message: &Message) -> Option<(Lamps, i16)> {
    let kind = u16::from_le_bytes([message[0], message[1]]);
    if !undamaged(message) || kind != 2 {
        return None;
    }
    let long = |at: usize| u32::from_le_bytes([0, 1, 2, 3].map(|n| message[at + n]));
    let (brightness, on) = (long(8).min(1000), long(12));
    let is_on = |light: usize| on & 0x8000_0000 >> light != 0;
    // Buttons that are off are dim, so that they can be read.
    let buttons = core::array::from_fn(|light| if is_on(light) { 16 } else { 2 });
    let pads = core::array::from_fn(|pad| {
        let color = |at: usize| u32::from(message[at + pad]) * brightness / 16_000;
        [16, 32, 48].map(|at| if is_on(16 + pad) { color(at) as u8 } else { 0 })
    });
    let press = i16::from_le_bytes([message[64], message[65]]);
    Some((Lamps { buttons, pads }, press))
}

/// Which program the second chip runs, from any message of it but an empty one.
pub fn second_program(message: &Message) -> Option<u16> {
    let version = u16::from_le_bytes([message[4], message[5]]);
    (undamaged(message) && version != 0).then_some(version)
}

/// None is an empty message.
pub fn parse_controls(message: &Message) -> Result<Option<Controls>, &'static str> {
    let word = |at: usize| u16::from_le_bytes([message[at], message[at + 1]]);
    if !undamaged(message) {
        return Err("damaged");
    }
    match (word(0), word(2)) {
        (0, _) => return Ok(None),
        (3, 60) => {}
        _ => return Err("unknown message"),
    }
    let mut knobs = [0; 8];
    for (n, knob) in knobs.iter_mut().enumerate() {
        *knob = (18000 - i32::from(word(10 + n * 2) as i16)).rem_euclid(36000) as u16;
    }
    let mut pads = [0; 16];
    // In the answer to a question, what was read is where the pads are. Anything else there
    // is a report ([`REPORT`]).
    let status = u32::from_le_bytes([64, 65, 66, 67].map(|at| message[at]));
    if ![PEEK_READ, PEEK_REFUSED].contains(&status) {
        for (n, pad) in pads.iter_mut().enumerate() {
            *pad = word(26 + n * 2);
        }
    }
    Ok(Some(Controls {
        buttons: word(8).reverse_bits(),
        knobs,
        pads,
    }))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lights {
    /// 0 to 1000, for the pads.
    pub brightness: u32,
    /// Bit n is button n. Off is only dim.
    pub buttons: u16,
    /// 0xRRGGBB. The second chip only shows 16 steps of each.
    pub pads: [u32; 16],
}

impl Lights {
    pub fn message(&self) -> Message {
        let mut message = [0; MESSAGE_LEN];
        message[0] = 2;
        message[2] = 66;
        message[COUNTER].copy_from_slice(&1u16.to_le_bytes());
        message[8..12].copy_from_slice(&self.brightness.min(1000).to_le_bytes());
        let mut on = 0u32;
        for (n, light) in BUTTON_LIGHTS.iter().enumerate() {
            if self.buttons >> n & 1 != 0 {
                on |= 0x8000_0000 >> light;
            }
        }
        for (n, color) in self.pads.iter().enumerate() {
            let [_, red, green, blue] = color.to_be_bytes();
            message[16 + n] = red;
            message[32 + n] = green;
            message[48 + n] = blue;
            if *color != 0 {
                on |= 0x8000 >> n;
            }
        }
        message[12..16].copy_from_slice(&on.to_le_bytes());
        let crc = checksum(&message[..CRC_AT]);
        message[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
        message
    }
}

/// The way out: Stop and Play, held together, restart into stock.
#[derive(Default)]
pub struct WayOut {
    since: Option<u32>,
}

impl WayOut {
    const BUTTONS: u16 = 1 << 14 | 1 << 15;
    pub const HOLD_MS: u32 = 3_000;

    /// True once they have been held long enough.
    pub fn held(&mut self, controls: &Controls, now: u32) -> bool {
        if controls.buttons & Self::BUTTONS != Self::BUTTONS {
            self.since = None;
            return false;
        }
        now.wrapping_sub(*self.since.get_or_insert(now)) >= Self::HOLD_MS
    }
}

/// The power button, which goes to the main chip and not to the second one.
#[derive(Default)]
pub struct PowerButton {
    /// A button that is down from the start doesn't count.
    seen_up: bool,
    since: Option<u32>,
}

impl PowerButton {
    /// Held this long, then let go: turn off.
    pub const OFF_MS: u32 = 2_000;
    /// While off, held this long: turn on. A shorter press shows the battery.
    pub const ON_MS: u32 = 1_000;
    /// Shorter than this is the contact bouncing.
    pub const PRESS_MS: u32 = 50;

    /// How long the button has been down now.
    pub fn down_for(&self, now: u32) -> Option<u32> {
        self.since.map(|since| now.wrapping_sub(since))
    }

    /// How long the button was down, once, when it is let go.
    pub fn released(&mut self, down: bool, now: u32) -> Option<u32> {
        if !down {
            self.seen_up = true;
            return self.since.take().map(|since| now.wrapping_sub(since));
        }
        if self.seen_up {
            self.since.get_or_insert(now);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_understand_each_other() {
        let angles = [-18000, 17999, 0, 1, -1, 500, -500, 18000];
        let pads = core::array::from_fn(|pad| pad as u16 * 4000);
        let message = reading(0x8421, &angles, &pads);
        let got = parse_controls(&message).unwrap().unwrap();
        assert_eq!((got.buttons, got.pads), (0x8421, pads));
        assert_eq!(second_program(&message), Some(OUR_SECOND));
        assert_eq!(got.knobs, [0, 1, 18000, 17999, 18001, 17500, 18500, 0]);

        let lights = Lights {
            brightness: 500,
            buttons: 1 | 1 << 7,
            pads: core::array::from_fn(|pad| 0x10_FF00 * u32::from(pad == 3)),
        };
        let (lamps, press) = parse_lights(&lights.message()).unwrap();
        let bright: Vec<_> = (0..16).filter(|n| lamps.buttons[*n] == 16).collect();
        assert_eq!((bright, press), (vec![8, 13], 0));
        assert_eq!((lamps.pads[3], lamps.pads[4]), ([0, 7, 0], [0; 3]));
        let mut damaged = lights.message();
        damaged[20] ^= 1;
        assert!(parse_lights(&damaged).is_none() && parse_lights(&message).is_none());
    }

    /// After a crash of the sends the pads still work.
    #[test]
    fn a_report_leaves_the_pads_alone() {
        let pads = [1234; 16];
        let report = [1, 2, 0, 2, 0, 0, 0x34, 0x12, 0, 0x90];
        let message = with_report(reading(1, &[0; 8], &pads), report);
        let got = parse_controls(&message).unwrap().unwrap();
        assert_eq!((got.buttons, got.pads), (1, pads));
        assert_eq!(second_program(&message), Some(OUR_SECOND));
    }

    #[test]
    fn power_button_counts_from_press_to_release() {
        let mut button = PowerButton::default();
        // Down from the start.
        assert_eq!(button.released(true, 0), None);
        assert_eq!(button.released(false, 5_000), None);
        assert_eq!(button.released(true, 6_000), None);
        assert_eq!(button.released(true, 8_000), None);
        assert_eq!(button.released(false, 8_500), Some(2_500));
        assert_eq!(button.released(false, 8_600), None);
    }

    fn example(crc_with_counter: bool) -> Message {
        let mut message = [0; MESSAGE_LEN];
        message[0] = 3;
        message[2] = 60;
        message[8..10].copy_from_slice(&0x8001u16.to_le_bytes());
        message[10..12].copy_from_slice(&(-18000i16).to_le_bytes());
        message[24..26].copy_from_slice(&17999i16.to_le_bytes());
        message[26..28].copy_from_slice(&1024u16.to_le_bytes());
        message[56..58].copy_from_slice(&65535u16.to_le_bytes());
        if crc_with_counter {
            message[4] = 15;
        }
        let crc = checksum(&message[..68]);
        message[68..].copy_from_slice(&crc.to_le_bytes());
        message[4] = 15;
        message
    }

    #[test]
    fn way_out() {
        let with = |names: &[&str]| Controls {
            buttons: (0..16)
                .filter(|n| names.contains(&BUTTON_NAMES[*n]))
                .fold(0, |all, n| all | 1 << n),
            ..Controls::default()
        };
        let (both, one) = (with(&["Stop", "Play"]), with(&["Stop"]));
        let mut out = WayOut::default();
        let start = u32::MAX - 1000; // the time may wrap
        assert!(!out.held(&both, start));
        assert!(!out.held(&both, start.wrapping_add(2999)));
        assert!(!out.held(&one, start.wrapping_add(3000)));
        assert!(!out.held(&both, start.wrapping_add(3001)));
        assert!(!out.held(&both, start.wrapping_add(6000)));
        assert!(out.held(&both, start.wrapping_add(6001)));
    }

    #[test]
    fn controls() {
        for crc_with_counter in [false, true] {
            let controls = parse_controls(&example(crc_with_counter)).unwrap().unwrap();
            assert_eq!(controls.buttons, 0x8001);
            assert_eq!(
                (controls.knobs[0], controls.knobs[1], controls.knobs[7]),
                (0, 18000, 1)
            );
            assert_eq!(
                (controls.pads[0], controls.pads[1], controls.pads[15]),
                (1024, 0, 65535)
            );
        }
    }

    #[test]
    fn first_button_is_the_top_bit() {
        let mut message = example(false);
        message[4..10].copy_from_slice(&[0, 0, 0, 0, 0, 0x80]);
        let crc = checksum(&message[..68]);
        message[68..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(parse_controls(&message).unwrap().unwrap().buttons, 1);
    }

    #[test]
    fn damaged_messages_are_refused() {
        let good = example(false);
        for at in (0..72).filter(|at| !COUNTER.contains(at)) {
            let mut bad = good;
            bad[at] ^= 0x10;
            assert!(parse_controls(&bad).is_err(), "byte {at}");
        }
        assert!(parse_controls(&[0; 72]).is_err());
        assert!(parse_controls(&[0xFF; 72]).is_err());
    }

    #[test]
    fn question_and_answer() {
        let question = peek_question(0x0800_0020);
        assert_eq!(question[..4], [0x01, 0x5A, 4, 0]);
        assert_eq!(question[8..12], [0x20, 0, 0, 8]);
        assert_eq!(question[68..], checksum(&question[..68]).to_le_bytes());

        let mut reply = example(false);
        reply[26..58].copy_from_slice(&[7; 32]);
        reply[60..64].copy_from_slice(&0x0800_0020u32.to_le_bytes());
        for (status, want) in [
            (0x5244_0001u32, Some(Some([7; 32]))),
            (0x5244_0002, Some(None)),
        ] {
            reply[4..6].fill(0);
            reply[64..68].copy_from_slice(&status.to_le_bytes());
            let crc = checksum(&reply[..68]);
            reply[68..].copy_from_slice(&crc.to_le_bytes());
            reply[4] = 15;
            assert_eq!(peek_answer(&reply, 0x0800_0020), want);
            assert_eq!(peek_answer(&reply, 0x0800_0040), None, "another address");
            let controls = parse_controls(&reply).unwrap().unwrap();
            assert_eq!((controls.buttons, controls.pads), (0x8001, [0; 16]));
        }
        assert_eq!(peek_answer(&example(false), 0), None, "a normal reply");
        reply[30] ^= 1;
        assert_eq!(peek_answer(&reply, 0x0800_0020), None, "damaged");
    }

    #[test]
    fn empty_message() {
        let mut message = [0; 72];
        message[68..].copy_from_slice(&0xF5D0_A910u32.to_le_bytes());
        assert_eq!(parse_controls(&message), Ok(None));
        // The first answer from the real bento after a silence.
        message[68..].copy_from_slice(&[0x49, 0x1E, 0x40, 0x01]);
        assert!(parse_controls(&message).is_err());
    }

    /// Which light is where, seen on the real bento.
    #[test]
    fn each_button_has_its_own_light() {
        const LIGHT_NAMES: [&str; 16] = [
            "Down", "Right", "Inst", "Seq", "Scene", "Stop", "Play", "Rec", "Left", "Up", "Tracks",
            "Launch", "Song", "Proj", "Mixer", "FX",
        ];
        for (button, light) in BUTTON_LIGHTS.iter().enumerate() {
            assert_eq!(BUTTON_NAMES[button], LIGHT_NAMES[usize::from(*light)]);
        }
    }

    #[test]
    fn lights() {
        let mut lights = Lights {
            brightness: 5000,
            buttons: 1 << 2,
            ..Default::default()
        };
        lights.pads[0] = 0xFF8001;
        lights.pads[15] = 0x000020;
        let message = lights.message();
        assert_eq!(message[..4], [2, 0, 66, 0]);
        assert_eq!(message[8..12], 1000u32.to_le_bytes());
        assert_eq!(message[12..16], 0x0020_8001u32.to_le_bytes());
        assert_eq!((message[16], message[32], message[48]), (0xFF, 0x80, 0x01));
        assert_eq!((message[31], message[47], message[63]), (0, 0, 0x20));
        assert_eq!(message[68..], checksum(&message[..68]).to_le_bytes());
    }
}
