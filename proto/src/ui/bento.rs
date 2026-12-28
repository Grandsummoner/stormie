//! The bento's pads, buttons and knobs, as its second chip reports them, turned into what
//! the screens take: a pad goes down with a velocity, a knob turns by steps. And the other
//! way, what the screens want lit as the lights it shows.

use core::fmt::Write;

use super::{Lit, Studio, Ui};
use crate::controls::{Controls, Lights};

/// A pad's push is measured over this many messages, about 6 ms, before it sounds.
const MEASURE: u8 = 3;
/// The push of a hard hit.
const HARD: f32 = 40_000.0;
/// Hundredths of a degree for one step of a knob.
const KNOB_STEP: i32 = 300;

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

#[derive(Debug, Clone, Copy, Default)]
struct Push {
    /// Messages since it went down.
    reads: u8,
    /// The hardest push while it was measured, which is what sounds.
    peak: u16,
    /// The screens were told that it is down.
    told: bool,
}

pub struct Hands {
    buttons: u16,
    knobs: [u16; 8],
    /// Knob movement that is less than a step so far.
    rest: [i32; 8],
    /// The knobs' positions mean nothing yet.
    fresh: bool,
    pads: [Push; 16],
}

impl Default for Hands {
    fn default() -> Self {
        Self::new()
    }
}

impl Hands {
    pub const fn new() -> Self {
        Self {
            buttons: 0,
            knobs: [0; 8],
            rest: [0; 8],
            fresh: true,
            pads: [Push {
                reads: 0,
                peak: 0,
                told: false,
            }; 16],
        }
    }

    /// After a break in the messages: the second chip may have started over, and then
    /// the knobs count from 0 again.
    pub fn resync(&mut self) {
        self.fresh = true;
    }

    /// These buttons were down before, for something else: only letting go of them counts.
    pub fn already_down(&mut self, buttons: u16) {
        self.buttons = buttons;
    }

    /// Take a message from the second chip.
    pub fn controls(
        &mut self,
        new: &Controls,
        ui: &mut Ui,
        studio: &mut Studio,
        say: &mut impl Write,
    ) {
        if self.fresh {
            self.fresh = false;
            (self.knobs, self.rest) = (new.knobs, [0; 8]);
        }
        let changed = new.buttons ^ self.buttons;
        self.buttons = new.buttons;
        for button in (0..16).filter(|button| changed >> button & 1 != 0) {
            ui.button(button, new.buttons >> button & 1 != 0, studio);
        }
        for (n, &push) in new.pads.iter().enumerate() {
            self.pad(n, push, ui, studio, say);
        }
        for n in 0..8 {
            // The shortest way round.
            let moved = (i32::from(new.knobs[n]) - i32::from(self.knobs[n]) + 54_000) % 36_000;
            self.rest[n] += moved - 18_000;
            self.knobs[n] = new.knobs[n];
            let steps = self.rest[n] / KNOB_STEP;
            if steps != 0 {
                self.rest[n] -= steps * KNOB_STEP;
                ui.knob(n, steps, studio);
            }
        }
    }

    fn pad(&mut self, n: usize, push: u16, ui: &mut Ui, studio: &mut Studio, say: &mut impl Write) {
        let pad = &mut self.pads[n];
        ui.pad_reading(n, push);
        let levels = ui.extras.levels[n];
        let held = pad.reads > 0;
        let down = push >= if held { levels.release } else { levels.press };
        if down && pad.reads < MEASURE {
            pad.reads += 1;
            pad.peak = pad.peak.max(push);
        }
        // Tell the screens once measured, or when a short tap is already over.
        if pad.reads > 0 && !pad.told && (pad.reads == MEASURE || !down) {
            (pad.reads, pad.told) = (MEASURE, true);
            let loud = libm::sqrtf((f32::from(pad.peak) / HARD).min(1.0));
            let velocity = ((loud * 127.0) as u8).max(20);
            ui.pad(n, velocity, studio);
            let _ = write!(say, "# groove pad {}", n + 1);
            if let Some((track, key)) = ui.sounding(n) {
                let name = NOTE_NAMES[usize::from(key % 12)];
                let octave = i32::from(key / 12) - 2;
                let _ = write!(say, " {name}{octave} on track {}", track + 1);
            }
            let _ = write!(say, " velocity {velocity}\r\n");
        }
        if !down && self.pads[n].told {
            ui.pad(n, 0, studio);
            self.pads[n] = Push::default();
        }
    }
}

/// A colour of the screen as one of a light, 8 bits each of red, green and blue.
fn light(pixel: u16) -> u32 {
    let pixel = u32::from(pixel);
    let (red, green, blue) = (pixel >> 11, pixel >> 5 & 0x3F, pixel & 0x1F);
    (red << 3 | red >> 2) << 16 | (green << 2 | green >> 4) << 8 | (blue << 3 | blue >> 2)
}

/// What the screens want lit, as a message for the second chip takes it.
pub fn lights(lit: &Lit, percent: u8) -> Lights {
    let mut buttons = 0;
    for (n, on) in lit.buttons.iter().enumerate() {
        buttons |= u16::from(*on) << n;
    }
    Lights {
        brightness: u32::from(percent.min(100)) * 10,
        buttons,
        pads: core::array::from_fn(|n| light(lit.pads[n])),
    }
}
