//! A scene is more than its patterns: it can remember how the mix sounds, and says how it
//! comes in. The effects' part of the mix isn't saved in the project.

use super::canvas::*;
use super::draw::Style;
use super::*;
use crate::transition;

/// When a scene starts.
pub const COMES_IN: [&str; 2] = ["Pattern end", "Next bar"];
/// What can be heard on the way into it, in the order the knob goes: then a drum fill out of
/// each of the drum track's patterns.
pub(super) const WITH: [u8; 3] = [transition::NOTHING, transition::SWEEP, transition::ECHO];
pub(super) const WITHS: usize = WITH.len() + PATTERNS;

/// The knob's place for what a scene has.
pub(super) fn with_at(mix: &SceneMix) -> usize {
    if mix.transition == transition::FILL {
        return WITH.len() + usize::from(mix.fill).min(PATTERNS - 1);
    }
    WITH.iter()
        .position(|with| *with == mix.transition)
        .unwrap_or(0)
}

/// Give a scene what is at this place.
pub(super) fn set_with(mix: &mut SceneMix, at: usize) {
    match WITH.get(at) {
        Some(with) => mix.transition = *with,
        None => {
            mix.transition = transition::FILL;
            mix.fill = (at - WITH.len()).min(PATTERNS - 1) as u8;
        }
    }
}

fn with_name(mix: &SceneMix) -> Text {
    let name = match mix.transition {
        transition::SWEEP => "Filter sweep",
        transition::ECHO => "Echo tail",
        transition::FILL => {
            let letter = (b'A' + mix.fill.min(PATTERNS as u8 - 1)) as char;
            return text(format_args!("Fill {letter}"));
        }
        _ => "Nothing",
    };
    text(format_args!("{name}"))
}
/// What a scene can keep of the sound.
pub(super) const KEPT: [&str; 3] = ["Mutes", "Levels", "Effects"];

/// What a scene found on the effects, which don't sound yet and aren't saved. The rest of
/// its mix is the project's, see [`SceneMix`].
#[derive(Debug, Clone, Copy)]
pub struct SceneSound {
    /// The effects were kept since the project was opened.
    kept: bool,
    sends: [u8; TRACKS],
    delays: [u8; TRACKS],
    inserts: [[Insert; 2]; TRACKS + 1],
}

impl SceneSound {
    pub const EMPTY: Self = Self {
        kept: false,
        sends: [0; TRACKS],
        delays: [0; TRACKS],
        inserts: [[Insert::EMPTY; 2]; TRACKS + 1],
    };
}

impl Ui {
    /// Remember the mix as it is now in this scene.
    pub fn keep_sound(&mut self, scene: usize, project: &mut Project) {
        let mix = &mut project.mixes[scene];
        mix.saved = 1;
        mix.muted = self.muted;
        mix.volume = core::array::from_fn(|track| project.tracks[track].volume);
        mix.pan = core::array::from_fn(|track| project.tracks[track].pan);
        let extras = &mut self.extras;
        let sound = &mut extras.scene_sounds[scene];
        (sound.sends, sound.delays) = (project.sends.reverb, project.sends.delay);
        sound.inserts = project.inserts;
        sound.kept = true;
    }

    fn bring_back(&mut self, scene: usize, project: &mut Project) {
        let mix = project.mixes[scene];
        if mix.saved == 0 {
            return;
        }
        if mix.keeps(0) {
            self.muted = mix.muted;
            self.apply_mutes(project);
        }
        if mix.keeps(1) {
            for (number, track) in project.tracks.iter_mut().enumerate() {
                (track.volume, track.pan) = (mix.volume[number], mix.pan[number]);
            }
        }
        // Only what was kept since the project was opened: a saved scene doesn't have them.
        let sound = self.extras.scene_sounds[scene];
        if mix.keeps(2) && sound.kept {
            self.hands.brought_back();
            (project.sends.reverb, project.sends.delay) = (sound.sends, sound.delays);
            project.inserts = sound.inserts;
        }
    }

    /// Start a scene, when it says it comes in.
    pub(super) fn launch_scene(&mut self, scene: usize, studio: &mut Studio) {
        if scene >= usize::from(studio.project.scene_count) {
            return;
        }
        self.scene = scene;
        studio.engine.queue_scene(studio.project, scene);
        if studio.project.mixes[scene].comes_in == 1 {
            studio.engine.at_next_bar();
        }
        self.coming = Some(scene);
        self.follow(studio);
    }

    /// Change the mix when a scene's patterns have started. Call this all the time.
    pub fn follow(&mut self, studio: &mut Studio) {
        let extras = &self.extras;
        studio.engine.set_volumes(extras.master, extras.outputs);
        studio.engine.set_click(self.extras.click);
        self.follow_jam(studio);
        self.follow_moves(studio);
        // The pads try presets in the browser, so the song stops there (#81).
        if self.browsing() && studio.engine.playing() {
            studio.engine.stop();
        }
        let waiting = (0..TRACKS).any(|track| studio.engine.queued(track).is_some());
        if !waiting {
            if let Some(scene) = self.coming.take() {
                self.bring_back(scene, studio.project);
            }
        }
        let part = studio.engine.part().filter(|_| studio.engine.playing());
        if part != self.song_part {
            self.song_part = part;
            if let Some(part) = part {
                let scene = usize::from(studio.project.song[part].scene);
                self.bring_back(scene % SCENES, studio.project);
            }
        }
    }

    /// Whole scenes, laid out as the pads are, and under them how the chosen one comes in.
    pub(super) fn draw_scenes(&mut self, canvas: &mut Canvas, studio: &Studio) {
        for scene in 0..SCENES {
            let (column, row) = ((scene % 8) as i32, (scene / 8) as i32);
            let rect = Rect::new(4 + column * 160, 4 + row * 134, 152, 130);
            self.draw_scene(canvas, studio, scene, rect);
        }
        let name = self.extras.scene_names[self.scene];
        let mix = studio.project.mixes[self.scene];
        let with = with_name(&mix);
        let long = transition::LENGTHS.len();
        let over = transition::LENGTH_NAMES[usize::from(mix.length).min(long - 1)];
        let choices = [
            (
                "Comes in",
                COMES_IN[usize::from(mix.comes_in) % COMES_IN.len()],
                TEXT,
            ),
            ("With", with.as_str(), TEXT),
            (
                "Over",
                over,
                if mix.transition == transition::NOTHING {
                    DIM
                } else {
                    TEXT
                },
            ),
        ];
        for (column, (title, value, ink)) in choices.into_iter().enumerate() {
            let rect = Rect::new(column as i32 * 160 + 4, 302, 152, 96);
            canvas.round(rect, 8, PANEL);
            let line = |y, high| Rect::new(rect.x + 12, y, rect.wide - 16, high);
            canvas.text(line(308, 26), title, Face::S19, DIM, Align::Left);
            canvas.text(line(340, 44), value, Face::B26, ink, Align::Left);
        }
        let title = text(format_args!("{} brings back its", name.as_str()));
        let at = Rect::new(492, 274, 440, 26);
        canvas.text(at, title.as_str(), Face::S19, DIM, Align::Left);
        for (n, label) in KEPT.into_iter().enumerate() {
            let rect = Rect::new((n as i32 + 3) * 160 + 4, 302, 152, 96);
            let on = mix.saved != 0 && mix.keeps(n);
            let style = Style::on(on, Style::Plain);
            self.push_button(canvas, rect, (label, Face::B26), style, Tap::Keep(n as u8));
        }
        if mix.saved == 0 {
            let at = Rect::new(800, 404, 468, 26);
            canvas.text(
                at,
                "No mix saved: use the menu",
                Face::S19,
                DIM,
                Align::Right,
            );
        }
    }

    fn draw_scene(&mut self, canvas: &mut Canvas, studio: &Studio, scene: usize, rect: Rect) {
        if scene >= usize::from(studio.project.scene_count) {
            canvas.outline(rect, 8, TRACK_BED, 2);
            return;
        }
        let patterns = studio.project.scenes[scene];
        let engine = &studio.engine;
        let playing =
            engine.playing() && (0..TRACKS).all(|n| engine.pattern(n) == usize::from(patterns[n]));
        let queued = self.coming == Some(scene);
        canvas.round(rect, 8, PANEL);
        if scene == self.scene {
            canvas.outline(rect, 8, WHITE, 4);
        }
        let line = |y, high| Rect::new(rect.x + 4, rect.y + y, rect.wide - 8, high);
        let name = self.extras.scene_names[scene];
        canvas.text(line(8, 30), name.as_str(), Face::B26, TEXT, Align::Center);
        // The pattern each track plays in it, in the track's colour.
        for (track, pattern) in patterns.iter().enumerate() {
            let x = rect.x + 16 + (track % 4) as i32 * 32;
            let y = rect.y + 46 + (track / 4) as i32 * 28;
            let pattern = usize::from(*pattern).min(PATTERNS - 1);
            if studio.project.tracks[track].patterns[pattern].count > 0 {
                let mark = Rect::new(x, y, 26, 24);
                canvas.round(mark, 4, TRACK_COLORS[track]);
                let letter = text(format_args!("{}", (b'A' + pattern as u8) as char));
                canvas.text(mark, letter.as_str(), Face::B18, INK, Align::Center);
            }
        }
        let state = match (queued, playing) {
            (true, _) => "next",
            (false, true) => "playing",
            (false, false) => "",
        };
        let color = if queued { WHITE } else { GREEN };
        canvas.text(line(102, 24), state, Face::B18, color, Align::Center);
        self.area(rect, Tap::Scene(scene as u8));
    }

    pub(super) fn tap_keep(&mut self, what: u8, project: &mut Project) {
        project.mixes[self.scene].keeps ^= 1 << what;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_knob_goes_through_all_the_ways_in() {
        let mut mix = SceneMix::EMPTY;
        let mut names = Vec::new();
        for at in 0..WITHS {
            set_with(&mut mix, at);
            assert_eq!(with_at(&mix), at);
            names.push(with_name(&mix).as_str().to_string());
        }
        assert_eq!(
            names[..4],
            ["Nothing", "Filter sweep", "Echo tail", "Fill A"]
        );
        assert_eq!(names.last().map(String::as_str), Some("Fill H"));
    }
}
