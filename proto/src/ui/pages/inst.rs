//! The sound of the chosen track, with a screen for each kind of instrument. Those of the
//! sampler, the granular and the wavetable instrument are in engines.rs.

use crate::instrument::{MODEL, MODELS};
use crate::ui::canvas::*;
use crate::ui::draw::{Style, COLUMN};
use crate::ui::knobs::note_name;
use crate::ui::wave::Wave;
use crate::ui::*;

/// The name of a sample's file, without folders and the ending.
pub(in crate::ui) fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

impl Ui {
    /// The chosen sound: its sample's number in the project.
    fn sample_of(&self, project: &Project, slot: usize) -> Option<usize> {
        usize::from(project.tracks[self.track].slots[slot].sample).checked_sub(1)
    }

    pub(in crate::ui) fn draw_inst(&mut self, canvas: &mut Canvas, studio: &Studio) {
        match self.shown_tab(studio.project) {
            PRESETS_TAB => self.draw_presets(canvas, studio),
            PLAY_TAB => self.draw_play(canvas, studio),
            ENVELOPE_TAB => self.draw_envelope(canvas, studio),
            FILTER_TAB => self.draw_filter(canvas, studio),
            MOD_TAB => self.draw_matrix(canvas, studio),
            LFO_TAB => self.draw_lfos(canvas, studio),
            _ => match self.look(studio.project, self.track) {
                Look::Kit => self.draw_kit(canvas, studio),
                Look::Multisample => self.draw_multisample(canvas, studio),
                Look::Sampler => self.draw_sampler(canvas, studio),
                Look::Granular => self.draw_granular(canvas, studio),
                Look::Wavetable => self.draw_wavetable(canvas, studio),
                Look::Rings => self.draw_resonator(canvas, studio),
                Look::Plaits => self.draw_plaits(canvas, studio),
            },
        }
    }

    /// The name of the chosen sound's sample.
    pub(super) fn chosen_name<'a>(&self, project: &'a Project) -> &'a str {
        let chosen = usize::from(self.chosen[self.track]);
        let track = &project.tracks[self.track];
        if track.kind == PLAITS {
            return MODELS[usize::from(track.own[MODEL]) % MODELS.len()];
        }
        match self.sample_of(project, chosen) {
            Some(number) => stem(project.samples[number].as_str()),
            None => "no sample",
        }
    }

    /// The waveform of the chosen sound, if it has one.
    pub(super) fn draw_chosen(
        &mut self,
        canvas: &mut Canvas,
        studio: &Studio,
        wave: Wave,
        color: u16,
    ) {
        let chosen = usize::from(self.chosen[self.track]);
        let sample = self.sample_of(studio.project, chosen);
        if let Some(info) = sample.and_then(|n| studio.bank.get(n)) {
            let view = self.view_of(studio);
            self.wave
                .draw(canvas, wave, (*info, studio.data), view, color);
        }
    }

    /// The chosen sound's name, how many channels and how long.
    pub(super) fn facts(&self, studio: &Studio) -> Text {
        let chosen = usize::from(self.chosen[self.track]);
        let Some(number) = self.sample_of(studio.project, chosen) else {
            return text(format_args!("No sample"));
        };
        let Some(info) = studio.bank.get(number) else {
            return text(format_args!("No sample"));
        };
        let hundredths = u64::from(info.frames) * 100 / u64::from(info.rate.max(1));
        let channels = if info.channels == 2 { "stereo" } else { "mono" };
        text(format_args!(
            "{} | {channels}, {}.{:02} s",
            stem(studio.project.samples[number].as_str()),
            hundredths / 100,
            hundredths % 100
        ))
    }

    pub(super) fn small_button(
        &mut self,
        canvas: &mut Canvas,
        x: i32,
        wide: i32,
        label: &str,
        tap: Tap,
    ) {
        let rect = Rect::new(x, 10, wide, 40);
        self.push_button(canvas, rect, (label, Face::B18), Style::Plain, tap);
    }

    fn draw_kit(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let chosen = usize::from(self.chosen[self.track]);
        let color = TRACK_COLORS[self.track];
        canvas.round(Rect::new(4, 4, 1272, 264), 8, PANEL);
        let wave = Wave {
            x: 20,
            span: 1240,
            middle: 150,
            half: 96,
        };
        self.draw_chosen(canvas, studio, wave, color);
        if self.sample_of(studio.project, chosen).is_some() {
            let slot = studio.project.tracks[self.track].slots[chosen];
            let frames = self.sample_info(studio).map_or(1, |info| info.frames);
            let end = if slot.end > 0 { slot.end } else { frames };
            let view = self.view_of(studio);
            for moment in [slot.start, end] {
                // Zoomed in, a mark may be beside the picture.
                if moment >= view.from && moment <= view.from + view.len {
                    let part = u64::from(moment - view.from) * 1240 / u64::from(view.len.max(1));
                    canvas.fill(Rect::new(16 + part as i32, 12, 4, 248), WHITE);
                }
            }
            self.draw_zoom(canvas, studio, 772, 10);
            let mode = MODE_NAMES[usize::from(slot.mode.min(REPITCH))];
            self.small_button(canvas, 986, 118, mode, Tap::Mode);
        }
        let at = Rect::new(32, 10, 730, 40);
        canvas.text(
            at,
            fitting(self.facts(studio).as_str(), Face::S22, 730),
            Face::S22,
            TEXT,
            Align::Left,
        );
        self.small_button(canvas, 1112, 140, "Load sample", Tap::LoadSample);
        self.draw_slots(canvas, studio, chosen);
    }

    /// All sixteen sounds, placed as the pads that play a kit.
    fn draw_slots(&mut self, canvas: &mut Canvas, studio: &Studio, chosen: usize) {
        for slot in 0..PADS {
            let (column, row) = ((slot % 8) as i32, (slot / 8) as i32);
            let rect = Rect::new(4 + column * COLUMN, 274 + row * 82, 152, 78);
            let label = match self.sample_of(studio.project, slot) {
                Some(number) => {
                    let name = stem(studio.project.samples[number].as_str());
                    text(format_args!("{}", fitting(name, Face::B26, 144)))
                }
                None => text(format_args!("{}", slot + 1)),
            };
            let color = TRACK_COLORS[self.track];
            let style = if slot == chosen {
                Style::Chosen(color)
            } else {
                Style::Panel
            };
            let label = (label.as_str(), Face::B26);
            self.push_button(canvas, rect, label, style, Tap::Slot(slot as u8));
            self.draw_choke(canvas, studio, slot, (rect.x, rect.y));
            // How many sounds take turns on this pad.
            let turns = studio.project.tracks[self.track].turns(slot);
            if turns > 1 {
                let corner = Rect::new(rect.x + 108, rect.y + 54, 40, 20);
                let many = text(format_args!("x{turns}"));
                // The chosen pad is filled with the track's colour.
                let ink = if slot == chosen { INK } else { color };
                canvas.text(corner, many.as_str(), Face::B14, ink, Align::Right);
            }
        }
    }

    /// The choke group of a sound of a kit, in the corner of its button. Those in the chosen
    /// sound's group stand out: they are what it cuts off.
    fn draw_choke(&self, canvas: &mut Canvas, studio: &Studio, slot: usize, at: (i32, i32)) {
        let slots = &studio.project.tracks[self.track].slots;
        let group = slots[slot].choke;
        if group == 0 {
            return;
        }
        let together = slots[usize::from(self.chosen[self.track])].choke == group;
        let (fill, ink) = if together {
            (WHITE, INK)
        } else {
            (SHADE, TEXT)
        };
        let rect = Rect::new(at.0 + 124, at.1 + 4, 24, 18);
        canvas.round(rect, 4, fill);
        let number = text(format_args!("{group}"));
        canvas.text(rect, number.as_str(), Face::B14, ink, Align::Center);
    }

    fn draw_multisample(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let chosen = usize::from(self.chosen[self.track]);
        let color = TRACK_COLORS[self.track];
        canvas.round(Rect::new(4, 4, 1272, 224), 8, PANEL);
        let first = chosen / PADS * PADS;
        for slot in first..first + PADS {
            self.draw_zone(canvas, studio, slot, slot == chosen);
        }
        canvas.round(Rect::new(4, 232, 1272, 116), 8, PANEL);
        let wave = Wave {
            x: 20,
            span: 1240,
            middle: 306,
            half: 38,
        };
        self.draw_chosen(canvas, studio, wave, color);
        let zone = &studio.project.tracks[self.track].slots[chosen];
        let title = match self.sample_of(studio.project, chosen) {
            Some(number) => {
                let zones = studio.project.tracks[self.track].slots.iter();
                let zones = zones.filter(|slot| slot.sample != 0).count();
                let mut title = text(format_args!(
                    "{} | plays {} to {}",
                    stem(studio.project.samples[number].as_str()),
                    note_name(zone.low).as_str(),
                    note_name(zone.high).as_str()
                ));
                if (zone.softest, zone.hardest) != (1, 127) {
                    let _ = write!(title, ", hits {} to {}", zone.softest, zone.hardest);
                }
                if zones > PADS {
                    let _ = write!(title, " | zone {} of {zones}", chosen + 1);
                }
                title
            }
            None => text(format_args!("No sample")),
        };
        let at = Rect::new(16, 236, 950, 28);
        let title = fitting(title.as_str(), Face::S19, 950);
        canvas.text(at, title, Face::S19, TEXT, Align::Left);
        let one = Rect::new(980, 236, 140, 34);
        let label = ("Load sample", Face::B18);
        self.push_button(canvas, one, label, Style::Plain, Tap::LoadSample);
        let load = Rect::new(1128, 236, 140, 34);
        let label = ("Load folder", Face::B18);
        self.push_button(canvas, load, label, Style::Plain, Tap::LoadFolder);
        self.draw_note_buttons(canvas, studio);
    }

    /// One sample of a multisample, and the notes it plays.
    fn draw_zone(&mut self, canvas: &mut Canvas, studio: &Studio, slot: usize, chosen: bool) {
        let Some(number) = self.sample_of(studio.project, slot) else {
            return;
        };
        let zone = &studio.project.tracks[self.track].slots[slot];
        let (column, row) = ((slot % 8) as i32, (slot % PADS / 8) as i32);
        let rect = Rect::new(12 + column * 157, 14 + row * 104, 153, 100);
        let color = TRACK_COLORS[self.track];
        let (fill, ink) = if chosen {
            (color, INK)
        } else {
            (shade(color, BACKGROUND, 35), TEXT)
        };
        canvas.round(rect, 6, fill);
        let line = |y| Rect::new(rect.x + 8, rect.y + y, rect.wide - 14, 24);
        let name = stem(studio.project.samples[number].as_str());
        canvas.text(line(6), name, Face::B18, ink, Align::Left);
        let range = text(format_args!(
            "{} to {}",
            note_name(zone.low).as_str(),
            note_name(zone.high).as_str()
        ));
        canvas.text(line(32), range.as_str(), Face::M17, ink, Align::Left);
        self.area(rect, Tap::Slot(slot as u8));
    }

    /// The notes of the sixteen pads, laid out as they are.
    pub(super) fn draw_note_buttons(&mut self, canvas: &mut Canvas, studio: &Studio) {
        for pad in 0..16 {
            let key = self.key(studio.project, pad);
            let (column, row) = ((pad % 8) as i32, (pad / 8) as i32);
            let rect = Rect::new(4 + column * COLUMN, 352 + row * 43, 152, 40);
            let black = [1, 3, 6, 8, 10].contains(&(key % 12));
            let style = if key == self.row_key[self.track] {
                Style::Chosen(TRACK_COLORS[self.track])
            } else if black {
                Style::Soft
            } else {
                Style::Panel
            };
            let name = note_name(key);
            let label = (name.as_str(), Face::S22);
            self.push_button(canvas, rect, label, style, Tap::Note(pad as u8));
        }
    }
}
