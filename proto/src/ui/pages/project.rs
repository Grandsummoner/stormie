//! The current project, loading another, and the settings of the bento.

use core::fmt::Write;

use crate::project::Project;
use crate::resample;
use crate::system::{START_EMPTY, START_LAST, START_TEMPLATE};
use crate::ui::canvas::*;
use crate::ui::draw::{draw_tile, Style, Tile, COLUMN};
use crate::ui::knobs::{note_letter, Setting};
use crate::ui::*;

/// Project names on the screen at once.
const SHOWN: usize = 5;

/// How long the song is, in bars: each part as often as it repeats, as long as the longest
/// pattern of its scene.
fn song_bars(project: &Project) -> u32 {
    let parts = &project.song[..usize::from(project.song_len).min(SONG)];
    parts
        .iter()
        .map(|part| {
            let scene = project.scenes[usize::from(part.scene) % SCENES];
            let steps = (0..TRACKS)
                .map(|track| {
                    let pattern = usize::from(scene[track]) % PATTERNS;
                    project.tracks[track].patterns[pattern].steps
                })
                .max()
                .unwrap_or(16);
            u32::from(steps.max(1)).div_ceil(16) * u32::from(part.repeats)
        })
        .sum()
}

/// A box that only says something.
fn fact(canvas: &mut Canvas, (column, y): (usize, i32), name: &str, value: &str) {
    let rect = Rect::new(4 + column as i32 * 320, y, 312, 76);
    canvas.round(rect, 8, PANEL);
    let line = |y, high| Rect::new(rect.x + 14, rect.y + y, rect.wide - 20, high);
    canvas.text(line(6, 24), name, Face::M17, DIM, Align::Left);
    canvas.text(line(34, 34), value, Face::B26, TEXT, Align::Left);
}

impl Ui {
    pub(in crate::ui) fn draw_proj(&mut self, canvas: &mut Canvas, studio: &Studio) {
        match self.view {
            View::Project if self.tab() == SYSTEM_TAB => self.draw_system(canvas, studio),
            View::Project if self.tab() == MONITOR_TAB => self.draw_monitor(canvas),
            View::Project => self.draw_current(canvas, studio),
            View::Load => self.draw_load(canvas),
            View::Pads => self.draw_pads(canvas),
            View::Resample => self.draw_resample(canvas),
            View::Ask(_) => {
                self.draw_current(canvas, studio);
                let name = self.shown_project();
                let title = text(format_args!("{} has changes", name.as_str()));
                self.draw_question(
                    canvas,
                    title.as_str(),
                    "They are lost if you don't save them.",
                    &[
                        ("Save, then go on", Tap::SaveFirst),
                        ("Don't save", Tap::Discard),
                        ("Cancel", Tap::Done),
                    ],
                );
            }
        }
    }

    fn shown_project(&self) -> Text {
        let name = self.project_name.as_str();
        let name = if name.is_empty() { "New project" } else { name };
        text(format_args!("{name}"))
    }

    /// The settings of the knobs, as tiles in the knobs' columns.
    fn draw_tiles(&self, canvas: &mut Canvas, studio: &Studio) {
        for (column, setting) in self.settings(studio.project).into_iter().enumerate() {
            if setting == Setting::Nothing {
                continue;
            }
            let shown = self.show(setting, studio);
            let (name, unit) = match setting {
                Setting::Tempo => ("Tempo", "BPM"),
                Setting::Swing | Setting::Root | Setting::Scale => (shown.name.as_str(), ""),
                Setting::Master => ("Volume", "whole song"),
                Setting::Brightness => ("Screen", "brightness"),
                Setting::PadLights => ("Pad lights", "brightness"),
                Setting::PadTouch => ("Pad touch", "sensitivity"),
                Setting::Curve => ("Velocity", "curve"),
                Setting::NewKey => ("New key", "new projects"),
                Setting::ClickLevel => ("Click", "metronome"),
                Setting::CountIn => ("Count-in", "before rec"),
                Setting::ClickOut => ("Click on", "output"),
                _ => (shown.name.as_str(), ""),
            };
            let rect = Rect::new(column as i32 * COLUMN + 4, 92, 152, 150);
            let tile = Tile {
                name,
                value: shown.value.as_str(),
                unit,
                amount: shown.amount,
                colors: (TEXT, WHITE),
            };
            draw_tile(canvas, rect, &tile);
        }
    }

    fn draw_current(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let name = self.shown_project();
        let at = Rect::new(16, 10, 1080, 46);
        canvas.text(at, name.as_str(), Face::B41, TEXT, Align::Left);
        let (state, color) = if self.changed {
            ("Changes not saved", AMBER)
        } else {
            ("Saved", DIM)
        };
        let at = Rect::new(16, 56, 600, 26);
        canvas.text(at, state, Face::S19, color, Align::Left);
        self.draw_tiles(canvas, studio);
        // Between the key and the volume, where no tile is.
        let idea = Rect::new(648, 92, 468, 150);
        let label = ("Random idea", Face::B26);
        self.push_button(canvas, idea, label, Style::Panel, Tap::Idea);
        draw_scale(canvas, studio.project);
        self.draw_facts(canvas, studio);
    }

    fn draw_facts(&self, canvas: &mut Canvas, studio: &Studio) {
        let project = &*studio.project;
        let scenes = text(format_args!("{}", project.scene_count));
        let bars = song_bars(project);
        // A bar has four beats, and the tempo is in tenths of beats a minute.
        let seconds = bars * 2400 / u32::from(project.tempo.max(1));
        let song = text(format_args!(
            "{bars} bars, {}:{:02}",
            seconds / 60,
            seconds % 60
        ));
        let bytes: usize = studio
            .bank
            .iter()
            .map(|info| info.frames as usize * usize::from(info.channels) * 2)
            .sum();
        let samples = text(format_args!(
            "{}, {} MB",
            project.sample_count,
            bytes.div_ceil(1_000_000)
        ));
        let mut file = text(format_args!("{}", self.project_name.as_str()));
        if file.as_str().is_empty() {
            let _ = file.write_str("Not saved yet");
        } else {
            let _ = file.write_str(".shk");
        }
        for (column, (name, value)) in [
            ("Scenes", scenes.as_str()),
            ("Song", song.as_str()),
            ("Samples", samples.as_str()),
            ("File", file.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            fact(canvas, (column, 360), name, value);
        }
    }

    fn draw_load(&mut self, canvas: &mut Canvas) {
        let at = Rect::new(16, 8, 800, 40);
        canvas.text(at, "Load a project", Face::B31, TEXT, Align::Left);
        let first = self.project_at / SHOWN * SHOWN;
        for (row, number) in (first..self.project_count.min(first + SHOWN)).enumerate() {
            let rect = Rect::new(4, 56 + row as i32 * 66, 1272, 62);
            let on = number == self.project_at;
            canvas.round(rect, 8, if on { WHITE } else { PANEL });
            let name = self.projects[number];
            let ink = if on { INK } else { TEXT };
            let at = Rect::new(24, rect.y, 1200, rect.high);
            canvas.text(at, name.as_str(), Face::B26, ink, Align::Left);
            self.area(rect, Tap::Project(number as u8));
        }
        if self.project_count == 0 {
            let at = Rect::new(24, 70, 600, 40);
            canvas.text(at, "None saved yet", Face::B26, DIM, Align::Left);
        }
        // Far from Load, so that neither is hit for the other.
        let delete = Rect::new(4, 390, 152, 46);
        let label = ("Delete", Face::S22);
        self.push_button(canvas, delete, label, Style::Danger, Tap::Delete);
        let cancel = Rect::new(964, 390, 152, 46);
        let label = ("Cancel", Face::S22);
        self.push_button(canvas, cancel, label, Style::Plain, Tap::Done);
        let load = Rect::new(1124, 390, 152, 46);
        self.push_button(canvas, load, ("Load", Face::S22), Style::Main, Tap::Load);
    }

    /// What to record of what is played, and for how long.
    fn draw_resample(&mut self, canvas: &mut Canvas) {
        let at = Rect::new(16, 10, 800, 46);
        canvas.text(at, "Resample", Face::B41, TEXT, Align::Left);
        let from = match self.take_source {
            resample::MIX => text(format_args!("The whole mix")),
            track => text(format_args!("Track {track}")),
        };
        let length = match resample::LENGTHS[self.take_length] {
            0 => text(format_args!("Until Stop")),
            1 => text(format_args!("1 bar")),
            bars => text(format_args!("{bars} bars")),
        };
        for (row, (name, value, tap)) in [
            ("Record", from, Tap::ResampleFrom),
            ("Length", length, Tap::ResampleLength),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 90 + row as i32 * 84;
            let at = Rect::new(24, y, 200, 72);
            canvas.text(at, name, Face::B26, DIM, Align::Left);
            let button = Rect::new(240, y, 560, 72);
            let label = (value.as_str(), Face::S22);
            self.push_button(canvas, button, label, Style::Plain, tap);
        }
        let note = "From the start of a bar. It is saved in the card's folder \"record\".";
        let at = Rect::new(24, 280, 1200, 32);
        canvas.text(at, note, Face::S22, DIM, Align::Left);
        let note =
            "Stems: a file for each track, of the patterns that Play would play, once round.";
        let at = Rect::new(24, 316, 1200, 32);
        canvas.text(at, note, Face::S22, DIM, Align::Left);
        let stems = Rect::new(4, 390, 240, 46);
        let label = ("Export stems", Face::S22);
        self.push_button(canvas, stems, label, Style::Plain, Tap::Stems);
        let cancel = Rect::new(964, 390, 152, 46);
        let label = ("Cancel", Face::S22);
        self.push_button(canvas, cancel, label, Style::Plain, Tap::Done);
        let go = Rect::new(1124, 390, 152, 46);
        let label = ("Start", Face::S22);
        self.push_button(canvas, go, label, Style::Main, Tap::Record);
    }

    /// The 16 pads as they lie on the bento, with what each reads, to find the noisy ones.
    fn draw_pads(&mut self, canvas: &mut Canvas) {
        let at = Rect::new(16, 10, 500, 46);
        canvas.text(at, "Pad settings", Face::B41, TEXT, Align::Left);
        for pad in 0..16 {
            let x = 4 + (pad % 8) as i32 * COLUMN;
            let rect = Rect::new(x, 66 + (pad / 8) as i32 * 126, 152, 118);
            canvas.round(rect, 8, PANEL);
            if pad == self.pad_at {
                canvas.outline(rect, 8, WHITE, 2);
            }
            let line = |y, high| Rect::new(rect.x + 12, rect.y + y, rect.wide - 16, high);
            let name = text(format_args!("Pad {}", pad + 1));
            canvas.text(line(4, 22), name.as_str(), Face::M17, DIM, Align::Left);
            let reads = text(format_args!("{}", self.extras.readings[pad]));
            let ink = if self.pads[pad].down { GREEN } else { TEXT };
            canvas.text(line(28, 34), reads.as_str(), Face::B31, ink, Align::Left);
            let top = text(format_args!("top {}", self.extras.highest[pad]));
            canvas.text(line(66, 22), top.as_str(), Face::M17, DIM, Align::Left);
            let levels = self.extras.levels[pad];
            let set = text(format_args!("{} / {}", levels.press, levels.release));
            canvas.text(line(90, 22), set.as_str(), Face::M17, DIM, Align::Left);
            self.area(rect, Tap::PickPad(pad as u8));
        }
        let levels = self.extras.levels[self.pad_at];
        for (column, name, level) in [
            (0, "Goes down at", levels.press),
            (1, "Lets go below", levels.release),
        ] {
            let rect = Rect::new(4 + column * COLUMN, 322, 152, 76);
            canvas.round(rect, 8, PANEL);
            let line = |y, high| Rect::new(rect.x + 12, rect.y + y, rect.wide - 16, high);
            canvas.text(line(6, 24), name, Face::M17, DIM, Align::Left);
            let value = text(format_args!("{level}"));
            canvas.text(line(34, 34), value.as_str(), Face::B31, TEXT, Align::Left);
        }
        let at = Rect::new(332, 340, 760, 40);
        let note = "Hit or tap a pad to choose it. Its numbers: now, highest, down / let go.";
        canvas.text(at, note, Face::S19, DIM, Align::Left);
        let done = Rect::new(1124, 390, 152, 46);
        self.push_button(canvas, done, ("Done", Face::S22), Style::Main, Tap::Done);
    }

    fn draw_system(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let at = Rect::new(16, 10, 500, 46);
        canvas.text(at, "System", Face::B41, TEXT, Align::Left);
        self.draw_tiles(canvas, studio);
        let unknown = text(format_args!("Not known"));
        let battery = match self.extras.battery {
            Some(percent) if self.extras.charging => text(format_args!("{percent} %, charging")),
            Some(percent) => text(format_args!("{percent} %")),
            None => unknown,
        };
        // The current and what was learned, small, above the percentage.
        let mut name = Text::EMPTY;
        let _ = name.write_str("Battery");
        if let Some(current) = self.extras.milliamps {
            let _ = write!(name, ", {current} mA");
        }
        if self.extras.gauge.capacity > 0 {
            let _ = write!(name, ", holds {} mAh", self.extras.gauge.capacity);
        }
        let card = self
            .extras
            .card_free
            .map_or(unknown, |free| text(format_args!("{free} GB free")));
        for (column, (name, value)) in [
            (name.as_str(), battery.as_str()),
            ("SD card", card.as_str()),
            ("Version", env!("CARGO_PKG_VERSION")),
            ("Turns off", "10 min, no USB"),
        ]
        .into_iter()
        .enumerate()
        {
            fact(canvas, (column, 262), name, value);
        }
        let stock = Rect::new(4, 374, 152, 60);
        let label = ("Back to stock", Face::S22);
        self.push_button(canvas, stock, label, Style::Danger, Tap::Stock);
        let dev = Rect::new(164, 374, 152, 60);
        let label = ("USB dev mode", Face::S22);
        self.push_button(canvas, dev, label, Style::Plain, Tap::DevMode);
        self.draw_record_as(canvas);
        self.draw_start_with(canvas);
    }

    /// Where recorded notes go.
    fn draw_record_as(&mut self, canvas: &mut Canvas) {
        let at = Rect::new(332, 374, 72, 60);
        canvas.text(at, "Record", Face::S19, DIM, Align::Left);
        for (n, (label, played)) in [("On 1/16", false), ("As played", true)]
            .into_iter()
            .enumerate()
        {
            let rect = Rect::new(400 + n as i32 * 120, 374, 116, 60);
            let style = Style::on(self.extras.as_played == played, Style::Plain);
            let tap = Tap::RecordAs(played);
            self.push_button(canvas, rect, (label, Face::S22), style, tap);
        }
    }

    /// What the groovebox opens with.
    fn draw_start_with(&mut self, canvas: &mut Canvas) {
        let at = Rect::new(652, 374, 120, 60);
        canvas.text(at, "Start with", Face::S19, DIM, Align::Left);
        let choices = [
            ("Empty", START_EMPTY),
            ("Last project", START_LAST),
            ("Template", START_TEMPLATE),
        ];
        for (n, (label, with)) in choices.into_iter().enumerate() {
            let rect = Rect::new(772 + n as i32 * 168, 374, 164, 60);
            let style = if self.extras.start == with {
                Style::Main
            } else {
                Style::Plain
            };
            let tap = Tap::StartWith(with);
            self.push_button(canvas, rect, (label, Face::S22), style, tap);
        }
    }
}

/// The twelve notes, with those of the scale lit.
fn draw_scale(canvas: &mut Canvas, project: &Project) {
    let at = Rect::new(16, 256, 400, 26);
    canvas.text(at, "The scale's notes", Face::S19, DIM, Align::Left);
    let notes = SCALES[usize::from(project.scale) % SCALES.len()].1;
    for note in 0..12u8 {
        let rect = Rect::new(4 + i32::from(note) * 106, 286, 102, 60);
        let above = (note + 12 - project.root % 12) % 12;
        let (fill, ink) = match (above == 0, notes >> above & 1 != 0) {
            (true, _) => (WHITE, INK),
            (false, true) => (POPUP_EDGE, TEXT),
            (false, false) => (PANEL, DIM),
        };
        canvas.round(rect, 6, fill);
        let name = note_letter(note);
        canvas.text(rect, name.as_str(), Face::B26, ink, Align::Center);
    }
}
