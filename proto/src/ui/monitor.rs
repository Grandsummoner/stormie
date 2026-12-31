//! How busy the bento is, on Proj's Bento tab (issue #42).

use crate::engine::VOICES;
use crate::ui::canvas::*;
use crate::ui::draw::Style;
use crate::ui::*;

/// What the program around the screens measures, about twice a second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Measured {
    /// Percent of its time that the first core spent mixing the sound.
    pub sound: u16,
    /// The longest one piece of sound took to mix, in percent of the time it plays.
    pub worst: u16,
    /// Percent of its time that the second core spent drawing.
    pub drawing: u16,
    /// How long the last picture took.
    pub picture_ms: u16,
    pub voices: u16,
    /// Pieces of sound that weren't ready in time, and sounds faded out to prevent that,
    /// both counted since the groovebox started.
    pub late: u32,
    pub dropped: u32,
    /// How often a sound went on without a piece that the card hadn't brought yet, counted
    /// like those.
    pub gaps: u32,
    /// Memory for samples, in megabytes.
    pub samples: u16,
    pub memory: u16,
}

/// What the page shows: the latest, the highest since the last reset, and the counts then.
#[derive(Debug, Clone, Copy, Default)]
pub struct Monitor {
    now: Measured,
    highest: Measured,
    late_before: u32,
    dropped_before: u32,
    gaps_before: u32,
}

/// The sound in the upper row, the screen and what went wrong in the lower one.
const TILES: usize = 6;
const ACROSS: usize = 3;

/// One box: what it says, a note beside its name and how full its bar is, in percent.
struct Shown {
    name: &'static str,
    value: Text,
    note: Text,
    full: u16,
}

impl Monitor {
    fn take(&mut self, now: Measured) {
        let high = &mut self.highest;
        high.sound = high.sound.max(now.sound);
        high.worst = high.worst.max(now.worst);
        high.drawing = high.drawing.max(now.drawing);
        high.picture_ms = high.picture_ms.max(now.picture_ms);
        high.voices = high.voices.max(now.voices);
        self.now = now;
    }

    fn tile(&self, n: usize) -> Shown {
        let (now, high) = (&self.now, &self.highest);
        let shown = |name, value, note, full| Shown {
            name,
            value,
            note,
            full,
        };
        let percent = |name, now: u16, high: u16| {
            let most = text(format_args!("highest {high} %"));
            shown(name, text(format_args!("{now} %")), most, now)
        };
        match n {
            0 => percent("Sound", now.sound, high.sound),
            1 => percent("Slowest piece", now.worst, high.worst),
            2 => {
                let value = text(format_args!("{}", now.voices));
                let most = text(format_args!("highest {}", high.voices));
                shown("Voices", value, most, now.voices * 100 / VOICES as u16)
            }
            3 => percent("Screen core", now.drawing, high.drawing),
            4 => {
                let value = text(format_args!("{} ms", now.picture_ms));
                let most = text(format_args!("highest {} ms", high.picture_ms));
                shown("Picture", value, most, now.picture_ms)
            }
            _ => {
                let late = now.late.saturating_sub(self.late_before);
                let dropped = now.dropped.saturating_sub(self.dropped_before);
                let gaps = now.gaps.saturating_sub(self.gaps_before);
                let value = text(format_args!("{late} / {dropped}"));
                let note = text(format_args!("card behind {gaps}"));
                let full = if late + dropped + gaps > 0 { 100 } else { 0 };
                shown("Late / dropped", value, note, full)
            }
        }
    }

    /// Memory for samples, in megabytes, or 0 if not measured.
    pub(super) fn memory(&self) -> u16 {
        self.now.memory
    }

    pub(super) fn reset(&mut self) {
        self.highest = self.now;
        self.late_before = self.now.late;
        self.dropped_before = self.now.dropped;
        self.gaps_before = self.now.gaps;
    }
}

impl Ui {
    /// New measurements for the system monitor.
    pub fn measured(&mut self, now: Measured) {
        self.extras.monitor.take(now);
    }

    pub(super) fn draw_monitor(&mut self, canvas: &mut Canvas) {
        for n in 0..TILES {
            // One box's words at a time: the screen is drawn deep in the stack.
            let shown = self.extras.monitor.tile(n);
            let rect = Rect::new(
                4 + (n % ACROSS) as i32 * 424,
                104 + (n / ACROSS) as i32 * 142,
                416,
                134,
            );
            canvas.round(rect, 8, PANEL);
            let line = |y, high| Rect::new(rect.x + 16, rect.y + y, rect.wide - 32, high);
            canvas.text(line(10, 26), shown.name, Face::S19, DIM, Align::Left);
            canvas.text(
                line(10, 26),
                shown.note.as_str(),
                Face::S19,
                DIM,
                Align::Right,
            );
            // Green, orange from half way.
            let color = if shown.full < 50 { GREEN } else { AMBER };
            let value = shown.value.as_str();
            canvas.text(line(40, 54), value, Face::B41, color, Align::Left);
            let bed = line(108, 12);
            canvas.round(bed, 6, LINE);
            let wide = bed.wide * i32::from(shown.full.min(100)) / 100;
            if wide > 0 {
                let bar = Rect::new(bed.x, bed.y, wide.max(bed.high), bed.high);
                canvas.round(bar, 6, color);
            }
        }
        let reset = Rect::new(1124, 390, 152, 46);
        let label = ("Reset highs", Face::S19);
        self.push_button(canvas, reset, label, Style::Plain, Tap::ResetMonitor);
    }
}
