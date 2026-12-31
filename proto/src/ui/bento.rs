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

/// The velocity curves (#185): how hard a pad has to be hit for how loud a note.
pub const CURVES: [&str; 4] = ["Soft", "Medium", "Hard", "Full"];
/// The usual one.
pub const MEDIUM: u8 = 1;

/// A note's velocity for the strongest reading of a hit.
fn velocity(peak: u16, curve: u8) -> u8 {
    let hit = (f32::from(peak) / HARD).min(1.0);
    let loud = match curve {
        0 => libm::sqrtf(libm::sqrtf(hit)),
        1 => libm::sqrtf(hit),
        2 => hit,
        _ => 1.0,
    };
    ((loud * 127.0) as u8).max(20)
}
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
            let velocity = velocity(pad.peak, ui.extras.curve);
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

/// Below this setting the second chip would turn lit pads off (#144).
const DIMMED_BELOW: u32 = 25;

/// A pad's colour, dimmed to a low `percent`, on the 16 steps that the second chip shows.
/// It rounds down, so here the steps are chosen instead: a lit pad keeps at least one,
/// and a bright one two, so that it still differs from a dim one. The other channels keep
/// their share of the brightest one.
fn dimmed(color: u32, percent: u32) -> u32 {
    let [_, red, green, blue] = color.to_be_bytes().map(u32::from);
    let top = red.max(green).max(blue);
    if top == 0 || percent == 0 {
        return 0;
    }
    let least = if top < 128 { 1 } else { 2 };
    let step = (top * percent / 1600).max(least);
    let [red, green, blue] = [red, green, blue].map(|part| (part * step + top / 2) / top * 16);
    red << 16 | green << 8 | blue
}

/// What the screens want lit, as a message for the second chip takes it.
pub fn lights(lit: &Lit, percent: u8) -> Lights {
    let mut buttons = 0;
    for (n, on) in lit.buttons.iter().enumerate() {
        buttons |= u16::from(*on) << n;
    }
    let percent = u32::from(percent.min(100));
    let low = percent < DIMMED_BELOW;
    Lights {
        // Low down the colours are dimmed here, and the second chip shows them as they are.
        brightness: if low { 1000 } else { percent * 10 },
        buttons,
        pads: core::array::from_fn(|n| {
            let color = light(lit.pads[n]);
            if low {
                dimmed(color, percent)
            } else {
                color
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::parse_lights;

    #[test]
    fn the_velocity_curve_changes_how_loud_a_hit_is() {
        let at = |curve| velocity(10_000, curve);
        assert_eq!([at(0), at(1), at(2), at(3)], [89, 63, 31, 127]);
        // A hard hit is as loud as it gets on all of them, and no hit is silent.
        for curve in 0..CURVES.len() as u8 {
            assert_eq!(velocity(u16::MAX, curve), 127);
            assert!(velocity(100, curve) >= 20);
        }
    }

    /// The steps of red, green and blue that the second chip shows for a pad.
    fn shown(pixel: u16, percent: u8) -> [u8; 3] {
        let mut lit = Lit {
            buttons: [false; 16],
            pads: [0; 16],
        };
        lit.pads[3] = pixel;
        let (lamps, _) = parse_lights(&lights(&lit, percent).message()).unwrap();
        lamps.pads[3]
    }

    #[test]
    fn a_lit_pad_stays_lit_however_low_the_setting() {
        use crate::ui::canvas::{rgb, WHITE};
        let (dim, red) = (rgb(0x0030_3846), rgb(0x00FF_5D5A));
        for percent in 5..=100 {
            assert_ne!(shown(dim, percent), [0; 3], "dim at {percent}");
            assert!(shown(red, percent)[0] >= 2, "red at {percent}");
            assert!(shown(WHITE, percent) > shown(dim, percent), "at {percent}");
            assert_eq!(shown(0, percent), [0; 3]);
        }
        assert_eq!(shown(dim, 5), [1, 1, 1]);
        assert_eq!(shown(red, 5), [2, 1, 1]);
        // At full brightness as before.
        assert_eq!(shown(WHITE, 100), [15; 3]);
        assert_eq!(shown(red, 100), [15, 5, 5]);
        assert_eq!(shown(dim, 100), [3, 3, 4]);
        assert_eq!(shown(WHITE, 0), [0; 3]);
    }
}
