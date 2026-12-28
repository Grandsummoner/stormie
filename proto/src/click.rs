//! The metronome's click, and how it is set.

/// What Proj, System sets. Kept in `system.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Percent. 0 is no metronome.
    pub level: u8,
    /// Bars counted before recording starts: 0 to [`MOST_BARS`].
    pub count_in: u8,
    /// 0 is the headphones, 1 to 3 are Out 1 to 3.
    pub output: u8,
}

pub const MOST_BARS: u8 = 2;
pub const OUTPUTS: u8 = 3;
/// What a count-in clicks at while the metronome is off.
const COUNT_IN_LEVEL: u8 = 50;

impl Settings {
    pub const DEFAULT: Self = Self {
        level: 0,
        count_in: 0,
        output: 0,
    };

    /// Within the ranges.
    pub fn new(level: u8, count_in: u8, output: u8) -> Self {
        Self {
            level: level.min(100),
            count_in: count_in.min(MOST_BARS),
            output: output.min(OUTPUTS),
        }
    }

    pub fn count_in_level(&self) -> u8 {
        match self.level {
            0 => COUNT_IN_LEVEL,
            level => level,
        }
    }
}

/// A short tone that dies away, higher on the first beat of a bar.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sound {
    /// Moments still to come.
    left: u16,
    /// The last two values of the tone, and what makes the next one of them.
    last: [f32; 2],
    turn: f32,
    amplitude: f32,
}

/// 30 ms.
const LENGTH: u16 = 1440;
/// What is left of the tone after each moment.
const DECAY: f32 = 0.996;
/// The loudest click, of the full scale.
const LOUDEST: f32 = 0.5;

impl Sound {
    pub(crate) const SILENT: Self = Self {
        left: 0,
        last: [0.0; 2],
        turn: 0.0,
        amplitude: 0.0,
    };

    pub(crate) fn start(level: u8, accent: bool) -> Self {
        // 2 cos w and sin w for 2000 Hz and 1000 Hz at 48 kHz.
        let (turn, first) = if accent {
            (1.931_851_6, 0.258_819)
        } else {
            (1.982_889_8, 0.130_526_2)
        };
        Self {
            left: LENGTH,
            last: [first, 0.0],
            turn,
            amplitude: f32::from(level.min(100)) / 100.0 * LOUDEST,
        }
    }

    pub(crate) fn next(&mut self) -> f32 {
        if self.left == 0 {
            return 0.0;
        }
        self.left -= 1;
        let [now, before] = self.last;
        self.last = [self.turn * now - before, now];
        let value = before * self.amplitude;
        self.amplitude *= DECAY;
        value
    }
}
