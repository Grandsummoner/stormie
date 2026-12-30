//! The keyboard on the touch screen (#54): a name for a project or a preset that is saved
//! for the first time, or for a copy, and new names for projects, tracks and scenes.

use super::canvas::*;
use super::draw::Style;
use super::*;

/// The most letters of a name, which leaves room for its ending in a file's name.
const LONGEST: usize = 40;
const ROWS: [&str; 4] = ["1234567890-_", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"];
const KEY_WIDE: i32 = 106;
const KEY_HIGH: i32 = 74;
const FIRST_ROW: i32 = 76;

/// What the name is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum For {
    Project,
    Preset,
    /// The project that is open, whose file then takes the new name.
    Rename,
    /// An empty name gives the made up one back.
    Track(u8),
    Scene(u8),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Naming {
    name: Text,
    what: For,
    /// Shift was tapped for the next letter.
    shift: bool,
}

impl Naming {
    /// A capital at the start of a word, unless Shift says otherwise.
    fn capital(&self) -> bool {
        let name = self.name.as_str();
        (name.is_empty() || name.ends_with(' ')) != self.shift
    }

    fn put(&mut self, letter: u8) {
        if self.name.as_str().len() < LONGEST {
            let _ = self.name.write_char(char::from(letter));
            self.shift = false;
        }
    }

    fn back(&mut self) {
        let name = self.name;
        let mut rest = name.as_str().chars();
        rest.next_back();
        self.name = text(format_args!("{}", rest.as_str()));
    }
}

impl Ui {
    /// Ask for the name of the project, with this one filled in. What was to follow the
    /// save waits for the answer.
    pub fn ask_name(&mut self, suggestion: &str) {
        self.waiting = self.request.take();
        self.name_for(For::Project, suggestion);
    }

    pub(super) fn name_for(&mut self, what: For, suggestion: &str) {
        self.naming = Some(Naming {
            name: text(format_args!("{suggestion:.LONGEST$}")),
            what,
            shift: false,
        });
    }

    /// The name that was typed last, without spaces around it.
    pub fn typed_name(&self) -> &str {
        self.typed.as_str().trim()
    }

    /// A project of the typed name is there: ask whether to replace it.
    pub fn project_taken(&mut self) {
        self.waiting = self.request.take();
        self.name_taken = true;
    }

    /// Forget a name that was being asked for, and what waited for it.
    pub(super) fn stop_naming(&mut self) {
        (self.naming, self.name_taken, self.waiting) = (None, false, None);
    }

    pub(super) fn tap_keyboard(&mut self, tap: Tap, project: &mut Project) {
        if tap == Tap::ReplaceProject {
            self.name_taken = false;
            (self.request, self.then) = (Some(Request::SaveOver), self.waiting.take());
            return;
        }
        if tap == Tap::OtherName {
            self.name_taken = false;
            let typed = self.typed;
            self.name_for(For::Project, typed.as_str());
            return;
        }
        if tap == Tap::RenameTrack {
            let name = self.track_name(project, self.track);
            self.name_for(For::Track(self.track as u8), name.as_str());
            return;
        }
        let Some(naming) = &mut self.naming else {
            return;
        };
        match tap {
            Tap::Key(letter) if naming.capital() => naming.put(letter.to_ascii_uppercase()),
            Tap::Key(letter) => naming.put(letter.to_ascii_lowercase()),
            Tap::KeySpace => naming.put(b' '),
            Tap::KeyShift => naming.shift = !naming.shift,
            Tap::KeyBack => naming.back(),
            Tap::KeyClear => (naming.name, naming.shift) = (Text::EMPTY, false),
            Tap::KeyCancel => self.stop_naming(),
            Tap::KeyDone => {
                let what = naming.what;
                let empty = naming.name.as_str().trim().is_empty();
                if empty && !matches!(what, For::Track(_) | For::Scene(_)) {
                    return;
                }
                self.typed = naming.name;
                self.naming = None;
                match what {
                    For::Rename => self.request = Some(Request::Rename),
                    For::Track(number) => {
                        let name = SamplePath::new(self.typed_name()).unwrap_or(SamplePath::EMPTY);
                        project.track_names[usize::from(number) % TRACKS] = name;
                    }
                    For::Scene(number) => {
                        let name = SamplePath::new(self.typed_name()).unwrap_or(SamplePath::EMPTY);
                        project.scene_names[usize::from(number) % SCENES] = name;
                    }
                    For::Project => {
                        (self.request, self.then) = (Some(Request::SaveAs), self.waiting.take());
                    }
                    For::Preset => self.request = Some(Request::Preset(PresetAsk::Save)),
                }
            }
            _ => {}
        }
    }

    /// The keyboard over everything, or the question about a name that is taken.
    #[inline(never)] // its own frame: drawing is deep in the stack
    pub(super) fn draw_keyboard(&mut self, canvas: &mut Canvas) {
        if self.name_taken {
            let line = text(format_args!("{}", self.typed_name()));
            self.draw_question(
                canvas,
                "A project of that name is there",
                line.as_str(),
                &[
                    ("Other name", Tap::OtherName),
                    ("Replace", Tap::ReplaceProject),
                ],
            );
            return;
        }
        let Some(naming) = self.naming else {
            return;
        };
        // Nothing behind the keyboard can be tapped.
        self.area_count = 0;
        canvas.fill(Rect::new(0, 0, WIDTH as i32, HEIGHT as i32), BACKGROUND);
        let bed = Rect::new(4, 4, WIDTH as i32 - 8, 64);
        canvas.round(bed, 8, PANEL);
        let what = match naming.what {
            For::Project | For::Rename => "Project name",
            For::Track(_) => "Track name",
            For::Scene(_) => "Scene name",
            For::Preset => "Preset name",
        };
        let at = Rect::new(20, 4, 220, 64);
        canvas.text(at, what, Face::S22, DIM, Align::Left);
        let name = text(format_args!("{}_", naming.name.as_str()));
        let at = Rect::new(240, 4, 1020, 64);
        canvas.text(at, name.as_str(), Face::B31, TEXT, Align::Left);
        for (row, letters) in ROWS.iter().enumerate() {
            let y = FIRST_ROW + row as i32 * (KEY_HIGH + 6);
            let left = (WIDTH as i32 - letters.len() as i32 * KEY_WIDE) / 2;
            for (n, letter) in letters.bytes().enumerate() {
                let shown = if naming.capital() {
                    letter
                } else {
                    letter.to_ascii_lowercase()
                };
                let label = text(format_args!("{}", char::from(shown)));
                let rect = Rect::new(left + n as i32 * KEY_WIDE + 3, y, KEY_WIDE - 6, KEY_HIGH);
                let key = (label.as_str(), Face::B31);
                self.push_button(canvas, rect, key, Style::Plain, Tap::Key(letter));
            }
        }
        let last = FIRST_ROW + 3 * (KEY_HIGH + 6);
        let under = last + KEY_HIGH + 6;
        let shift = Style::on(naming.shift, Style::Plain);
        for (label, x, y, wide, style, tap) in [
            ("Shift", 4, last, 250, shift, Tap::KeyShift),
            ("Delete", 1026, last, 250, Style::Plain, Tap::KeyBack),
            ("Cancel", 4, under, 250, Style::Plain, Tap::KeyCancel),
            ("Space", 260, under, 600, Style::Plain, Tap::KeySpace),
            ("Clear", 866, under, 154, Style::Plain, Tap::KeyClear),
            ("Save", 1026, under, 250, Style::Main, Tap::KeyDone),
        ] {
            let rect = Rect::new(x, y, wide, KEY_HIGH.min(HEIGHT as i32 - y - 2));
            self.push_button(canvas, rect, (label, Face::S22), style, tap);
        }
    }
}
