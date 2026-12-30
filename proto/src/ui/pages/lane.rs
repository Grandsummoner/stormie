//! A lane of the pattern, or the velocities of its notes, over the whole of Seq (#145): the
//! notes are faint behind, and a finger draws.

use crate::modulation::{DESTINATIONS, DESTINATION_NAMES, LANE_A, LANE_MOST, POINTS};
use crate::project::STEP;
use crate::ui::canvas::*;
use crate::ui::draw::{Style, BOTTOM};
use crate::ui::roll::{View, HIGH, TOP};
use crate::ui::*;

/// What the view can show: the two lanes, then the velocities.
pub(in crate::ui) const VELOCITY_ROW: usize = 2;
/// How wide the column of names is.
pub(in crate::ui) const LANE_LEFT: i32 = 180;
/// This near the middle, a lane's value is the middle.
const FLAT: i32 = 8;

/// What a lane changes, the first of them if the Mod tab gave it more.
fn target(track: &Track, lane: usize) -> Option<usize> {
    let amounts = track.modulation.amounts[LANE_A + lane];
    amounts.iter().position(|&amount| amount != 0)
}

impl Ui {
    /// The names on the left, the values and the notes behind them.
    #[inline(never)] // its own frame: drawing is deep in the stack
    pub(in crate::ui) fn draw_lane_view(
        &mut self,
        canvas: &mut Canvas,
        studio: &Studio,
        view: &View,
        number: usize,
    ) {
        let track = &studio.project.tracks[self.track];
        let pattern = &track.patterns[number];
        let shown = usize::from(self.lane_row).saturating_sub(1);
        let color = TRACK_COLORS[self.track];
        canvas.fill(Rect::new(0, 0, WIDTH as i32, TOP), BAR_FILL);
        let body = Rect::new(view.left, TOP, view.wide(), HIGH);
        canvas.fill(body, PANEL);
        self.draw_grid(canvas, view);
        self.draw_faint_notes(canvas, pattern, view);
        let span = |start: u32, length: u32| {
            let from = view.x(start).max(view.left);
            let to = view.x(start + length).min(WIDTH as i32);
            (from, to - from)
        };
        if shown == VELOCITY_ROW {
            for note in pattern.notes() {
                let (from, wide) = span(note.start.into(), STEP);
                let high = i32::from(note.velocity) * (HIGH - 8) / 127;
                if wide > 0 {
                    let bar = Rect::new(from, TOP + HIGH - high, (wide / 2).max(3), high);
                    canvas.fill(bar, color);
                }
            }
        } else {
            let middle = TOP + HIGH / 2;
            canvas.fill(Rect::new(view.left, middle, view.wide(), 2), LINE);
            let steps = usize::from(pattern.steps).clamp(1, POINTS);
            for (at, &value) in pattern.lanes[shown][..steps].iter().enumerate() {
                let (from, wide) = span(at as u32 * STEP, STEP);
                let high = i32::from(value) * (HIGH / 2 - 6) / i32::from(LANE_MOST);
                if wide > 0 && high != 0 {
                    let top = middle - high.max(0);
                    canvas.fill(Rect::new(from, top, (wide - 1).max(1), high.abs()), color);
                }
            }
        }
        self.area(body, Tap::Lane(shown as u8));
        self.draw_lane_names(canvas, track, view, shown);
    }

    fn draw_faint_notes(&self, canvas: &mut Canvas, pattern: &Pattern, view: &View) {
        let color = shade(TRACK_COLORS[self.track], PANEL, 25);
        let keys = || pattern.notes().iter().map(|note| i32::from(note.key));
        let lowest = keys().min().unwrap_or(0);
        // All of the notes' rows fit, each a row of the roll at most.
        let rows = (keys().max().unwrap_or(0) - lowest + 1).max(view.rows);
        let high = HIGH / rows;
        for note in pattern.notes() {
            let start = u32::from(note.start);
            let from = view.x(start).max(view.left);
            let to = view.x(start + u32::from(note.length)).min(WIDTH as i32);
            let y = TOP + HIGH - (i32::from(note.key) - lowest + 1) * high;
            if to - from >= 2 {
                canvas.fill(Rect::new(from, y, to - from - 1, (high - 1).max(2)), color);
            }
        }
    }

    fn draw_lane_names(&mut self, canvas: &mut Canvas, track: &Track, view: &View, shown: usize) {
        let high = HIGH / 3;
        for (row, name) in ["Lane A", "Lane B", "Velocity"].into_iter().enumerate() {
            let rect = Rect::new(4, TOP + 4 + row as i32 * high, view.left - 10, high - 8);
            let chosen = row == shown;
            let (fill, ink) = if chosen { (WHITE, INK) } else { (BUTTON, TEXT) };
            canvas.round(rect, 8, fill);
            let upper = Rect::new(rect.x, rect.y, rect.wide, rect.high / 2 + 8);
            canvas.text(upper, name, Face::S22, ink, Align::Center);
            if row < VELOCITY_ROW {
                let words = target(track, row).map_or("Nothing yet", |to| DESTINATION_NAMES[to]);
                let lower = Rect::new(rect.x, rect.y + rect.high / 2, rect.wide, rect.high / 2);
                canvas.text(
                    lower,
                    words,
                    Face::S19,
                    if chosen { INK } else { DIM },
                    Align::Center,
                );
            }
            self.area(rect, Tap::LaneRow(row as u8));
        }
    }

    /// A tap on a name shows it, a second one chooses what the lane changes.
    pub(in crate::ui) fn choose_lane(&mut self, row: usize) {
        if usize::from(self.lane_row) == row + 1 && row < VELOCITY_ROW {
            self.question = Some(Question::Target);
        }
        self.lane_row = row as u8 + 1;
    }

    /// The destinations, four in a row.
    #[inline(never)] // its own frame: drawing is deep in the stack
    pub(in crate::ui) fn draw_target_question(&mut self, canvas: &mut Canvas, studio: &Studio) {
        let lane = usize::from(self.lane_row).saturating_sub(1).min(1);
        let set = target(&studio.project.tracks[self.track], lane);
        self.area_count = 0;
        canvas.dim(Rect::new(0, 0, WIDTH as i32, BOTTOM));
        let popup = Rect::new(240, 70, 800, 300);
        canvas.round(popup, 12, POPUP);
        canvas.outline(popup, 12, POPUP_EDGE, 2);
        let title = text(format_args!("Lane {} changes", ['A', 'B'][lane]));
        let at = Rect::new(268, 88, 744, 44);
        canvas.text(at, title.as_str(), Face::B31, TEXT, Align::Left);
        for (to, name) in DESTINATION_NAMES.into_iter().enumerate() {
            let (column, row) = (to as i32 % 4, to as i32 / 4);
            let rect = Rect::new(268 + column * 188, 144 + row * 68, 180, 60);
            let style = Style::on(set == Some(to), Style::Plain);
            self.push_button(
                canvas,
                rect,
                (name, Face::S22),
                style,
                Tap::Choose(to as u8),
            );
        }
        let cancel = Rect::new(832, 296, 180, 60);
        self.push_button(
            canvas,
            cancel,
            ("Cancel", Face::S22),
            Style::Plain,
            Tap::Dismiss,
        );
    }

    /// The lane changes this one thing now: its row of the Mod tab is filled in.
    pub(in crate::ui) fn set_target(&mut self, to: usize, project: &mut Project) {
        let lane = usize::from(self.lane_row).saturating_sub(1).min(1);
        let amounts = &mut project.tracks[self.track].modulation.amounts[LANE_A + lane];
        let to = to.min(DESTINATIONS - 1);
        let amount = match amounts[to] {
            0 => 100,
            kept => kept,
        };
        *amounts = [0; DESTINATIONS];
        amounts[to] = amount;
    }

    /// A finger on the values of Seq's lane view, or moving over them.
    pub(in crate::ui) fn draw_on_seq(&mut self, (x, y): (i32, i32), studio: &mut Studio) {
        let Some((lane, before)) = self.pencil else {
            return;
        };
        let number = studio.engine.pattern(self.track);
        let view = self.roll_view(studio.project, number);
        let track = &mut studio.project.tracks[self.track];
        if lane < VELOCITY_ROW && target(track, lane).is_none() {
            (self.pencil, self.question) = (None, Some(Question::Target));
            return;
        }
        let pattern = &mut track.patterns[number];
        let steps = usize::from(pattern.steps).clamp(1, POINTS);
        let at = (view.tick(x.max(view.left)) / STEP) as usize;
        let at = at.min(steps - 1);
        // All the steps since the last place, so that a quick finger leaves no gaps.
        let from = before.map_or(at, usize::from);
        let (first, last) = (from.min(at), from.max(at));
        if lane == VELOCITY_ROW {
            let velocity = (TOP + HIGH - y) * 127 / (HIGH - 8);
            let count = usize::from(pattern.count).min(NOTES);
            for note in &mut pattern.notes[..count] {
                if (first..=last).contains(&(usize::from(note.start) / STEP as usize)) {
                    note.velocity = velocity.clamp(1, 127) as u8;
                }
            }
        } else {
            let value = (TOP + HIGH / 2 - y) * i32::from(LANE_MOST) / (HIGH / 2 - 6);
            let value = if value.abs() < FLAT { 0 } else { value };
            pattern.lanes[lane][first..=last].fill(value.clamp(-100, 100) as i8);
        }
        self.pencil = Some((lane, Some(at as u16)));
    }
}
