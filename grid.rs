//! Grid recording, as on a Digitakt: REC turns it on, and the pads and the screen are the
//! 16 steps of one page of the chosen track.

use super::canvas::*;
use super::*;
use crate::digi::grid::{has_trig, step_of, Held, PAGE, PAGES};
use crate::digi::locks::{self, NAMES};
use crate::modulation::{DESTINATIONS, DESTINATION_NAMES, LFO_1, RATE_NAMES, SHAPES};
use crate::project::Note;
use crate::project::FIRST_PAD;

/// What a knob does on a parameter page.
#[derive(Debug, Clone, Copy)]
enum Knob {
    Nothing,
    /// A setting of the sound, which a held step locks.
    Set(usize),
    Key,
    Velocity,
    Length,
    Chance,
    Channel,
    Delay,
    Reverb,
    Speed,
    Target,
    Depth,
    Wave,
    Retrigger,
}

const PAGE_NAMES: [&str; 5] = ["TRIG", "SRC", "FLTR", "AMP", "LFO"];

/// The Digitakt's pages, on the Seq, Inst, FX, Mixer and Song buttons.
const KNOBS: [[Knob; 8]; 5] = {
    use Knob::*;
    [
        [
            Key, Velocity, Length, Chance, Nothing, Nothing, Nothing, Nothing,
        ],
        [
            Set(locks::PITCH),
            Set(locks::MODE),
            Set(locks::START),
            Set(locks::END),
            Set(locks::VOLUME),
            Nothing,
            Nothing,
            Channel,
        ],
        [
            Set(locks::CUTOFF),
            Set(locks::RESONANCE),
            Set(locks::FILTER),
            Nothing,
            Nothing,
            Nothing,
            Nothing,
            Nothing,
        ],
        [
            Set(locks::ATTACK),
            Set(locks::DECAY),
            Set(locks::SUSTAIN),
            Set(locks::RELEASE),
            Set(locks::PAN),
            Set(locks::VOLUME),
            Delay,
            Reverb,
        ],
        [
            Speed, Target, Depth, Wave, Retrigger, Nothing, Nothing, Nothing,
        ],
    ]
};

#[derive(Debug, Clone, Copy)]
pub(super) struct Grid {
    /// The Digitakt screen is shown.
    pub(super) on: bool,
    /// Grid recording: the pads are steps.
    pub(super) rec: bool,
    /// A step chosen on the screen, which the knobs then lock.
    selected: Option<u8>,
    pub(super) page: u8,
    /// Which parameter page, and where the LFO page's depth goes.
    params: u8,
    target: u8,
    /// The steps that pads hold down, and since when.
    held: [Option<(Held, u32)>; 16],
}

impl Grid {
    pub(super) const OFF: Self = Self {
        on: false,
        rec: false,
        selected: None,
        page: 0,
        params: 1,
        target: 0,
        held: [None; 16],
    };

    pub(super) fn holds(&self, pad: usize) -> bool {
        self.held[pad].is_some()
    }
}

impl Ui {
    /// Start in grid recording, as the groovebox does at power on.
    pub fn home(&mut self) {
        self.seq16.on = true;
    }

    /// REC was pressed and let go. It also ends live recording, into grid recording.
    pub(super) fn toggle_grid(&mut self) {
        self.seq16.rec = !self.seq16.on || self.recording || !self.seq16.rec;
        self.seq16.on = true;
        self.seq16.selected = None;
        self.recording = false;
    }

    /// REC held and Play.
    pub(super) fn start_live(&mut self, studio: &mut Studio) {
        (self.seq16.on, self.seq16.rec) = (true, false);
        self.recording = true;
        if !studio.engine.playing() {
            studio.engine.set_click(self.extras.click);
            studio.engine.play(studio.project, false);
            studio.engine.count_in();
        }
    }

    /// The arrows and Play on the Digitakt screen. False for other buttons.
    pub(super) fn home_button(&mut self, button: usize, studio: &mut Studio) -> bool {
        use buttons::{DOWN, LEFT, PLAY, RIGHT, UP};
        // With REC held they undo, redo and record live.
        if !self.seq16.on || self.rec_held.is_some() {
            return false;
        }
        match button {
            UP => self.choose_track((self.track + TRACKS - 1) % TRACKS),
            DOWN => self.choose_track((self.track + 1) % TRACKS),
            LEFT => self.seq16.page = (self.seq16.page + PAGES - 1) % PAGES,
            RIGHT => self.next_grid_page(),
            PLAY if studio.engine.playing() => studio.engine.stop(),
            _ => return false,
        }
        if matches!(button, UP | DOWN) {
            self.seq16.selected = None;
        }
        true
    }

    /// The steps that the knobs act on, a bit for each.
    fn targets(&self) -> u64 {
        let held = self.seq16.held.iter().flatten().map(|(held, _)| held.step);
        let all = held.chain(self.seq16.selected);
        all.filter(|&step| step < 64)
            .fold(0, |bits, step| bits | 1 << step)
    }

    /// Tracks held and a knob: the volume of that track.
    fn turn_volume(&mut self, track: usize, by: i32, project: &mut Project) {
        self.held_used = true;
        let volume = &mut project.tracks[track].volume;
        *volume = (i32::from(*volume) + by * 2).clamp(0, 200) as u8;
    }

    pub(super) fn next_grid_page(&mut self) {
        self.seq16.page = (self.seq16.page + 1) % PAGES;
    }

    /// The key that a new trig plays, and which notes the grid shows: on a kit those of
    /// the chosen sound, else all of them.
    fn lane(&self, project: &Project) -> (u8, Option<u8>) {
        if project.tracks[self.track].kind == DRUMS {
            let key = FIRST_PAD + self.chosen[self.track];
            (key, Some(key))
        } else {
            (self.row_key[self.track], None)
        }
    }

    pub(super) fn grid_pad(&mut self, pad: usize, down: bool, studio: &mut Studio) {
        let step = step_of(self.seq16.page, pad as u8);
        // Tracks held: the pads choose the track, 1 to 8 on the two top rows.
        if down && self.buttons_down >> buttons::TRACKS & 1 != 0 {
            self.held_used = true;
            let track = usize::from(step % PAGE);
            if track < TRACKS {
                self.choose_track(track);
            }
            return;
        }
        let (key, lane) = self.lane(studio.project);
        let number = studio.engine.pattern(self.track);
        let pattern = &mut studio.project.tracks[self.track].patterns[number];
        if down {
            // A trig past the end makes the pattern long enough to play it.
            let end = u16::from(step / PAGE + 1) * u16::from(PAGE);
            pattern.steps = pattern.steps.max(end);
            let held = Held::press(pattern, step, key, lane);
            self.seq16.held[pad] = Some((held, self.now));
        } else if let Some((held, since)) = self.seq16.held[pad].take() {
            held.release(pattern, self.now.wrapping_sub(since));
        }
    }

    /// Something was tapped on the Digitakt screen.
    pub(super) fn tap_grid(&mut self, tap: Tap, studio: &mut Studio) {
        match tap {
            Tap::Step(step) => self.tap_step(step, studio),
            Tap::GridPage(page) => self.seq16.page = page,
            Tap::ParamPage(page) => self.seq16.params = page,
            Tap::PickTrack(track) => {
                self.seq16.selected = None;
                self.choose_track(usize::from(track));
            }
            Tap::Length => {
                let number = studio.engine.pattern(self.track);
                let pattern = &mut studio.project.tracks[self.track].patterns[number];
                // 16, 32, 48, 64 and round again.
                pattern.steps = if pattern.steps >= 64 {
                    16
                } else {
                    (pattern.steps / 16 + 1) * 16
                };
            }
            Tap::ClearStep => {
                if let Some(step) = self.seq16.selected.take() {
                    let (_, lane) = self.lane(studio.project);
                    let number = studio.engine.pattern(self.track);
                    let pattern = &mut studio.project.tracks[self.track].patterns[number];
                    pattern.locks.clear_step(step, lane.unwrap_or(0));
                    if has_trig(pattern, step, lane) {
                        crate::digi::grid::toggle(pattern, step, 0, lane);
                    }
                }
            }
            Tap::Brightness => {
                let now = self.extras.brightness;
                let next = [5, 10, 25, 50, 100].into_iter().find(|&level| level > now);
                self.extras.brightness = next.unwrap_or(5);
                self.system_changed = true;
            }
            Tap::Sounds => {
                self.seq16.on = false;
                self.page = Page::Inst;
            }
            // The project's screens, where unsaved changes are asked about too.
            Tap::Menu | Tap::Card => {
                self.seq16.on = false;
                self.page = Page::Proj;
                if tap == Tap::Card {
                    self.leave_for(Request::CardMode);
                }
            }
            _ => {}
        }
    }

    /// Seq, Inst, FX, Mixer and Song choose the parameter page. False for other buttons.
    pub(super) fn grid_button(&mut self, button: usize) -> bool {
        use buttons::{FX, INST, MIXER, SEQ, SONG};
        let pages = [SEQ, INST, FX, MIXER, SONG];
        let found = pages.iter().position(|&page| page == button);
        if let Some(page) = found {
            self.seq16.params = page as u8;
        }
        found.is_some()
    }

    /// A knob in grid recording.
    pub(super) fn grid_knob(&mut self, knob: usize, steps: i32, studio: &mut Studio) {
        let by = steps.clamp(-100, 100) as i16;
        for (held, _) in self.seq16.held.iter_mut().flatten() {
            held.knob();
        }
        if self.buttons_down >> buttons::TRACKS & 1 != 0 {
            self.turn_volume(knob, i32::from(by), studio.project);
            return;
        }
        let track = self.track;
        let up =
            |value: u8, most: usize| (i32::from(value) + i32::from(by)).clamp(0, most as i32) as u8;
        match KNOBS[usize::from(self.seq16.params)][knob] {
            Knob::Nothing => {}
            Knob::Set(param) => self.turn_setting(param, by, studio),
            what @ (Knob::Key | Knob::Velocity | Knob::Length | Knob::Chance) => {
                self.turn_trig(what, by, studio);
            }
            Knob::Channel => {
                let of = &mut studio.project.tracks[track].channel;
                *of = up(*of, 16);
            }
            Knob::Delay => {
                let of = &mut studio.project.sends.delay[track];
                *of = up(*of, 100);
            }
            Knob::Reverb => {
                let of = &mut studio.project.sends.reverb[track];
                *of = up(*of, 100);
            }
            Knob::Speed => {
                let of = &mut studio.project.tracks[track].modulation.lfos[LFO_1].rate;
                *of = up(*of, RATE_NAMES.len() - 1);
            }
            Knob::Wave => {
                let of = &mut studio.project.tracks[track].modulation.lfos[LFO_1].shape;
                *of = up(*of, SHAPES.len() - 1);
            }
            Knob::Retrigger => {
                let of = &mut studio.project.tracks[track].modulation.lfos[LFO_1].restart;
                *of = up(*of, 1);
            }
            Knob::Target => self.seq16.target = up(self.seq16.target, DESTINATIONS - 1),
            Knob::Depth => {
                let target = usize::from(self.seq16.target);
                let modulation = &mut studio.project.tracks[track].modulation;
                let of = &mut modulation.amounts[LFO_1][target];
                *of = (i16::from(*of) + by).clamp(-100, 100) as i8;
            }
        }
    }

    /// With steps held or chosen this locks them, else it sets the sound. In grid recording
    /// while it plays, the trig playing takes the lock: that is how movement is recorded.
    fn turn_setting(&mut self, param: usize, by: i16, studio: &mut Studio) {
        let by = by.saturating_mul(locks::nudge(param));
        let slot = self.shown_slot(studio.project);
        let key = self.lane(studio.project).1;
        let lane = key.unwrap_or(0);
        let number = studio.engine.pattern(self.track);
        let mut targets = self.targets();
        let playing = self.playing_step(studio.engine, studio.project);
        let playing = playing.filter(|_| self.seq16.rec || self.recording);
        let track = &mut studio.project.tracks[self.track];
        let base = track.slots[slot];
        let pattern = &mut track.patterns[number];
        if targets == 0 {
            let trig = |step: &u8| *step < 64 && has_trig(pattern, *step, key);
            targets = playing.filter(trig).map_or(0, |step| 1 << step);
        }
        let mut full = false;
        for step in (0..64u8).filter(|step| targets >> step & 1 != 0) {
            let now = pattern.locks.get(step, lane, param as u8);
            let now = now.unwrap_or_else(|| locks::read(&base, param));
            let mut tried = base;
            locks::write(&mut tried, param, now.saturating_add(by));
            let value = locks::read(&tried, param);
            full |= !pattern.locks.set(step, lane, param as u8, value);
        }
        if full {
            self.say("No room for more locks");
        }
        if targets != 0 {
            return;
        }
        // The whole track's sound: on a kit only the chosen one.
        let kit = track.kind == DRUMS;
        for (number, sound) in track.slots.iter_mut().enumerate() {
            if (kit && number == slot) || (!kit && sound.sample != 0) {
                let value = locks::read(sound, param).saturating_add(by);
                locks::write(sound, param, value);
            }
        }
    }

    /// The trigs of the held steps.
    fn turn_trig(&mut self, what: Knob, by: i16, studio: &mut Studio) {
        let targets = self.targets();
        if targets == 0 {
            self.say("Hold a step to change its trig");
            return;
        }
        let lane = self.lane(studio.project).1;
        let number = studio.engine.pattern(self.track);
        let pattern = &mut studio.project.tracks[self.track].patterns[number];
        let count = usize::from(pattern.count);
        let by = i32::from(by);
        for step in (0..64u8).filter(|step| targets >> step & 1 != 0) {
            let on_it = |note: &&mut Note| {
                u32::from(note.start) / STEP == u32::from(step)
                    && lane.is_none_or(|key| note.key == key)
            };
            for note in pattern.notes[..count].iter_mut().filter(on_it) {
                let turned = |value: u8, least: i32, most: i32| {
                    (i32::from(value) + by).clamp(least, most) as u8
                };
                match what {
                    // On a kit the key is which sound it is.
                    Knob::Key if lane.is_none() => note.key = turned(note.key, 0, 127),
                    Knob::Velocity => note.velocity = turned(note.velocity, 1, 127),
                    Knob::Chance => note.chance = turned(note.chance, 0, 100),
                    Knob::Length => {
                        let to = i32::from(note.length) + by * (STEP as i32 / 4);
                        note.length = to.clamp(1, 64 * STEP as i32) as u16;
                    }
                    _ => {}
                }
            }
        }
    }

    /// A tap on a step chooses it and places its trig; again lets it go.
    fn tap_step(&mut self, step: u8, studio: &mut Studio) {
        if self.seq16.selected == Some(step) {
            self.seq16.selected = None;
            return;
        }
        self.seq16.selected = Some(step);
        let (key, lane) = self.lane(studio.project);
        let number = studio.engine.pattern(self.track);
        let pattern = &mut studio.project.tracks[self.track].patterns[number];
        if !has_trig(pattern, step, lane) {
            let end = u16::from(step / PAGE + 1) * u16::from(PAGE);
            pattern.steps = pattern.steps.max(end);
            pattern.locks.clear_step(step, lane.unwrap_or(0));
            crate::digi::grid::toggle(pattern, step, key, lane);
        }
    }

    /// A knob's name and value, and whether it shows a lock.
    fn shown(&self, knob: Knob, studio: &Studio) -> (&'static str, Text, bool) {
        let project = &*studio.project;
        let track = &project.tracks[self.track];
        let pattern = &track.patterns[studio.engine.pattern(self.track)];
        let lane = self.lane(project).1;
        let held = self.held_step();
        let trig = held.and_then(|step| {
            pattern.notes().iter().find(|note| {
                u32::from(note.start) / STEP == u32::from(step)
                    && lane.is_none_or(|key| note.key == key)
            })
        });
        let lfo = track.modulation.lfos[LFO_1];
        let number = |value: i32| text(format_args!("{value}"));
        let word = |value: &str| text(format_args!("{value}"));
        let of_trig = |value: Option<i32>| value.map_or_else(|| word("-"), number);
        let (name, value) = match knob {
            Knob::Nothing => ("", word("")),
            Knob::Set(param) => {
                let lock = held.and_then(|step| {
                    let lane = lane.unwrap_or(0);
                    pattern.locks.get(step, lane, param as u8)
                });
                let value = lock
                    .unwrap_or_else(|| locks::read(&track.slots[self.shown_slot(project)], param));
                let shown = match param {
                    locks::PITCH => number(i32::from(value / 100)),
                    locks::MODE => word(["One shot", "Gate", "Loop"][value.clamp(0, 2) as usize]),
                    locks::FILTER => {
                        word(["Off", "Low", "High", "Band"][value.clamp(0, 3) as usize])
                    }
                    locks::END if value == 0 => word("All"),
                    _ => number(i32::from(value)),
                };
                return (NAMES[param], shown, lock.is_some());
            }
            Knob::Key => ("Note", of_trig(trig.map(|note| i32::from(note.key)))),
            Knob::Velocity => (
                "Velocity",
                of_trig(trig.map(|note| i32::from(note.velocity))),
            ),
            Knob::Length => ("Length", of_trig(trig.map(|note| i32::from(note.length)))),
            Knob::Chance => ("Chance", of_trig(trig.map(|note| i32::from(note.chance)))),
            Knob::Channel if track.channel == 0 => ("MIDI ch", word("Off")),
            Knob::Channel => ("MIDI ch", number(i32::from(track.channel))),
            Knob::Delay => ("Delay", number(i32::from(project.sends.delay[self.track]))),
            Knob::Reverb => (
                "Reverb",
                number(i32::from(project.sends.reverb[self.track])),
            ),
            Knob::Speed => (
                "Speed",
                word(RATE_NAMES[usize::from(lfo.rate) % RATE_NAMES.len()]),
            ),
            Knob::Wave => ("Wave", word(SHAPES[usize::from(lfo.shape) % SHAPES.len()])),
            Knob::Retrigger => ("Retrig", word(if lfo.restart == 0 { "Off" } else { "On" })),
            Knob::Target => (
                "Dest",
                word(DESTINATION_NAMES[usize::from(self.seq16.target)]),
            ),
            Knob::Depth => {
                let amounts = &track.modulation.amounts[LFO_1];
                (
                    "Depth",
                    number(i32::from(amounts[usize::from(self.seq16.target)])),
                )
            }
        };
        (name, value, false)
    }

    /// The step that the right half shows: the first held, else the chosen one.
    fn held_step(&self) -> Option<u8> {
        let mut held = self.seq16.held.iter().flatten();
        held.next()
            .map(|(held, _)| held.step)
            .or(self.seq16.selected)
    }

    /// The sound whose values the knobs show.
    fn shown_slot(&self, project: &Project) -> usize {
        if project.tracks[self.track].kind == DRUMS {
            usize::from(self.chosen[self.track])
        } else {
            0
        }
    }

    /// The step that plays now.
    fn playing_step(&self, engine: &Engine, project: &Project) -> Option<u8> {
        engine
            .playing()
            .then(|| (engine.position(project, self.track) / STEP).min(255) as u8)
    }

    pub(super) fn grid_lights(&self, engine: &Engine, project: &Project) -> [u16; 16] {
        let (_, lane) = self.lane(project);
        let pattern = &project.tracks[self.track].patterns[engine.pattern(self.track)];
        let playing = self.playing_step(engine, project);
        core::array::from_fn(|pad| {
            let step = step_of(self.seq16.page, pad as u8);
            if playing == Some(step) {
                WHITE
            } else if has_trig(pattern, step, lane) {
                RED
            } else {
                0
            }
        })
    }

    /// Steps and tracks on the left, the Digitakt's screen on the right, a bar on top.
    pub(super) fn draw_steps(&mut self, canvas: &mut Canvas, studio: &Studio) {
        canvas.fill(Rect::new(0, 0, WIDTH as i32, HEIGHT as i32), BACKGROUND);
        self.draw_top(canvas, studio);
        self.draw_tracks_strip(canvas, studio);
        self.draw_pages(canvas, studio);
        self.draw_grid_tiles(canvas, studio);
        canvas.fill(Rect::new(640, 56, 3, 424), WHITE);
        self.draw_values(canvas, studio);
    }

    fn boxed(&mut self, canvas: &mut Canvas, at: Rect, label: &str, lit: Option<u16>, tap: Tap) {
        canvas.round(at, 8, lit.unwrap_or(PANEL));
        let ink = if lit.is_some() { BACKGROUND } else { WHITE };
        canvas.text(at, label, Face::B26, ink, Align::Center);
        self.area(at, tap);
    }

    fn draw_top(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let logo = Rect::new(12, 4, 220, 48);
        canvas.text(logo, "STORMIE", Face::B31, AMBER, Align::Left);
        let number = studio.engine.pattern(self.track);
        let tempo = studio.project.tempo;
        let info = text(format_args!(
            "PTN {}   {}.{} BPM",
            number + 1,
            tempo / 10,
            tempo % 10
        ));
        let at = Rect::new(250, 4, 390, 48);
        canvas.text(at, info.as_str(), Face::B26, WHITE, Align::Left);
        let (mode, color) = if self.recording {
            ("LIVE REC", RED)
        } else if self.seq16.rec {
            ("GRID REC", RED)
        } else {
            ("PADS PLAY", WHITE)
        };
        canvas.text(
            Rect::new(660, 4, 220, 48),
            mode,
            Face::B26,
            color,
            Align::Left,
        );
        if studio.engine.playing() {
            let at = Rect::new(806, 4, 70, 48);
            canvas.text(at, "PLAY", Face::B26, AMBER, Align::Left);
        }
        let light = text(format_args!("LIGHT {}%", self.extras.brightness));
        let at = Rect::new(884, 6, 98, 44);
        canvas.round(at, 8, PANEL);
        canvas.text(at, light.as_str(), Face::B18, WHITE, Align::Center);
        self.area(at, Tap::Brightness);
        self.boxed(canvas, Rect::new(990, 6, 140, 44), "USB", None, Tap::Card);
        self.boxed(canvas, Rect::new(1138, 6, 136, 44), "MENU", None, Tap::Menu);
    }

    fn draw_tracks_strip(&mut self, canvas: &mut Canvas, studio: &Studio) {
        for (track, of) in studio.project.tracks.iter().enumerate() {
            let at = Rect::new(4 + track as i32 * 79, 60, 75, 92);
            let chosen = track == self.track;
            let fill = if chosen { WHITE } else { PANEL };
            let ink = if chosen { BACKGROUND } else { WHITE };
            canvas.round(at, 8, fill);
            let label = text(format_args!("T{}", track + 1));
            let name = Rect::new(at.x, 64, 75, 40);
            canvas.text(name, label.as_str(), Face::B26, ink, Align::Center);
            let wide = i32::from(of.volume.min(200)) * 63 / 200;
            canvas.fill(Rect::new(at.x + 6, 112, 63, 10), INK);
            let color = if of.mute != 0 { RED } else { AMBER };
            canvas.fill(Rect::new(at.x + 6, 112, wide, 10), color);
            let level = text(format_args!("{}", of.volume));
            let below = Rect::new(at.x, 124, 75, 26);
            canvas.text(below, level.as_str(), Face::B18, ink, Align::Center);
            self.area(at, Tap::PickTrack(track as u8));
        }
    }

    fn draw_pages(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let number = studio.engine.pattern(self.track);
        let steps = studio.project.tracks[self.track].patterns[number].steps;
        let playing = self.playing_step(studio.engine, studio.project);
        for page in 0..PAGES {
            let at = Rect::new(4 + i32::from(page) * 126, 158, 120, 52);
            let first = page * PAGE + 1;
            let label = text(format_args!("{first}-{}", first + PAGE - 1));
            let used = u16::from(first) <= steps;
            let lit = if page == self.seq16.page {
                Some(WHITE)
            } else {
                used.then_some(SOFT)
            };
            self.boxed(canvas, at, label.as_str(), lit, Tap::GridPage(page));
            if playing.is_some_and(|step| step / PAGE == page) {
                canvas.outline(at, 8, AMBER, 5);
            }
        }
        let length = text(format_args!("LEN {steps}"));
        let at = Rect::new(512, 158, 122, 52);
        self.boxed(canvas, at, length.as_str(), None, Tap::Length);
    }

    fn draw_grid_tiles(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let (_, lane) = self.lane(studio.project);
        let number = studio.engine.pattern(self.track);
        let pattern = &studio.project.tracks[self.track].patterns[number];
        let playing = self.playing_step(studio.engine, studio.project);
        let targets = self.targets();
        for at in 0..PAGE {
            let step = self.seq16.page * PAGE + at;
            let (column, row) = (i32::from(at % 8), i32::from(at / 8));
            let tile = Rect::new(4 + column * 79, 218 + row * 131, 75, 126);
            let trig = has_trig(pattern, step, lane);
            canvas.round(tile, 8, if trig { RED } else { PANEL });
            if playing == Some(step) {
                canvas.outline(tile, 8, WHITE, 6);
            } else if targets >> step & 1 != 0 {
                canvas.outline(tile, 8, AMBER, 6);
            }
            let label = text(format_args!("{}", step + 1));
            canvas.text(tile, label.as_str(), Face::B31, WHITE, Align::Center);
            let locked = pattern.locks.of_note(step, lane.unwrap_or(0));
            if trig && locked != locks::Locked::default() {
                canvas.fill(Rect::new(tile.x + 10, tile.y + 102, 55, 12), AMBER);
            }
            self.area(tile, Tap::Step(step));
        }
    }

    /// The right half: the track, its 8 settings in 2 rows of 4, and the 5 pages.
    fn draw_values(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let page = self.seq16.params;
        let kit = studio.project.tracks[self.track].kind == DRUMS;
        let title = if kit {
            let sound = self.chosen[self.track] + 1;
            text(format_args!("T{}  SOUND {sound}", self.track + 1))
        } else {
            text(format_args!("T{}", self.track + 1))
        };
        let at = Rect::new(656, 62, 300, 48);
        canvas.text(at, title.as_str(), Face::B31, WHITE, Align::Left);
        if self.seq16.selected.is_none() {
            // A new project's tracks are silent until something is loaded.
            let track = &studio.project.tracks[self.track];
            let samples = matches!(track.kind, DRUMS | KEYS);
            let silent = samples && track.slots.iter().all(|slot| slot.sample == 0);
            let (label, lit) = if silent {
                ("NO SOUND - LOAD", Some(AMBER))
            } else {
                ("SOUNDS", None)
            };
            let at = Rect::new(1020, 62, 254, 46);
            self.boxed(canvas, at, label, lit, Tap::Sounds);
        }
        if let Some(step) = self.seq16.selected {
            let label = text(format_args!("STEP {}", step + 1));
            let at = Rect::new(940, 62, 170, 48);
            canvas.text(at, label.as_str(), Face::B26, AMBER, Align::Left);
            let at = Rect::new(1130, 62, 144, 46);
            self.boxed(canvas, at, "DELETE", Some(RED), Tap::ClearStep);
        }
        for (at, &knob) in KNOBS[usize::from(page)].iter().enumerate() {
            let (name, value, locked) = self.shown(knob, studio);
            let (column, row) = (at as i32 % 4, at as i32 / 4);
            let tile = Rect::new(650 + column * 157, 118 + row * 144, 151, 138);
            let fill = if locked { AMBER } else { PANEL };
            let ink = if locked { BACKGROUND } else { WHITE };
            canvas.round(tile, 10, fill);
            let top = Rect::new(tile.x, tile.y + 8, 151, 28);
            canvas.text(top, name, Face::B18, ink, Align::Center);
            let middle = Rect::new(tile.x, tile.y + 52, 151, 60);
            canvas.text(middle, value.as_str(), Face::B31, ink, Align::Center);
        }
        for (number, name) in PAGE_NAMES.iter().enumerate() {
            let at = Rect::new(650 + number as i32 * 125, 410, 121, 66);
            let lit = (number == usize::from(page)).then_some(WHITE);
            self.boxed(canvas, at, name, lit, Tap::ParamPage(number as u8));
        }
    }
}
