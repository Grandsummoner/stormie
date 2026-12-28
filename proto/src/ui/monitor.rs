//! How busy the bento is, a tab of the Proj page (issue #42).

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

/// The sound in the upper row, the rest in the lower one.
const TILES: usize = 9;
const ACROSS: usize = 5;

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

    /// The name, value and line under it of one tile.
    fn tile(&self, n: usize) -> (&'static str, Text, Text) {
        let (now, high) = (&self.now, &self.highest);
        let percent = |name, now: u16, high: u16| {
            let most = text(format_args!("highest {high} %"));
            (name, text(format_args!("{now} %")), most)
        };
        let since = |name, count: u32, before: u32| {
            let count = count.saturating_sub(before);
            let under = text(format_args!("since the reset"));
            (name, text(format_args!("{count}")), under)
        };
        match n {
            0 => percent("Sound", now.sound, high.sound),
            1 => percent("Slowest piece", now.worst, high.worst),
            2 => (
                "Voices",
                text(format_args!("{}", now.voices)),
                text(format_args!("highest {}", high.voices)),
            ),
            3 => since("Late", now.late, self.late_before),
            4 => since("Dropped", now.dropped, self.dropped_before),
            5 => percent("Screen core", now.drawing, high.drawing),
            6 => (
                "Picture",
                text(format_args!("{} ms", now.picture_ms)),
                text(format_args!("highest {} ms", high.picture_ms)),
            ),
            7 => since("Card behind", now.gaps, self.gaps_before),
            _ => (
                "Samples",
                text(format_args!("{} MB", now.samples)),
                text(format_args!("of {} MB", now.memory)),
            ),
        }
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
        let at = Rect::new(16, 10, 700, 46);
        canvas.text(at, "Monitor", Face::B41, TEXT, Align::Left);
        for n in 0..TILES {
            // One tile's words at a time: the screen is drawn deep in the stack.
            let (name, value, under) = self.extras.monitor.tile(n);
            let rect = Rect::new(
                4 + (n % ACROSS) as i32 * 256,
                76 + (n / ACROSS) as i32 * 140,
                248,
                132,
            );
            canvas.round(rect, 8, PANEL);
            let line = |y, high| Rect::new(rect.x + 14, rect.y + y, rect.wide - 20, high);
            canvas.text(line(8, 24), name, Face::M17, DIM, Align::Left);
            canvas.text(line(40, 48), value.as_str(), Face::B41, TEXT, Align::Left);
            canvas.text(line(98, 24), under.as_str(), Face::S19, DIM, Align::Left);
        }
        let reset = Rect::new(1124, 390, 152, 46);
        let label = ("Reset", Face::S22);
        self.push_button(canvas, reset, label, Style::Plain, Tap::ResetMonitor);
    }
}
