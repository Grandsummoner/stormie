//! Recording what the bento plays (#69): the whole mix, or one track with its inserts, from
//! the start of a bar, into memory. The program around the engine saves it as a WAV file.

use crate::beeps::RATE;
use crate::project::{BAR, TRACKS};

/// The whole mix. A track is its number plus one.
pub const MIX: u8 = 0;
/// How long a take can be, in bars. 0 is until the sequencer stops.
pub const LENGTHS: [u8; 4] = [1, 2, 4, 0];
/// The longest take that fits: 30 seconds, which is 4 bars at 32 beats a minute.
pub const MOST_FRAMES: usize = 30 * RATE as usize;
/// The bytes of a WAV file before its sound.
pub const HEADER: usize = 44;
/// The folder of the takes on the card, as the user named it.
pub const FOLDER: &str = "/record";

/// The number in the name of a take, like "Take 3.wav".
pub fn number_of(name: &str) -> Option<u32> {
    let (start, rest) = name.split_at_checked(5)?;
    let (number, ending) = rest.split_once('.')?;
    let ours = start.eq_ignore_ascii_case("take ") && ending.eq_ignore_ascii_case("wav");
    ours.then(|| number.parse().ok()).flatten()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Off,
    /// Waiting for the next bar.
    Armed,
    Recording,
    /// There is a take to save.
    Done,
}

#[cfg_attr(test, derive(Debug))]
pub struct Take {
    state: State,
    source: u8,
    bars: u8,
    /// Ticks still to record, the last one among them.
    left: u32,
    /// The moments of the block being made that belong to the take.
    begin: usize,
    until: usize,
    frames: usize,
    memory: Option<&'static mut [i16]>,
}

impl Take {
    pub const NONE: Self = Self {
        state: State::Off,
        source: MIX,
        bars: 1,
        left: 0,
        begin: 0,
        until: usize::MAX,
        frames: 0,
        memory: None,
    };

    /// The memory for takes, two values for each moment.
    pub fn set_memory(&mut self, memory: &'static mut [i16]) {
        self.memory = Some(memory);
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Record at the next bar. A take that wasn't saved yet is lost.
    pub fn arm(&mut self, source: u8, bars: u8) {
        if self.memory.is_some() {
            (self.state, self.frames) = (State::Armed, 0);
            (self.source, self.bars) = (source.min(TRACKS as u8), bars);
        }
    }

    /// The track that is wanted by itself, while one is.
    pub fn track(&self) -> Option<usize> {
        let waits = matches!(self.state, State::Armed | State::Recording);
        usize::from(self.source).checked_sub(1).filter(|_| waits)
    }

    /// The sequencer runs tick `tick` at moment `at` of the block.
    pub fn tick(&mut self, tick: u32, at: usize) {
        match self.state {
            State::Armed if tick.is_multiple_of(BAR) => {
                self.state = State::Recording;
                (self.begin, self.until) = (at, usize::MAX);
                self.left = match self.bars {
                    0 => u32::MAX,
                    bars => u32::from(bars) * BAR - 1,
                };
            }
            State::Recording if self.left == 0 => self.until = self.until.min(at),
            State::Recording => self.left -= 1,
            _ => {}
        }
    }

    /// The sequencer stopped.
    pub fn stop(&mut self) {
        self.state = match self.state {
            State::Recording if self.frames > 0 => State::Done,
            State::Done => State::Done,
            _ => State::Off,
        };
    }

    /// Keep what belongs to the take of a block of `length` moments.
    pub fn block(&mut self, length: usize, moment: impl Fn(usize) -> [f32; 2]) {
        if self.state != State::Recording {
            return;
        }
        let Some(memory) = self.memory.as_deref_mut() else {
            return;
        };
        for at in self.begin..self.until.min(length) {
            let Some(place) = memory.get_mut(2 * self.frames..2 * self.frames + 2) else {
                self.state = State::Done;
                return;
            };
            for (place, value) in place.iter_mut().zip(moment(at)) {
                *place = (value.clamp(-1.0, 1.0) * 32767.0) as i16;
            }
            self.frames += 1;
        }
        self.begin = 0;
        if self.until < length {
            self.state = State::Done;
        }
    }

    /// The moments of a finished take, which is then given up: it stays in the memory until
    /// the next one is armed.
    pub fn finished(&mut self) -> Option<usize> {
        (self.state == State::Done).then(|| {
            self.state = State::Off;
            self.frames
        })
    }
}

/// What goes before `frames` moments of 16 bit stereo to make them a WAV file.
pub fn wav_header(frames: usize) -> [u8; HEADER] {
    let data = (frames * 4) as u32;
    let mut header = [0; HEADER];
    let fields: [&[u8]; 13] = [
        b"RIFF",
        &(data + HEADER as u32 - 8).to_le_bytes(),
        b"WAVE",
        b"fmt ",
        &16u32.to_le_bytes(),
        &1u16.to_le_bytes(),
        &2u16.to_le_bytes(),
        &RATE.to_le_bytes(),
        &(RATE * 4).to_le_bytes(),
        &4u16.to_le_bytes(),
        &16u16.to_le_bytes(),
        b"data",
        &data.to_le_bytes(),
    ];
    for (place, value) in header.iter_mut().zip(fields.into_iter().flatten()) {
        *place = *value;
    }
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_takes_have_a_number() {
        assert_eq!(number_of("Take 12.wav"), Some(12));
        assert_eq!(number_of("take 3.WAV"), Some(3));
        for other in ["Take.wav", "Take 1.txt", "Kick.wav", "Tak", "Take x.wav"] {
            assert_eq!(number_of(other), None, "{other}");
        }
    }

    #[test]
    fn the_header_is_one_that_we_read() {
        let mut file = wav_header(3).to_vec();
        file.resize(HEADER + 12, 0);
        assert!(crate::wav::parse(&file).is_ok());
    }
}
