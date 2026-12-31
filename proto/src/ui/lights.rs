//! What the lights of the buttons and pads show.

use super::canvas::*;
use super::*;

/// A lit pad that isn't the chosen one.
const DIM_PAD: u16 = rgb(0x0030_3846);

/// Which lights are on. A pad's light has a colour, 0 is off.
pub struct Lit {
    pub buttons: [bool; 16],
    pub pads: [u16; 16],
}

impl Ui {
    pub fn lights(&self, studio: &Studio) -> Lit {
        self.lights_of(studio.engine, studio.project)
    }

    /// The same, for a program that only has these at hand.
    pub fn lights_of(&self, engine: &Engine, project: &Project) -> Lit {
        let buttons = core::array::from_fn(|button| {
            Page::of_button(button) == Some(self.page)
                || self.buttons_down >> button & 1 != 0
                || (button == buttons::PLAY && engine.playing())
                || (button == buttons::REC && (self.recording || (self.seq16.on && self.seq16.rec)))
        });
        // Which pads have a sound, looked up once a track for all of them.
        let sounding = if matches!(self.page, Page::Tracks | Page::Inst | Page::Seq | Page::Fx) {
            let voices: [(usize, u8); 16] = core::array::from_fn(|pad| self.voice(project, pad));
            let keys = voices.map(|voice| voice.1);
            let left = project.tracks[self.track].sounding(&keys);
            match self.right_track() {
                None => left,
                Some(right) => {
                    let right_side = (0..16).filter(|pad| voices[*pad].0 == right);
                    let side = right_side.fold(0u16, |bits, pad| bits | 1 << pad);
                    left & !side | project.tracks[right].sounding(&keys) & side
                }
            }
        } else {
            0
        };
        let pads = core::array::from_fn(|pad| {
            if self.pads[pad].down {
                WHITE
            } else {
                self.pad_light(pad, engine, project, sounding)
            }
        });
        let pads = if self.seq16.on && self.seq16.rec {
            self.grid_lights(engine, project)
        } else {
            pads
        };
        Lit { buttons, pads }
    }

    fn pad_light(&self, pad: usize, engine: &Engine, project: &Project, sounding: u16) -> u16 {
        let column = pad % 8;
        let color = TRACK_COLORS[self.track];
        let top = pad < 8;
        let on = |lit: bool, color: u16| if lit { color } else { 0 };
        let scene = |pad: usize| {
            let exists = pad < usize::from(project.scene_count);
            on(exists, if pad == self.scene { WHITE } else { DIM_PAD })
        };
        match self.page {
            Page::Fx if self.effect_slot() == TRACKS => 0,
            Page::Mixer if top => on(self.muted >> column & 1 == 0, TRACK_COLORS[column]),
            Page::Mixer => on(self.soloed >> column & 1 != 0, AMBER),
            Page::Tracks | Page::Inst | Page::Seq | Page::Fx => {
                let (track, key) = self.voice(project, pad);
                // On a track of keys the root stands out. Split, each half has its track's
                // color, and a kit's is lit as a whole.
                let keys = pads(project.tracks[track].kind) == 0;
                let root = keys && scale::is_root(project, key);
                let split = self.right_track().is_some();
                let bright = root || split && !keys;
                let color = TRACK_COLORS[track];
                on(
                    sounding >> pad & 1 != 0,
                    if bright { color } else { DIM_PAD },
                )
            }
            Page::Launch if pad < PATTERNS => {
                let playing = engine.pattern(self.track) == pad;
                let empty = project.tracks[self.track].patterns[pad].count == 0;
                on(playing || !empty, if playing { color } else { DIM_PAD })
            }
            Page::Scene | Page::Song => scene(pad),
            Page::Launch | Page::Proj => 0,
        }
    }
}
