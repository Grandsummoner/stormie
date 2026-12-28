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
                || (button == buttons::REC && self.recording)
        });
        // Which pads of the chosen track have a sound, looked up once for all of them.
        let sounding = if matches!(self.page, Page::Tracks | Page::Inst | Page::Seq | Page::Fx) {
            let keys = core::array::from_fn(|pad| self.key(project, pad));
            project.tracks[self.track].sounding(&keys)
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
            Page::Mixer if top => on(self.muted >> column & 1 == 0, TRACK_COLORS[column]),
            Page::Mixer => on(self.soloed >> column & 1 != 0, AMBER),
            Page::Tracks | Page::Inst | Page::Seq | Page::Fx => {
                // On a track of keys the root stands out.
                let keys = pads(project.tracks[self.track].kind) == 0;
                let root = keys && scale::is_root(project, self.key(project, pad));
                on(sounding >> pad & 1 != 0, if root { color } else { DIM_PAD })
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
