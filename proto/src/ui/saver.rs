//! The screen while nobody touches the bento (#158): first a box for each track that lights
//! up as it plays, then nothing. The pads keep their lights.

use super::canvas::*;
use super::*;

/// What the minutes can be set to, 0 being never.
pub const AFTER: [u8; 6] = [0, 1, 2, 5, 10, 30];
pub(crate) const SAVER_AFTER: u8 = 2;
pub(crate) const OFF_AFTER: u8 = 5;
const MINUTE: u32 = 60_000;
/// With nothing playing, each box glows this long in turn.
const GLOW_MS: u32 = 2_000;
/// Quieter than this, a track doesn't count as playing.
const HEARD: f32 = 0.004;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Page,
    Saver,
    Dark,
}

impl Ui {
    /// A pad, a button, a knob or the screen was touched.
    pub(super) fn used(&mut self) {
        self.used_at = self.now;
    }

    /// How long nobody has touched the bento, in milliseconds.
    pub fn left_alone(&self) -> u32 {
        self.now.wrapping_sub(self.used_at)
    }

    /// What the screen shows, going by how long it has been left alone.
    pub fn screen(&self) -> Screen {
        let idle = self.left_alone();
        let past = |minutes: u8| minutes > 0 && idle >= u32::from(minutes) * MINUTE;
        if past(self.extras.off_after) {
            Screen::Dark
        } else if past(self.extras.saver_after) {
            Screen::Saver
        } else {
            Screen::Page
        }
    }

    /// Eight boxes, one for each track, laid out like the pads of two rows.
    #[inline(never)] // its own frame: drawing is deep in the stack
    pub(super) fn draw_saver(&self, canvas: &mut Canvas, studio: &Studio) {
        let levels: [f32; TRACKS] = core::array::from_fn(|track| {
            let [left, right] = studio.engine.level(track);
            left.max(right)
        });
        let quiet = levels.iter().all(|&level| level < HEARD);
        for (n, (&level, color)) in levels.iter().zip(TRACK_COLORS).enumerate() {
            let percent = if quiet {
                // Up and down again, one box after another.
                let turn = (self.now / GLOW_MS) as usize % TRACKS;
                let at = self.now % GLOW_MS;
                let up = at.min(GLOW_MS - at) * 100 / (GLOW_MS / 2);
                8 + if turn == n { up * 27 / 100 } else { 0 }
            } else if level < HEARD {
                8
            } else {
                40 + (super::pages::tracks::shown_level(level).clamp(0.0, 1.0) * 60.0) as u32
            };
            let (column, row) = (n as i32 % 4, n as i32 / 4);
            let place = Rect::new(8 + column * 318, 8 + row * 236, 310, 228);
            canvas.round(place, 24, shade(color, BACKGROUND, percent));
        }
    }
}
