//! Launch, Scene and Song: playing patterns and scenes, and putting scenes in order. A scene is a
//! row on the Launch page: one pattern for each track.

use super::tracks::{small_notes, Mini};
use crate::ui::canvas::*;
use crate::ui::draw::{Style, COLUMN};
use crate::ui::keyboard::For;
use crate::ui::*;

/// A pattern's row on Launch.
const ROW_HIGH: i32 = 50;

fn letter(pattern: usize) -> char {
    (b'A' + pattern as u8) as char
}

/// Put a scene at the end of the song.
pub(in crate::ui) fn add_part(ui: &mut Ui, project: &mut Project, scene: usize) {
    let len = usize::from(project.song_len);
    if scene >= usize::from(project.scene_count) {
        return;
    }
    if len >= SONG {
        ui.say("The song is full");
        return;
    }
    project.song[len] = Part {
        scene: scene as u8,
        repeats: 2,
    };
    project.song_len += 1;
    ui.part = len;
}

fn change_song(ui: &mut Ui, project: &mut Project, tap: Tap) {
    let len = usize::from(project.song_len);
    if len == 0 {
        return;
    }
    let at = ui.part.min(len - 1);
    match tap {
        Tap::DuplicatePart if len < SONG => {
            project.song.copy_within(at..len, at + 1);
            project.song_len += 1;
            ui.part = at + 1;
        }
        Tap::PartLeft if at > 0 => {
            project.song.swap(at, at - 1);
            ui.part = at - 1;
        }
        Tap::PartRight if at + 1 < len => {
            project.song.swap(at, at + 1);
            ui.part = at + 1;
        }
        Tap::RemovePart => {
            project.song.copy_within(at + 1..len, at);
            project.song_len -= 1;
            ui.part = at.min(len.saturating_sub(2));
        }
        _ => {}
    }
}

/// Keep what every track plays now as a new scene.
fn save_scene(ui: &mut Ui, studio: &mut Studio) {
    let count = usize::from(studio.project.scene_count);
    if count >= SCENES {
        ui.say("No room for more scenes");
        return;
    }
    studio.project.scenes[count] = core::array::from_fn(|track| studio.engine.pattern(track) as u8);
    studio.project.scene_count += 1;
    ui.scene = count;
    ui.keep_sound(count, studio.project);
    let message = text(format_args!("Saved as scene {}", count + 1));
    ui.say(message.as_str());
}

/// Keep what every track plays now in the chosen scene.
fn overwrite_scene(ui: &mut Ui, studio: &mut Studio) {
    let count = usize::from(studio.project.scene_count);
    // Scenes are filled in order, so the first free one is made as a new scene is.
    if ui.scene == count {
        save_scene(ui, studio);
        return;
    }
    if ui.scene > count {
        let message = text(format_args!("Scene {} is the next free one", count + 1));
        ui.say(message.as_str());
        return;
    }
    studio.project.scenes[ui.scene] =
        core::array::from_fn(|track| studio.engine.pattern(track) as u8);
    ui.keep_sound(ui.scene, studio.project);
    let message = text(format_args!("Saved in scene {}", ui.scene + 1));
    ui.say(message.as_str());
}

pub(in crate::ui) fn tap(ui: &mut Ui, tap: Tap, studio: &mut Studio) {
    match tap {
        Tap::Scene(scene) => ui.launch_scene(usize::from(scene), studio),
        Tap::SaveScene => save_scene(ui, studio),
        Tap::OverwriteScene => overwrite_scene(ui, studio),
        Tap::RenameScene => {
            let name = ui.scene_name(studio.project, ui.scene);
            ui.name_for(For::Scene(ui.scene as u8), name.as_str());
        }
        Tap::Part(part) => ui.part = usize::from(part),
        Tap::AddPart => add_part(ui, studio.project, ui.scene),
        _ => change_song(ui, studio.project, tap),
    }
}

/// How wide a part of the song is drawn.
fn part_width(part: Part) -> i32 {
    (i32::from(part.repeats) * 78).clamp(156, 390)
}

impl Ui {
    /// Every pattern of every track: tracks across, A to H down.
    pub(in crate::ui) fn draw_launch(&mut self, canvas: &mut Canvas, studio: &Studio) {
        for (track, color) in TRACK_COLORS.into_iter().enumerate() {
            let x = track as i32 * COLUMN;
            let name = self.track_name(studio.project, track);
            let at = Rect::new(x, 2, COLUMN, 32);
            canvas.text(at, name.as_str(), Face::S22, color, Align::Center);
            if track == self.track {
                canvas.fill(Rect::new(x + 20, 34, 120, 3), color);
            }
            for pattern in 0..PATTERNS {
                let y = 40 + pattern as i32 * ROW_HIGH;
                let cell = Rect::new(x + 4, y, 152, ROW_HIGH - 4);
                self.draw_cell(canvas, studio, cell, (pattern, track));
            }
        }
    }

    fn draw_cell(
        &mut self,
        canvas: &mut Canvas,
        studio: &Studio,
        cell: Rect,
        (pattern, track): (usize, usize),
    ) {
        let notes = &studio.project.tracks[track].patterns[pattern];
        let playing = studio.engine.pattern(track) == pattern;
        let queued = studio.engine.queued(track) == Some(pattern);
        let empty = notes.count == 0;
        let color = TRACK_COLORS[track];
        let ink = match (playing, empty) {
            // The chosen one shows, but not as if it made any sound.
            (true, true) => {
                canvas.outline(cell, 8, color, 2);
                color
            }
            (false, true) => {
                canvas.outline(cell, 8, TRACK_BED, 2);
                FAINT
            }
            (true, false) => {
                canvas.round(cell, 8, color);
                INK
            }
            (false, false) => {
                canvas.round(cell, 8, PANEL);
                TEXT
            }
        };
        if queued {
            canvas.outline(cell, 8, WHITE, 4);
        }
        let name = text(format_args!("{}", letter(pattern)));
        let at = Rect::new(cell.x + 10, cell.y, 30, cell.high);
        canvas.text(at, name.as_str(), Face::B26, ink, Align::Left);
        let small = Mini {
            x: cell.x + 40,
            y: cell.y + 8,
            wide: 98,
            dot: 4,
            color: if playing { INK } else { color },
        };
        let drums = pads(studio.project.tracks[track].kind) > 0;
        small_notes(canvas, notes, drums, small);
        if queued {
            let at = Rect::new(cell.x + 102, cell.y + 3, 42, 16);
            canvas.text(at, "next", Face::B14, TEXT, Align::Right);
        }
        let tap = Tap::Cell {
            track: track as u8,
            pattern: pattern as u8,
        };
        self.area(cell, tap);
    }

    pub(in crate::ui) fn draw_song(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let parts = &studio.project.song[..usize::from(studio.project.song_len).min(SONG)];
        self.part = self.part.min(parts.len().saturating_sub(1));
        // Scrolled so far that the chosen part is on the screen.
        let mut first = 0;
        while first < self.part
            && parts[first..=self.part]
                .iter()
                .map(|part| part_width(*part))
                .sum::<i32>()
                > 1272
        {
            first += 1;
        }
        let playing = studio.engine.part().filter(|_| studio.engine.playing());
        let (from, to) = studio.project.song_loop();
        let whole = to - from >= parts.len();
        let mut x = 4;
        for (number, part) in parts.iter().enumerate().skip(first) {
            let wide = part_width(*part);
            if x + wide > 1282 {
                break;
            }
            let card = Rect::new(x, 42, wide - 6, 240);
            canvas.round(card, 8, PANEL);
            if playing == Some(number) {
                canvas.outline(card, 8, GREEN, 4);
            } else if number == self.part {
                canvas.outline(card, 8, WHITE, 4);
            }
            let name = self.scene_name(studio.project, usize::from(part.scene) % SCENES);
            let line = |y, high| Rect::new(x + 12, y, wide - 24, high);
            canvas.text(line(52, 40), name.as_str(), Face::B31, TEXT, Align::Left);
            let repeats = text(format_args!("x{}", part.repeats));
            canvas.text(line(90, 28), repeats.as_str(), Face::S22, DIM, Align::Left);
            self.area(card, Tap::Part(number as u8));
            // Below the parts, as the knobs' drawer covers what is above.
            if !whole && (from..to).contains(&number) {
                canvas.fill(Rect::new(x, 290, wide - 6, 8), AMBER);
            }
            x += wide;
        }
        if parts.is_empty() {
            let at = Rect::new(0, 130, WIDTH as i32, 40);
            let help = "Tap a pad to add its scene";
            canvas.text(at, help, Face::B26, DIM, Align::Center);
        }
        self.draw_song_buttons(canvas);
    }

    fn draw_song_buttons(&mut self, canvas: &mut Canvas) {
        let buttons = [
            ("Add", Tap::AddPart),
            ("Duplicate", Tap::DuplicatePart),
            ("Move left", Tap::PartLeft),
            ("Move right", Tap::PartRight),
            ("Remove", Tap::RemovePart),
        ];
        for (n, (label, tap)) in buttons.into_iter().enumerate() {
            let rect = Rect::new(4 + n as i32 * 256, 352, 248, 80);
            self.push_button(canvas, rect, (label, Face::S22), Style::Plain, tap);
        }
    }
}
