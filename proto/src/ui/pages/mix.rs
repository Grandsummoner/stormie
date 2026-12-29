//! Mixer and FX.

use super::tracks::{meter, shown_level};
use crate::effects;
use crate::engine::{DELAY_METER, MASTER_METER, REVERB_METER};
use crate::sidechain;
use crate::ui::canvas::*;
use crate::ui::draw::{Style, COLUMN};
use crate::ui::*;

impl Ui {
    pub(in crate::ui) fn draw_mixer(&mut self, canvas: &mut Canvas, studio: &Studio) {
        if self.shown_tab(studio.project) == 0 {
            for number in 0..TRACKS {
                self.draw_strip(canvas, studio, number);
            }
            // What the knobs turn.
            let row = match self.mix_row {
                0 => Rect::new(2, 42, 1276, 164),
                n => Rect::new(2, 209 + i32::from(n - 1) * 29, 1276, 30),
            };
            canvas.outline(row, 8, WHITE, 2);
        } else {
            self.draw_sends(canvas, studio);
        }
    }

    /// One track, in the column of its knob and pads.
    fn draw_strip(&mut self, canvas: &mut Canvas, studio: &Studio, number: usize) {
        let track = &studio.project.tracks[number];
        let x = number as i32 * COLUMN + 4;
        let color = TRACK_COLORS[number];
        let column = Rect::new(x, 4, 152, 432);
        canvas.round(column, 8, PANEL);
        self.area(column, Tap::Track(number as u8));
        let chip = Rect::new(x + 8, 10, 136, 28);
        canvas.round(chip, 6, color);
        let name = self.track_name(studio.project, number);
        canvas.text(chip, name.as_str(), Face::S22, INK, Align::Center);
        let volume = f32::from(track.volume) / 200.0;
        meter(canvas, Rect::new(x + 64, 46, 24, 155), volume, color);
        // What is heard of the track, beside what its volume is set to.
        for (left, level) in [114, 126].into_iter().zip(studio.engine.level(number)) {
            let bar = Rect::new(x + left, 46, 8, 155);
            meter(canvas, bar, shown_level(level), color);
        }
        let cap = 46 + 155 - 155 * i32::from(track.volume.min(200)) / 200;
        canvas.round(Rect::new(x + 46, cap - 3, 60, 7), 3, WHITE);
        self.area(Rect::new(x, 44, 152, 161), Tap::MixRow(0));
        self.draw_strip_values(canvas, studio, number, x);
        let mute = Rect::new(x + 8, 330, 136, 50);
        let muted = self.muted >> number & 1 != 0;
        let style = Style::on(muted, Style::Soft);
        let tap = Tap::Mute(number as u8);
        self.push_button(canvas, mute, ("Mute", Face::S22), style, tap);
        let solo = Rect::new(x + 8, 384, 136, 46);
        let soloed = self.soloed >> number & 1 != 0;
        let style = Style::on(soloed, Style::Soft);
        let tap = Tap::Solo(number as u8);
        self.push_button(canvas, solo, ("Solo", Face::S22), style, tap);
    }

    fn draw_strip_values(&mut self, canvas: &mut Canvas, studio: &Studio, number: usize, x: i32) {
        let track = &studio.project.tracks[number];
        let pan = match track.pan {
            0 => text(format_args!("Center")),
            1.. => text(format_args!("R {}", track.pan)),
            _ => text(format_args!("L {}", -i16::from(track.pan))),
        };
        let rows = [
            ("Pan", pan),
            (
                "Reverb",
                text(format_args!("{}", studio.project.sends.reverb[number])),
            ),
            (
                "Delay",
                text(format_args!("{}", studio.project.sends.delay[number])),
            ),
            ("Fault", text(format_args!("{}", track.fault))),
        ];
        for (n, (label, value)) in rows.into_iter().enumerate() {
            let rect = Rect::new(x + 8, 211 + n as i32 * 29, 136, 26);
            canvas.round(rect, 4, SOFT);
            let inner = Rect::new(rect.x + 6, rect.y, rect.wide - 12, rect.high);
            canvas.text(inner, label, Face::M17, DIM, Align::Left);
            canvas.text(inner, value.as_str(), Face::B18, TEXT, Align::Right);
            self.area(rect, Tap::MixRow(n as u8 + 1));
        }
    }

    /// The two sends and the master, each over the knobs that turn it.
    fn draw_sends(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let project = &*studio.project;
        let returns = project.sends.returns;
        let master = self.extras.master;
        for (x, wide, name, color, level, heard) in [
            (
                4,
                472,
                "Reverb send",
                TRACK_COLORS[5],
                returns[0],
                REVERB_METER,
            ),
            (
                484,
                472,
                "Delay send",
                TRACK_COLORS[4],
                returns[3],
                DELAY_METER,
            ),
            (964, 312, "Master", WHITE, master, MASTER_METER),
        ] {
            canvas.round(Rect::new(x, 4, wide, 432), 8, PANEL);
            let chip = Rect::new(x + 8, 10, wide - 16, 34);
            canvas.round(chip, 6, color);
            canvas.text(chip, name, Face::B26, INK, Align::Center);
            // The master's effects are named above its meters, so those are shorter.
            let top = if heard == MASTER_METER { 108 } else { 60 };
            let high = 420 - top;
            // What the knob is set to, and beside it what is heard, left and right.
            let set = Rect::new(x + wide / 2 - 40, top, 36, high);
            meter(canvas, set, f32::from(level) / 100.0, color);
            for (side, level) in [12, 32].into_iter().zip(studio.engine.level(heard)) {
                let bar = Rect::new(x + wide / 2 + side, top, 16, high);
                meter(canvas, bar, shown_level(level), color);
            }
        }
        self.draw_master_effects(canvas, studio);
        let style = Style::on(project.sends.ping_pong, Style::Plain);
        let rect = Rect::new(808, 312, 140, 54);
        let label = ("Ping-pong", Face::S22);
        self.push_button(canvas, rect, label, style, Tap::SendPingPong);
        let unit = if returns[4] <= effects::LAST_NOTE {
            "Notes"
        } else {
            "ms"
        };
        let rect = Rect::new(808, 372, 140, 54);
        let label = (unit, Face::S22);
        self.push_button(canvas, rect, label, Style::Plain, Tap::SendUnit);
    }

    /// The names of the master's two effects, which lead to them, and whether the mix was
    /// too loud.
    fn draw_master_effects(&mut self, canvas: &mut Canvas, studio: &Studio) {
        for (n, insert) in studio.project.inserts[TRACKS].iter().enumerate() {
            let name = effects::NAMES[usize::from(insert.kind) % effects::NAMES.len()];
            let line = match (insert.kind, insert.on) {
                (effects::NONE, _) => "no effect",
                _ => name,
            };
            let color = if insert.on { TEXT } else { DIM };
            let at = Rect::new(972, 50 + n as i32 * 26, 296, 24);
            canvas.text(at, line, Face::S22, color, Align::Center);
        }
        self.area(Rect::new(972, 46, 296, 58), Tap::MasterEffects);
        if studio.engine.clipping() {
            let at = Rect::new(1188, 108, 72, 28);
            canvas.round(at, 4, TRACK_COLORS[0]);
            canvas.text(at, "CLIP", Face::B18, INK, Align::Center);
        }
    }

    pub(in crate::ui) fn draw_fx(&mut self, canvas: &mut Canvas, project: &Project) {
        let slot = self.effect_slot();
        for (n, insert) in project.inserts[slot].into_iter().enumerate() {
            self.draw_insert(canvas, project, insert, n);
        }
        for (number, color) in TRACK_COLORS.into_iter().enumerate() {
            let rect = Rect::new(number as i32 * COLUMN + 4, 340, 152, 92);
            let name = self.track_name(project, number);
            let style = if slot == number {
                Style::Chosen(color)
            } else {
                Style::Panel
            };
            // On the master tab a track leads back to the track tab.
            let tap = Tap::Track(number as u8);
            self.push_button(canvas, rect, (name.as_str(), Face::B26), style, tap);
            if slot != number {
                let line = Rect::new(rect.x + 12, 344, 128, 5);
                canvas.fill(line, color);
            }
        }
    }

    /// What a compressor listens to, and for a kit which of its sounds.
    fn draw_key(&mut self, canvas: &mut Canvas, project: &Project, key: u8, n: usize) {
        let x = 4 + n as i32 * 640;
        let heard = sidechain::heard(key);
        let track = heard.map_or_else(
            || text(format_args!("Key: off")),
            |(track, _)| text(format_args!("Key: track {}", track + 1)),
        );
        let button = Rect::new(x + 20, 166, 290, 52);
        let style = Style::on(heard.is_some(), Style::Plain);
        let label = (track.as_str(), Face::S22);
        self.push_button(canvas, button, label, style, Tap::SideTrack(n as u8));
        let Some((track, pad)) = heard.filter(|(track, _)| project.tracks[*track].kind == DRUMS)
        else {
            return;
        };
        let sound = pad.map_or_else(
            || text(format_args!("All of track {}", track + 1)),
            |pad| text(format_args!("Only pad {}", pad + 1)),
        );
        let button = Rect::new(x + 322, 166, 290, 52);
        let label = (sound.as_str(), Face::S22);
        self.push_button(canvas, button, label, Style::Plain, Tap::SideSound(n as u8));
    }

    fn draw_insert(&mut self, canvas: &mut Canvas, project: &Project, insert: Insert, n: usize) {
        let x = 4 + n as i32 * 640;
        let card = Rect::new(x, 4, 632, 300);
        canvas.round(card, 8, PANEL);
        if n == self.insert {
            canvas.outline(card, 8, WHITE, 4);
        }
        self.area(card, Tap::Insert(n as u8));
        let title = text(format_args!("Insert {}", n + 1));
        let at = Rect::new(x + 20, 16, 200, 28);
        canvas.text(at, title.as_str(), Face::S22, DIM, Align::Left);
        let name = effects::NAMES[usize::from(insert.kind) % effects::NAMES.len()];
        let at = Rect::new(x, 90, 632, 70);
        canvas.text(at, name, Face::B52, TEXT, Align::Center);
        if insert.kind == effects::DELAY {
            let button = Rect::new(x + 171, 166, 290, 52);
            let style = Style::on(insert.ping_pong, Style::Plain);
            let label = ("Ping-pong", Face::S22);
            self.push_button(canvas, button, label, style, Tap::PingPong(n as u8));
        } else if insert.kind == effects::COMPRESSOR {
            self.draw_key(canvas, project, insert.key, n);
        } else if insert.kind != effects::NONE && !effects::sounds(insert.kind) {
            let at = Rect::new(x, 172, 632, 40);
            let note = "Makes no sound yet";
            canvas.text(at, note, Face::S22, DIM, Align::Center);
        }
        let change = Rect::new(x + 20, 228, 290, 56);
        let tap = Tap::ChangeEffect(n as u8);
        let label = ("Change effect", Face::S22);
        self.push_button(canvas, change, label, Style::Plain, tap);
        let toggle = Rect::new(x + 322, 228, 290, 56);
        let label = if insert.on { "On" } else { "Off" };
        let style = Style::on(insert.on, Style::Plain);
        let tap = Tap::ToggleEffect(n as u8);
        self.push_button(canvas, toggle, (label, Face::S22), style, tap);
    }
}
