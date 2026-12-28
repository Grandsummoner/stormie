//! How a track of keys is played: chords, voices and the arpeggiator.

use crate::project::Project;
use crate::ui::canvas::*;
use crate::ui::draw::{draw_tile, Style, Tile, COLUMN};
use crate::ui::knobs::{note_letter, Setting};
use crate::ui::*;

impl Ui {
    pub(in crate::ui) fn draw_play(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let play = studio.project.tracks[self.track].play;
        let color = TRACK_COLORS[self.track];
        for (x, wide, title, on, tap) in [
            (4, 472, "Chords", play.chords, Tap::Chords),
            (644, 632, "Arpeggiator", play.arp, Tap::Arp),
        ] {
            draw_panel(canvas, Rect::new(x, 4, wide, 432), title, on, color);
            let button = Rect::new(x + wide - 132, 14, 116, 48);
            let label = if on { "On" } else { "Off" };
            let style = Style::on(on, Style::Plain);
            self.push_button(canvas, button, (label, Face::S22), style, tap);
        }
        let voicing = studio.project.tracks[self.track].voicing;
        let apart = voicing != POLY;
        draw_panel(canvas, Rect::new(484, 4, 152, 432), "Voices", apart, color);
        for (column, setting) in self.play_settings().into_iter().enumerate() {
            let (on, shown) = match setting {
                Setting::Nothing => continue,
                Setting::Glide => (apart, self.show_glide(studio.project)),
                _ => {
                    let on = if column < 4 { play.chords } else { play.arp };
                    (on, self.show_play(setting, studio.project))
                }
            };
            let colors = if on { (TEXT, color) } else { (DIM, DIM) };
            let rect = Rect::new(column as i32 * COLUMN + 12, 92, 136, 150);
            let tile = Tile {
                name: shown.0,
                value: shown.1.as_str(),
                unit: "",
                amount: shown.2,
                colors,
            };
            draw_tile(canvas, rect, &tile);
        }
        for (n, label) in ["Poly", "Mono", "Legato"].into_iter().enumerate() {
            let rect = Rect::new(492, 254 + n as i32 * 60, 136, 54);
            let style = Style::on(usize::from(voicing) == n, Style::Plain);
            let tap = Tap::Voicing(n as u8);
            self.push_button(canvas, rect, (label, Face::S22), style, tap);
        }
        self.draw_play_notes(canvas, studio.project);
    }

    /// What the two halves do, in words.
    fn draw_play_notes(&mut self, canvas: &mut Canvas, project: &Project) {
        let scale = SCALES[usize::from(project.scale) % SCALES.len()].0;
        let root = note_letter(project.root);
        let chords = text(format_args!(
            "Chords follow the project's scale: {} {scale}",
            root.as_str()
        ));
        for (x, y, line) in [
            (24, 278, chords.as_str()),
            (24, 312, "Each pad is the chord on one step of it"),
            (664, 278, "Plays the held notes, in time with the tempo"),
        ] {
            let at = Rect::new(x, y, 446, 26);
            canvas.text(at, line, Face::S19, DIM, Align::Left);
        }
        let hold = project.tracks[self.track].play.hold;
        let label = if hold { "Hold: on" } else { "Hold: off" };
        let rect = Rect::new(664, 360, 290, 60);
        let style = Style::on(hold, Style::Plain);
        self.push_button(canvas, rect, (label, Face::S22), style, Tap::Hold);
    }
}

/// A part of the page with its name, outlined in the track's color while it is in use.
fn draw_panel(canvas: &mut Canvas, panel: Rect, title: &str, on: bool, color: u16) {
    canvas.round(panel, 10, BAR_FILL);
    if on {
        canvas.outline(panel, 10, color, 3);
    } else {
        canvas.outline(panel, 10, EDGE, 1);
    }
    let at = Rect::new(panel.x + 20, 18, panel.wide - 24, 40);
    canvas.text(at, title, Face::B31, TEXT, Align::Left);
}
