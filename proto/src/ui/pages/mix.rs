//! Mixer and FX.

use super::tracks::{meter, shown_level};
use crate::effects;
use crate::engine::{DELAY_METER, MASTER_METER, REVERB_METER};
use crate::sidechain;
use crate::ui::canvas::*;
use crate::ui::draw::{draw_amount, name_face, Style, COLUMN};
use crate::ui::*;

impl Ui {
    pub(in crate::ui) fn draw_mixer(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let tab = self.shown_tab(studio.project);
        if tab == MASTER_TAB {
            self.draw_sends(canvas, studio);
            return;
        }
        if tab == EQ_TAB {
            self.draw_eq(canvas, studio);
            return;
        }
        for number in 0..TRACKS {
            if tab == 0 {
                self.draw_strip(canvas, studio, number);
            } else {
                self.draw_shares(canvas, studio, number);
            }
        }
        // What the knobs turn.
        let row = match self.shown_row(tab) {
            0 => Rect::new(2, 42, 1276, 260),
            1 => Rect::new(2, 303, 1276, 34),
            n => Rect::new(2, 44 + i32::from(n - 2) * 130, 1276, 128),
        };
        canvas.outline(row, 8, WHITE, 2);
    }

    /// The row whose value the knobs turn on this tab of the Mixer: volume or pan of the
    /// tracks, or what they send to the reverb, to the delay, or their fault.
    /// On the EQ tab: low, mid or high of the tracks, or the master's three.
    pub(in crate::ui) fn shown_row(&self, tab: usize) -> u8 {
        match (tab, self.mix_row) {
            (EQ_TAB, row @ 5..=8) => row,
            (EQ_TAB, _) => 5,
            (0, row @ 0..=1) => row,
            (0, _) => 0,
            (_, row @ 2..=4) => row,
            _ => 2,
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
        meter(canvas, Rect::new(x + 64, 46, 24, 250), volume, color);
        // What is heard of the track, beside what its volume is set to.
        for (left, level) in [114, 126].into_iter().zip(studio.engine.level(number)) {
            let bar = Rect::new(x + left, 46, 8, 250);
            meter(canvas, bar, shown_level(level), color);
        }
        let cap = 46 + 250 - 250 * i32::from(track.volume.min(200)) / 200;
        canvas.round(Rect::new(x + 46, cap - 3, 60, 7), 3, WHITE);
        self.area(Rect::new(x, 44, 152, 256), Tap::MixRow(0));
        let pan = match track.pan {
            0 => text(format_args!("Center")),
            1.. => text(format_args!("R {}", track.pan)),
            _ => text(format_args!("L {}", -i16::from(track.pan))),
        };
        let rect = Rect::new(x + 8, 305, 136, 30);
        canvas.round(rect, 4, SOFT);
        let inner = Rect::new(rect.x + 6, rect.y, rect.wide - 12, rect.high);
        canvas.text(inner, "Pan", Face::M17, DIM, Align::Left);
        canvas.text(inner, pan.as_str(), Face::B18, TEXT, Align::Right);
        self.area(rect, Tap::MixRow(1));
        let mute = Rect::new(x + 8, 342, 136, 46);
        let muted = self.muted >> number & 1 != 0;
        let style = Style::on(muted, Style::Soft);
        let tap = Tap::Mute(number as u8);
        self.push_button(canvas, mute, ("Mute", Face::S22), style, tap);
        let solo = Rect::new(x + 8, 390, 136, 42);
        let soloed = self.soloed >> number & 1 != 0;
        let style = Style::on(soloed, Style::Soft);
        let tap = Tap::Solo(number as u8);
        self.push_button(canvas, solo, ("Solo", Face::S22), style, tap);
    }

    /// What one track sends to the reverb and the delay, and its fault.
    fn draw_shares(&mut self, canvas: &mut Canvas, studio: &Studio, number: usize) {
        let project = &*studio.project;
        let x = number as i32 * COLUMN + 4;
        let color = TRACK_COLORS[number];
        let column = Rect::new(x, 4, 152, 432);
        canvas.round(column, 8, PANEL);
        self.area(column, Tap::Track(number as u8));
        let chip = Rect::new(x + 8, 10, 136, 28);
        canvas.round(chip, 6, color);
        let name = self.track_name(project, number);
        canvas.text(chip, name.as_str(), Face::S22, INK, Align::Center);
        let rows = [
            ("Reverb", project.sends.reverb[number]),
            ("Delay", project.sends.delay[number]),
            ("Fault", project.tracks[number].fault),
        ];
        for (n, (label, value)) in rows.into_iter().enumerate() {
            let rect = Rect::new(x + 8, 46 + n as i32 * 130, 136, 124);
            canvas.round(rect, 6, SOFT);
            let at = |down, high| Rect::new(rect.x + 8, rect.y + down, rect.wide - 16, high);
            canvas.text(at(8, 24), label, Face::S19, DIM, Align::Left);
            let shown = text(format_args!("{value}"));
            canvas.text(at(40, 56), shown.as_str(), Face::B41, TEXT, Align::Center);
            let bed = Rect::new(rect.x + 8, rect.y + 108, rect.wide - 16, 7);
            draw_amount(canvas, bed, value, color);
            self.area(rect, Tap::MixRow(n as u8 + 2));
        }
    }

    /// Low, mid and high of each track in its column, high on top, and the master's below.
    fn draw_eq(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let project = &*studio.project;
        for number in 0..TRACKS {
            let x = number as i32 * COLUMN + 4;
            let color = TRACK_COLORS[number];
            let column = Rect::new(x, 4, 152, 348);
            canvas.round(column, 8, PANEL);
            self.area(column, Tap::Track(number as u8));
            let chip = Rect::new(x + 8, 10, 136, 28);
            canvas.round(chip, 6, color);
            let name = self.track_name(project, number);
            canvas.text(chip, name.as_str(), Face::S22, INK, Align::Center);
            for (n, (label, band)) in [("High", 2), ("Mid", 1), ("Low", 0)]
                .into_iter()
                .enumerate()
            {
                let rect = Rect::new(x + 8, 46 + n as i32 * 102, 136, 98);
                let value = project.sends.eq[number][band];
                draw_band(canvas, rect, label, value, color);
                self.area(rect, Tap::MixRow(5 + band as u8));
            }
        }
        let master = Rect::new(4, 356, 1272, 80);
        canvas.round(master, 8, PANEL);
        let at = Rect::new(20, 356, 200, 80);
        canvas.text(at, "Master", Face::B26, TEXT, Align::Left);
        for (band, label) in ["Low", "Mid", "High"].into_iter().enumerate() {
            let rect = Rect::new(160 + band as i32 * COLUMN * 2, 362, 300, 68);
            let value = project.sends.eq[TRACKS][band];
            canvas.round(rect, 6, SOFT);
            let inner = Rect::new(rect.x + 12, rect.y, rect.wide - 24, rect.high);
            canvas.text(inner, label, Face::S22, DIM, Align::Left);
            let shown = text(format_args!("{value}"));
            canvas.text(inner, shown.as_str(), Face::B31, TEXT, Align::Right);
        }
        self.area(master, Tap::MixRow(8));
        // What the knobs turn.
        let row = match self.shown_row(EQ_TAB) {
            8 => Rect::new(2, 354, 1276, 84),
            band => Rect::new(2, 44 + i32::from(7 - band) * 102, 1276, 102),
        };
        canvas.outline(row, 8, WHITE, 2);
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
        let style = Style::on(project.sends.loud, Style::Plain);
        let rect = Rect::new(1180, 372, 88, 54);
        self.push_button(canvas, rect, ("Loud", Face::S22), style, Tap::Loud);
        let cloud = project.sends.cloud;
        let rect = Rect::new(328, 372, 140, 54);
        let label = (if cloud { "Cloud" } else { "Room" }, Face::S22);
        self.push_button(canvas, rect, label, Style::Plain, Tap::Cloud);
        if cloud {
            let style = Style::on(project.sends.freeze, Style::Plain);
            let rect = Rect::new(328, 312, 140, 54);
            self.push_button(canvas, rect, ("Freeze", Face::S22), style, Tap::Freeze);
        }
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
        canvas.text(at, name, name_face(insert.kind), TEXT, Align::Center);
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

/// One band of one track: its setting, and a bar from the middle.
fn draw_band(canvas: &mut Canvas, rect: Rect, label: &str, value: i8, color: u16) {
    canvas.round(rect, 6, SOFT);
    let at = |down, high| Rect::new(rect.x + 8, rect.y + down, rect.wide - 16, high);
    canvas.text(at(6, 24), label, Face::S19, DIM, Align::Left);
    let shown = text(format_args!("{value}"));
    canvas.text(at(30, 44), shown.as_str(), Face::B41, TEXT, Align::Center);
    let middle = rect.x + rect.wide / 2;
    let wide = i32::from(value) * (rect.wide / 2 - 8) / 100;
    canvas.fill(Rect::new(rect.x + 8, rect.y + 84, rect.wide - 16, 7), PANEL);
    canvas.fill(
        Rect::new(middle + wide.min(0), rect.y + 84, wide.abs(), 7),
        color,
    );
    canvas.fill(Rect::new(middle - 1, rect.y + 80, 2, 15), DIM);
}
