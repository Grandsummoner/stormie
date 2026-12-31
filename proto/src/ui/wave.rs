//! The shape of a sound as the screens draw it: the loudest in each of a row of columns.
//! Looking through a whole sample takes far longer than drawing a strip of the screen, so
//! it is done once and kept.

use super::canvas::*;
use super::zoom::View;
use crate::engine::SampleInfo;

/// The most columns a waveform has.
const COLUMNS: usize = 312;
/// How many values of a column are looked at, spread over it.
const LOOKS: usize = 200;

#[derive(Debug, Clone, Copy)]
pub(super) struct Peaks {
    /// Where the sound is, which of its moments, and how many columns: what `peaks` were
    /// made from.
    from: (u32, u32, u32, usize),
    peaks: [u8; COLUMNS],
}

/// Where a waveform goes: from `x`, this wide, around the row `middle`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Wave {
    pub x: i32,
    pub span: i32,
    pub middle: i32,
    /// How far up and down the loudest goes.
    pub half: i32,
}

impl Peaks {
    pub(super) const NONE: Self = Self {
        from: (0, 0, 0, 0),
        peaks: [0; COLUMNS],
    };

    /// Look through the sound, unless that was done for this one already. Of a streamed
    /// sound only the start is in memory, and only that has a shape.
    fn read(&mut self, info: SampleInfo, data: &[i16], view: View, columns: usize) {
        let from = (info.start, view.from, view.len, columns);
        if self.from == from {
            return;
        }
        self.from = from;
        self.peaks = [0; COLUMNS];
        let channels = usize::from(info.channels.max(1));
        let held = if info.head > 0 {
            info.head.min(info.frames)
        } else {
            info.frames
        };
        let first = view.from as usize * channels;
        // Times the columns, a few minutes are more than 32 bits hold.
        let shown = u64::from(view.len) * channels as u64;
        let start = info.start as usize;
        let Some(values) = data.get(start..start + held as usize * channels) else {
            return;
        };
        for (column, peak) in self.peaks.iter_mut().take(columns).enumerate() {
            // In whole moments, as a view may be only a few of them for each column.
            let edge = |column: usize| first + (shown * column as u64 / columns as u64) as usize;
            let (low, high) = (edge(column), edge(column + 1).min(values.len()));
            let Some(part) = values.get(low..high) else {
                break;
            };
            // Not a multiple of the channels, so that both are looked at.
            let step = (part.len() / LOOKS) | 1;
            let loudest = part.iter().step_by(step).map(|value| value.unsigned_abs());
            *peak = (loudest.max().unwrap_or(0) >> 7).min(255) as u8;
        }
    }

    pub(super) fn draw(
        &mut self,
        canvas: &mut Canvas,
        wave: Wave,
        (info, data): (SampleInfo, &[i16]),
        view: View,
        color: u16,
    ) {
        let columns = (wave.span as usize / 4).min(COLUMNS);
        self.read(info, data, view, columns);
        for (column, peak) in self.peaks.iter().take(columns).enumerate() {
            let high = (i32::from(*peak) * wave.half / 256).max(1);
            let x = wave.x + column as i32 * 4;
            canvas.fill(Rect::new(x, wave.middle - high, 2, 2 * high), color);
        }
    }
}
