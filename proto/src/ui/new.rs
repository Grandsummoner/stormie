//! "New instrument": an empty one of any kind on the chosen track (#175).

use super::canvas::*;
use super::draw::{Style, BOTTOM};
use super::*;
use crate::instrument;

/// What can be made from nothing.
const KINDS: [(&str, u8); 7] = [
    ("Drum kit", DRUMS),
    ("Multisample", KEYS),
    ("Sampler", SAMPLER),
    ("Granular", GRANULAR),
    ("Wavetable", WAVETABLE),
    ("Resonator", RINGS),
    ("Plaits synth", PLAITS),
];

impl Ui {
    /// Which kind it shall be. They go four to a row, and Cancel comes after them. It says
    /// first if sounds would go.
    pub(super) fn draw_new_question(&mut self, canvas: &mut Canvas, project: &Project) {
        // Nothing behind the question can be tapped.
        self.area_count = 0;
        canvas.dim(Rect::new(0, 0, WIDTH as i32, BOTTOM));
        canvas.round(Rect::new(240, 60, 800, 300), 12, POPUP);
        let title = "New instrument on this track";
        let at = Rect::new(268, 76, 744, 44);
        canvas.text(at, title, Face::B31, TEXT, Align::Left);
        let slots = &project.tracks[self.track].slots;
        if slots.iter().any(|slot| slot.sample != 0) {
            let line = "The track's sounds go. Undo brings them back.";
            let at = Rect::new(268, 124, 744, 30);
            canvas.text(at, line, Face::S22, AMBER, Align::Left);
        }
        for n in 0..=KINDS.len() {
            let (label, tap) = match KINDS.get(n) {
                Some(kind) => (kind.0, Tap::Choose(n as u8)),
                None => ("Cancel", Tap::Dismiss),
            };
            let (column, row) = ((n % 4) as i32, (n / 4) as i32);
            let rect = Rect::new(268 + column * 188, 164 + row * 92, 180, 80);
            self.push_button(canvas, rect, (label, Face::S22), Style::Plain, tap);
        }
    }

    /// The track's sounds go. Its patterns, levels and effects stay.
    pub(super) fn new_instrument(&mut self, choice: u8, studio: &mut Studio) {
        let Some(&(_, kind)) = KINDS.get(usize::from(choice)) else {
            return;
        };
        studio.engine.cut_track(self.track);
        let track = &mut studio.project.tracks[self.track];
        track.slots.fill(Slot::EMPTY);
        track.preset = SamplePath::EMPTY;
        (track.kind, track.voicing, track.glide) = (kind, POLY, 0);
        track.own = instrument::usual(kind);
        // Those that need no sample have one sound from the start.
        match kind {
            RINGS => track.make_resonator(),
            PLAITS => track.slots[0] = Slot::SYNTH,
            _ => {}
        }
        self.chosen[self.track] = 0;
        self.tabs[Page::Inst as usize] = 0;
    }
}
