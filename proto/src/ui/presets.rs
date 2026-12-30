//! Browsing presets by the folders of the SD card. The program around the screens reads
//! the folders and puts the highlighted preset on the track, so that the pads play it.

use core::fmt::Write;

use super::canvas::*;
use super::draw::Style;
use super::keyboard;
use super::*;
use crate::engine::Engine;

/// Folders next to the open one, and things in it.
pub const BESIDE: usize = 32;
pub const ENTRIES: usize = 128;
/// Rows on the screen at once.
const ROWS: usize = 6;

#[derive(Debug, Clone, Copy)]
pub(super) struct Browser {
    /// Where we are, from the top folder.
    path: Text,
    beside: [Text; BESIDE],
    beside_count: usize,
    here: usize,
    entries: [(Text, Entry); ENTRIES],
    count: usize,
    at: usize,
    /// Saving here would write over a preset of this name.
    taken: Option<Text>,
    /// The pads play the highlighted preset.
    tries: bool,
    trial: Trial,
    /// The folder is still being read, so nothing of it is listed yet.
    reading: bool,
    /// The program was asked to read the folder since the page came up.
    shown: bool,
    /// It goes through single samples, and this sound of the track is to get one (#55).
    sample_for: Option<u8>,
    /// The pad that is to get it has a sound: what becomes of that is being asked (#67).
    occupied: bool,
}

impl Browser {
    pub(super) const EMPTY: Self = Self {
        path: Text::EMPTY,
        beside: [Text::EMPTY; BESIDE],
        beside_count: 0,
        here: 0,
        entries: [(Text::EMPTY, Entry::Folder); ENTRIES],
        count: 0,
        at: 0,
        taken: None,
        tries: false,
        trial: Trial::None,
        reading: false,
        shown: false,
        sample_for: None,
        occupied: false,
    };

    /// The name of the open folder.
    pub(super) fn folder(&self) -> Text {
        self.beside[self.here.min(BESIDE - 1)]
    }

    /// How far down the list we are.
    pub(super) fn place(&self) -> Text {
        let at = (self.at + 1).min(self.count);
        text(format_args!("{at} of {}", self.count))
    }
}

/// How far the highlighted preset is on its way to the pads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trial {
    None,
    Loading,
    Ready,
}

/// A thing in a folder of presets: another folder, or a preset of this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Folder,
    Kit,
    Multisample,
    Sampler,
    Granular,
    Wavetable,
    /// A single sample, when the browser goes through those.
    Sample,
}

impl Entry {
    /// What the preset makes of a track, or None for a folder.
    fn look(self) -> Option<Look> {
        Some(match self {
            Self::Folder | Self::Sample => return None,
            Self::Kit => Look::Kit,
            Self::Multisample => Look::Multisample,
            Self::Sampler => Look::Sampler,
            Self::Granular => Look::Granular,
            Self::Wavetable => Look::Wavetable,
        })
    }
}

/// One folder of presets, as the program read it.
pub struct Listing<'a> {
    pub path: &'a str,
    /// The folders next to this one, and which of them this is.
    pub beside: &'a [&'a str],
    pub here: usize,
    pub entries: &'a [(&'a str, Entry)],
    pub at: usize,
    /// The pads play the highlighted preset.
    pub tries: bool,
}

impl Ui {
    /// The folder that was just given isn't read yet.
    pub fn set_reading(&mut self) {
        self.browser.reading = true;
    }

    /// What the preset browser shows.
    pub fn set_presets(&mut self, listing: &Listing) {
        let browser = &mut self.browser;
        browser.path = text(format_args!("{}", listing.path));
        browser.reading = false;
        // Not as a whole array, which would take a lot of stack.
        browser.beside.fill(Text::EMPTY);
        for (to, name) in browser.beside.iter_mut().zip(listing.beside) {
            *to = text(format_args!("{name}"));
        }
        browser.beside_count = listing.beside.len().min(BESIDE);
        browser.here = listing.here;
        for (to, (name, entry)) in browser.entries.iter_mut().zip(listing.entries) {
            *to = (text(format_args!("{name}")), *entry);
        }
        browser.count = listing.entries.len().min(ENTRIES);
        browser.at = listing.at.min(browser.count.saturating_sub(1));
        browser.tries = listing.tries;
    }

    /// Does the browser go through single samples, not presets?
    pub fn picks_samples(&self) -> bool {
        self.browser.sample_for.is_some()
    }

    /// The sound of the track that is to get the sample.
    pub fn sample_target(&self) -> usize {
        self.browser.sample_for.map_or(0, usize::from)
    }

    /// "Load sample": the browser, on the samples.
    pub(super) fn pick_sample(&mut self) {
        self.browser.sample_for = Some(self.chosen[self.track]);
        self.browser.count = 0;
        self.browser.shown = false;
        self.tabs[Page::Inst as usize] = PRESETS_TAB as u8;
    }

    /// The sound that just got a sample is the one to look at.
    pub fn choose_sound(&mut self, track: usize, sound: usize) {
        self.chosen[track] = sound as u8;
    }

    pub fn set_trial(&mut self, trial: Trial) {
        self.browser.trial = trial;
    }

    /// Saving found a preset of this name: ask what to do.
    pub fn preset_taken(&mut self, name: &str) {
        self.browser.taken = Some(text(format_args!("{name}")));
    }

    /// The track and entry whose preset the pads should play now.
    pub fn audition(&self) -> Option<(usize, usize)> {
        let browser = &self.browser;
        // Not while a question or the keyboard is open: they are about the track's own
        // sounds.
        let asking = browser.taken.is_some() || browser.occupied || self.naming.is_some();
        let on_page = self.page == Page::Inst && self.tab() == PRESETS_TAB && !asking;
        let preset = browser.at < browser.count && browser.entries[browser.at].1 != Entry::Folder;
        (on_page && preset).then_some((self.track, browser.at))
    }

    /// A preset is highlighted and will be tried on the pads, which stay quiet until it is
    /// there (#164).
    pub(super) fn awaits_preview(&self, engine: &Engine) -> bool {
        let tried = self.browser.tries && !engine.playing();
        tried && self.audition().is_some() && self.browser.trial != Trial::Ready
    }

    /// The lowest and highest note that the pads of a track of keys play.
    pub fn pad_keys(&self, project: &Project, track: usize) -> (u8, u8) {
        let octave = self.octave[track];
        [0, 15]
            .map(|place| scale::pad_key(project, place, octave))
            .into()
    }

    /// Is the preset browser on the screen?
    pub fn browsing(&self) -> bool {
        self.page == Page::Inst && self.tab() == PRESETS_TAB
    }

    /// Each time the browser comes up, the folder is read again: the card may be another.
    pub(super) fn presets_came_up(&mut self) -> bool {
        let shown = self.browsing();
        let came_up = shown && !self.browser.shown;
        self.browser.shown = shown;
        if !shown {
            // A question about a pad that was left open goes with it.
            (self.browser.sample_for, self.browser.occupied) = (None, false);
        }
        came_up
    }

    fn ask(&mut self, ask: PresetAsk) {
        self.request = Some(Request::Preset(ask));
    }

    /// Up or down the open folder.
    pub(super) fn highlight(&mut self, by: isize) {
        let last = self.browser.count.max(1) - 1;
        self.browser.at = self.browser.at.saturating_add_signed(by).min(last);
        self.ask(PresetAsk::Highlight(self.browser.at));
    }

    /// Left is out of the folder, right into the highlighted one. The knob goes through the
    /// folders next to this one.
    pub(super) fn browse(&mut self, by: isize) {
        let browser = &self.browser;
        let last = browser.beside_count.max(1) - 1;
        let next = browser.here.saturating_add_signed(by).min(last);
        if self.buttons_down & (1 << buttons::LEFT | 1 << buttons::RIGHT) == 0 {
            self.browser.here = next;
            self.ask(PresetAsk::Beside(next));
        } else if by < 0 {
            self.ask(PresetAsk::Up);
        } else if browser.at < browser.count && browser.entries[browser.at].1 == Entry::Folder {
            self.ask(PresetAsk::Into(browser.at));
        }
    }

    #[cfg(test)]
    pub(super) fn asks_about_pad(&self) -> bool {
        self.browser.occupied
    }

    /// "Load" for a single sample onto a pad of a kit that has a sound: ask first.
    pub(super) fn tap_load_sample(&mut self, project: &Project) -> bool {
        let track = &project.tracks[self.track];
        let has = self.picks_samples()
            && track.kind == DRUMS
            && track.slots[self.sample_target()].sample != 0;
        self.browser.occupied = has;
        has
    }

    pub(super) fn tap_presets(&mut self, tap: Tap) {
        match tap {
            Tap::Folder(n) => self.ask(PresetAsk::Beside(usize::from(n))),
            Tap::Entry(n) => {
                let n = usize::from(n);
                if self.browser.entries[n].1 == Entry::Folder {
                    self.ask(PresetAsk::Into(n));
                } else {
                    self.browser.at = n;
                    self.ask(PresetAsk::Highlight(n));
                }
            }
            // Saving asks for a name first.
            Tap::Ask(PresetAsk::Save) => {
                let suggestion = text(format_args!("Track {} sound", self.track + 1));
                self.name_for(keyboard::For::Preset, suggestion.as_str());
            }
            Tap::Ask(ask) => {
                (self.browser.taken, self.browser.occupied) = (None, false);
                self.ask(ask);
                let save = ask == PresetAsk::Replace || ask == PresetAsk::KeepBoth;
                if ask == PresetAsk::Load || (save && self.picks_samples()) {
                    self.tabs[Page::Inst as usize] = 0;
                }
            }
            _ => (self.browser.taken, self.browser.occupied) = (None, false),
        }
    }

    pub(super) fn draw_presets(&mut self, canvas: &mut Canvas, studio: &Studio) {
        // The program separates the folders with > or /.
        let mut path = Text::EMPTY;
        let folders = self.browser.path.as_str().split(['/', '>']).map(str::trim);
        for (n, folder) in folders.filter(|folder| !folder.is_empty()).enumerate() {
            let between = if n == 0 { "" } else { "  \u{203a}  " };
            let _ = write!(path, "{between}{folder}");
        }
        let at = Rect::new(16, 6, 790, 30);
        canvas.text(at, path.as_str(), Face::B26, TEXT, Align::Left);
        let (hint, color) = self.browser_hint(studio);
        let at = Rect::new(16, 36, 790, 26);
        canvas.text(at, hint.as_str(), Face::S19, color, Align::Left);
        for (label, x, wide, ask) in [
            ("Save here", 820, 148, PresetAsk::Save),
            ("Up a folder", 976, 148, PresetAsk::Up),
            ("Load", 1132, 140, PresetAsk::Load),
        ] {
            // A sample is not saved from here.
            if ask == PresetAsk::Save && self.picks_samples() {
                continue;
            }
            let rect = Rect::new(x, 10, wide, 46);
            let style = Style::on(ask == PresetAsk::Load, Style::Plain);
            self.push_button(canvas, rect, (label, Face::S22), style, Tap::Ask(ask));
        }
        self.draw_folders(canvas);
        self.draw_entries(canvas);
        if self.browser.occupied {
            let title = text(format_args!("Pad {} has a sound", self.sample_target() + 1));
            self.draw_question(
                canvas,
                title.as_str(),
                "An alternative takes turns with it, at random.",
                &[
                    ("Replace", Tap::Ask(PresetAsk::Replace)),
                    ("Add as alternative", Tap::Ask(PresetAsk::KeepBoth)),
                    ("Cancel", Tap::CancelSave),
                ],
            );
        }
        if let Some(name) = self.browser.taken {
            let line = text(format_args!("{}, in {}", name.as_str(), path.as_str()));
            self.draw_question(
                canvas,
                "A preset of that name is here",
                line.as_str(),
                &[
                    ("Replace", Tap::Ask(PresetAsk::Replace)),
                    ("Keep both", Tap::Ask(PresetAsk::KeepBoth)),
                    ("Cancel", Tap::CancelSave),
                ],
            );
        }
    }

    /// The line under the folder's path: what resting on an entry or "Load" does.
    fn browser_hint(&self, studio: &Studio) -> (Text, u16) {
        let what = if self.picks_samples() {
            "sample"
        } else {
            "preset"
        };
        let kit = studio.project.tracks[self.track].kind == DRUMS;
        let mut on = text(format_args!("the track"));
        if self.picks_samples() && kit {
            on = text(format_args!("pad {}", self.sample_target() + 1));
        }
        let on = on.as_str();
        if self.browser.reading {
            (text(format_args!("Reading the folder")), AMBER)
        } else if !self.browser.tries {
            let hint = text(format_args!("Load puts the {what} on {on}"));
            (hint, DIM)
        } else if studio.engine.playing() {
            let hint = text(format_args!("Stop playing to try {what}s on the pads"));
            (hint, AMBER)
        } else {
            match self.browser.trial {
                Trial::None if self.picks_samples() && kit => (
                    text(format_args!("Rest on a sample to try it on {on}")),
                    DIM,
                ),
                Trial::None => (
                    text(format_args!("Rest on a {what} to try it on the pads")),
                    DIM,
                ),
                Trial::Loading => (text(format_args!("Loading preview")), AMBER),
                Trial::Ready => (text(format_args!("Preview ready")), GREEN),
            }
        }
    }

    fn draw_folders(&mut self, canvas: &mut Canvas) {
        let first = self.browser.here / ROWS * ROWS;
        for (row, n) in (first..self.browser.beside_count.min(first + ROWS)).enumerate() {
            let rect = Rect::new(4, 70 + row as i32 * 61, 312, 58);
            let on = n == self.browser.here;
            canvas.round(rect, 8, if on { POPUP_EDGE } else { PANEL });
            let name = self.browser.beside[n];
            let at = Rect::new(20, rect.y, 288, rect.high);
            let face = if on { Face::B26 } else { Face::S22 };
            canvas.text(at, name.as_str(), face, TEXT, Align::Left);
            self.area(rect, Tap::Folder(n as u8));
        }
    }

    fn draw_entries(&mut self, canvas: &mut Canvas) {
        let first = self.browser.at / ROWS * ROWS;
        for (row, n) in (first..self.browser.count.min(first + ROWS)).enumerate() {
            let rect = Rect::new(324, 70 + row as i32 * 61, 948, 58);
            let (name, entry) = self.browser.entries[n];
            let on = n == self.browser.at;
            canvas.round(rect, 8, if on { WHITE } else { PANEL });
            let ink = if on { INK } else { TEXT };
            let dim = if on { INK } else { DIM };
            let at = Rect::new(392, rect.y, 640, rect.high);
            let shown = if entry == Entry::Sample {
                // Without the file's ending.
                super::pages::inst::stem(name.as_str())
            } else {
                name.as_str()
            };
            canvas.text(at, shown, Face::B26, ink, Align::Left);
            let at = Rect::new(1052, rect.y, 200, rect.high);
            let (kind, face) = match entry.look() {
                None if entry == Entry::Sample => {
                    // A little waveform.
                    for (n, half) in [4, 11, 7, 13, 5, 9, 3].into_iter().enumerate() {
                        let x = 346 + n as i32 * 5;
                        canvas.fill(Rect::new(x, rect.y + 29 - half, 3, half * 2), dim);
                    }
                    ("", Face::S22)
                }
                None => {
                    canvas.fill(Rect::new(344, rect.y + 19, 16, 6), AMBER);
                    canvas.round(Rect::new(344, rect.y + 23, 34, 18), 3, AMBER);
                    ("\u{203a}", Face::B31)
                }
                Some(look) => {
                    look.draw_icon(canvas, (350, rect.y + 18), dim);
                    (look.name(), Face::S22)
                }
            };
            canvas.text(at, kind, face, dim, Align::Right);
            self.area(rect, Tap::Entry(n as u8));
        }
        if self.browser.count == 0 {
            let at = Rect::new(324, 190, 948, 40);
            let none = "Nothing in this folder";
            canvas.text(at, none, Face::B26, DIM, Align::Center);
        }
    }
}
