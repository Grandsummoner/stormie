//! Playing samples that are too long to keep in memory. The start of each, the head, is
//! loaded. The rest is read from the card while it plays, into a ring for each voice.
//!
//! A voice counts the moments it has played. In a loop that count goes on rising, and
//! [`in_file`] says which moment of the file it is. Moment `m` of the count is at `m` modulo
//! the ring's size in the voice's ring, unless the file's moment is in the head.
//!
//! Nothing here touches the card: [`Feeder::want`] says what to read, and
//! [`Feeder::arrived`] takes what was read.

use crate::beeps::RATE;
use crate::engine::{Engine, VOICES};
use crate::exfat::{find_run, Run};
use crate::project::{Project, SAMPLES};
use crate::wav::{Sample, Wav};
use crate::{card::BLOCK, engine::Bank, sample};

/// Moments of a streamed sample that stay in memory: 0.68 s at 48 kHz.
pub const HEAD: u32 = 32_768;
/// Values in the ring of one voice.
pub const RING: usize = 1 << 16;
/// Pieces a streamed file may be in on the card. Files in more are loaded whole.
pub const RUNS: usize = 64;
/// Bytes that one read is after. It may start up to a block earlier.
pub const PIECE: u32 = (32 << 10) - BLOCK as u32;
/// Room that a request's bytes need. Two of them fit in the 64 KB that the card writes to.
pub const PIECE_MAX: usize = PIECE as usize + BLOCK;
/// Runs of blocks that one request may be spread over.
pub const PARTS: usize = 4;

/// The head's size, if this file is to be streamed. Files above 48 kHz have to be
/// converted as a whole, and short ones are not worth it.
pub fn head_of(wav: &Wav) -> Option<u32> {
    (wav.rate <= RATE && wav.frames > HEAD as usize * 3 / 2).then_some(HEAD)
}

/// Where a streamed sample is on the card.
#[derive(Debug, Clone, Copy)]
pub struct Stored {
    /// Bytes into the file at which the samples start.
    pub data: u32,
    pub format: Sample,
    pub pieces: u32,
    pub runs: [Run; RUNS],
}

impl Stored {
    pub const EMPTY: Self = Self {
        data: 0,
        format: Sample::Int16,
        pieces: 0,
        runs: [Run { block: 0, count: 0 }; RUNS],
    };
}

/// How far the ring of one voice has been filled.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    /// Which sound this is about: the voice's age. 0 is none.
    age: u32,
    /// The count of moments up to which the voice has what it needs.
    filled: u32,
    looping: bool,
    from: u32,
    to: u32,
}

impl Progress {
    const NONE: Self = Self {
        age: 0,
        filled: 0,
        looping: false,
        from: 0,
        to: 0,
    };
}

/// What the engine can see of the rings.
#[derive(Clone, Copy)]
pub struct Streamed<'a> {
    progress: &'a [Progress],
    rings: &'a [i16],
}

impl<'a> Streamed<'a> {
    /// Everything is loaded whole.
    pub const NONE: Self = Self {
        progress: &[],
        rings: &[],
    };

    /// The ring of a voice and how far it is filled. Empty if it isn't about this sound.
    pub fn ring(&self, voice: usize, age: u32) -> (&'a [i16], u32) {
        let filled = self
            .progress
            .get(voice)
            .filter(|progress| progress.age == age)
            .map(|progress| progress.filled);
        let ring = self.rings.get(voice * RING..(voice + 1) * RING);
        match (ring, filled) {
            (Some(ring), Some(filled)) => (ring, filled),
            _ => (&[], 0),
        }
    }
}

/// A voice that plays a streamed sample.
#[derive(Debug, Clone, Copy)]
pub struct Need {
    pub age: u32,
    /// Which [`Stored`] the sample is.
    pub stored: u16,
    pub channels: u8,
    pub frames: u32,
    pub head: u32,
    /// The moment it is at, counted.
    pub at: u32,
    /// Moments it goes on for each moment of sound, in 2^32nds.
    pub step: u64,
    pub looping: bool,
    pub from: u32,
    pub to: u32,
    /// Moments at the end of the loop that the ring gets blended with what leads up to it.
    pub fade: u32,
}

/// The file's moment for a counted one.
#[inline(always)]
pub fn in_file(count: u32, looping: bool, from: u32, to: u32) -> u32 {
    if looping && count >= to && to > from {
        from + (count - from) % (to - from)
    } else {
        count
    }
}

/// Values copied into a ring in one go. The big memory is slow: a whole piece at once
/// takes longer than the sound can wait.
pub const SLICE: usize = 2048;

/// Blocks to read for one voice. Their bytes go one after the other.
#[derive(Debug, Clone, Copy)]
pub struct Request {
    voice: usize,
    age: u32,
    /// Blocks of the card.
    pub parts: [Run; PARTS],
    pub count: usize,
    /// Bytes into what is read at which the first moment starts.
    offset: usize,
    frames: u32,
    format: Sample,
    channels: u8,
    stage: Stage,
}

impl Request {
    /// Which voice it is for. Nothing more is to be planned for that one until this has
    /// arrived.
    pub fn voice(&self) -> usize {
        self.voice
    }

    /// Nothing else may be planned until this has arrived: its other half comes first then.
    pub fn holds_back(&self) -> bool {
        matches!(self.stage, Stage::First)
    }
}

/// What the moments that are read are for.
#[derive(Debug, Clone, Copy)]
enum Stage {
    /// Into the ring, ready to play.
    Plain,
    /// Into the ring, to be blended by the next request before they count.
    First,
    /// Blended into what the request before put there. The first of them is moment `into`
    /// of a fade of `fade` moments.
    Second { into: u32, fade: u32 },
}

/// Values that are converted on the stack before they are blended into a ring.
const BLENDED: usize = 32;

pub struct Feeder {
    progress: [Progress; VOICES],
    /// The voice and how many moments of its ring, from `filled` on, still wait for what to
    /// blend them with. Read before anything else. One field for all, as the voices' are
    /// built on the stack, which is short.
    waiting: Option<(u8, u16)>,
}

impl Default for Feeder {
    fn default() -> Self {
        Self::new()
    }
}

impl Feeder {
    pub const fn new() -> Self {
        Self {
            progress: [Progress::NONE; VOICES],
            waiting: None,
        }
    }

    pub fn streamed<'a>(&'a self, rings: &'a [i16]) -> Streamed<'a> {
        Streamed {
            progress: &self.progress,
            rings,
        }
    }

    /// What to read next: for the voice that would run out first. None if every voice has
    /// enough. Read it and hand it to [`Feeder::arrived`].
    ///
    /// The next one may be asked for, and read, while this one is still being put into its
    /// ring: then `busy` is that voice, which is left out (#148). Not while
    /// [`Request::holds_back`].
    pub fn want(
        &mut self,
        engine: &Engine,
        project: &Project,
        bank: &Bank,
        stored: &[Stored; SAMPLES],
        busy: Option<usize>,
    ) -> Option<Request> {
        let waiting = self
            .waiting
            .filter(|(voice, _)| Some(usize::from(*voice)) != busy);
        if let Some((voice, _)) = waiting {
            let voice = usize::from(voice);
            let rest = engine.need(voice, project, bank).and_then(|need| {
                let file = stored.get(usize::from(need.stored))?;
                self.look(voice, &need, file)
            });
            if let Some((_, request)) = rest {
                return Some(request);
            }
            self.waiting = None;
        }
        let mut best: Option<(u64, Request)> = None;
        for voice in (0..VOICES).filter(|voice| Some(*voice) != busy) {
            let Some(need) = engine.need(voice, project, bank) else {
                continue;
            };
            let file = stored.get(usize::from(need.stored))?;
            if let Some((left, request)) = self.look(voice, &need, file) {
                if best.as_ref().is_none_or(|(least, _)| left < *least) {
                    best = Some((left, request));
                }
            }
        }
        best.map(|(_, request)| request)
    }

    /// How long this voice can go on with what it has, and what to read for it.
    fn look(&mut self, voice: usize, need: &Need, stored: &Stored) -> Option<(u64, Request)> {
        let progress = &mut self.progress[voice];
        let mine = |waiting: &(u8, u16)| usize::from(waiting.0) == voice;
        let mapping = (need.looping, need.from, need.to);
        if progress.age != need.age || (progress.looping, progress.from, progress.to) != mapping {
            self.waiting = self.waiting.filter(|waiting| !mine(waiting));
            *progress = Progress {
                age: need.age,
                filled: need.head,
                looping: need.looping,
                from: need.from,
                to: need.to,
            };
        }
        // A loop inside the head never needs the card.
        if need.looping && need.to <= need.head {
            return None;
        }
        // The voice still looks at the moment before the one it is at.
        let behind = need.at.saturating_sub(1);
        if progress.filled < behind {
            progress.filled = behind;
            self.waiting = self.waiting.filter(|waiting| !mine(waiting));
        }
        let channels = u32::from(need.channels);
        let limit = behind + RING as u32 / channels;
        // What is in the head counts as filled, but never further ahead than a ring.
        let mut file = in_file(progress.filled, need.looping, need.from, need.to);
        if file < need.head {
            let skip = (need.head - file).min(limit.saturating_sub(progress.filled));
            progress.filled += skip;
            file += skip;
            if file < need.head {
                return None;
            }
        }
        let end = if need.looping { need.to } else { need.frames };
        if file >= end {
            return None;
        }
        let size = stored.format.bytes() as u32 * channels;
        let room = limit.saturating_sub(progress.filled);
        let half = self.waiting.filter(mine).map_or(0, |waiting| waiting.1);
        let (file, frames, stage) = next_read(need, half.into(), file, room, PIECE / size)?;
        let byte = u64::from(stored.data) + u64::from(file) * u64::from(size);
        let first = (byte / BLOCK as u64) as u32;
        let offset = (byte % BLOCK as u64) as usize;
        let blocks = (offset as u32 + frames * size).div_ceil(BLOCK as u32);
        let runs = stored.runs.get(..stored.pieces as usize)?;
        let mut parts = [Run::default(); PARTS];
        let (mut count, mut got) = (0, 0);
        while got < blocks && count < PARTS {
            let Some(run) = find_run(runs, first + got) else {
                break;
            };
            parts[count] = Run {
                block: run.block,
                count: run.count.min(blocks - got),
            };
            got += parts[count].count;
            count += 1;
        }
        let frames = frames.min((got * BLOCK as u32).saturating_sub(offset as u32) / size);
        if frames == 0 {
            return None;
        }
        let left = (u64::from(progress.filled - behind) << 32) / need.step.max(1);
        let request = Request {
            voice,
            age: need.age,
            parts,
            count,
            offset,
            frames,
            format: stored.format,
            channels: need.channels,
            stage,
        };
        Some((left, request))
    }

    /// Put what was read for `request` into its ring, all of it. `bytes` are its parts, one
    /// after the other.
    pub fn arrived(&mut self, request: &Request, bytes: &[u8], rings: &mut [i16]) {
        let mut done = 0;
        while let Some(more) = self.arrived_slice(request, bytes, rings, done) {
            done = more;
        }
    }

    /// The same, but at most [`SLICE`] values of it, after the `done` moments that are in
    /// the ring already. Returns how many are in now, or None if that was the end.
    pub fn arrived_slice(
        &mut self,
        request: &Request,
        bytes: &[u8],
        rings: &mut [i16],
        done: usize,
    ) -> Option<usize> {
        let progress = &mut self.progress[request.voice];
        let ring = rings.get_mut(request.voice * RING..(request.voice + 1) * RING)?;
        if progress.age != request.age {
            return None;
        }
        let channels = usize::from(request.channels);
        let frames = request.frames as usize;
        let wav = Wav {
            rate: RATE,
            channels: u16::from(request.channels),
            sample: request.format,
            data: request.offset,
            frames,
        };
        let count = frames.saturating_sub(done).min(SLICE / channels);
        let size = RING / channels;
        // Moments of the first stage don't count yet, so they are put further on instead.
        let ahead = match request.stage {
            Stage::First => done,
            _ => 0,
        };
        let at = (progress.filled as usize + ahead) % size;
        match request.stage {
            Stage::Plain | Stage::First => {
                let first = count.min(size - at);
                sample::copy(
                    &wav,
                    bytes,
                    done,
                    &mut ring[at * channels..][..first * channels],
                );
                sample::copy(
                    &wav,
                    bytes,
                    done + first,
                    &mut ring[..(count - first) * channels],
                );
            }
            Stage::Second { into, fade } => {
                let share = |n: usize| (into as usize + done + n + 1) as f32 / fade as f32;
                blend(&wav, bytes, done..done + count, ring, at, share);
            }
        }
        match request.stage {
            Stage::Plain => progress.filled += count as u32,
            Stage::First => {
                if done + count >= frames {
                    // A piece has at most 16384 moments.
                    let voice = request.voice as u8;
                    self.waiting = Some((voice, request.frames as u16));
                }
            }
            Stage::Second { .. } => {
                progress.filled += count as u32;
                let left = self.waiting.map_or(0, |waiting| waiting.1);
                let left = left.saturating_sub(count as u16);
                self.waiting = (left > 0).then_some((request.voice as u8, left));
            }
        }
        (done + count < frames).then_some(done + count)
    }
}

/// What to read now for a voice whose ring goes on at the file's moment `file`, and has
/// room for `room` more: from which moment, how many and what for. `piece` is the most that
/// one read is after, and `half` says how many moments are waiting to be blended.
fn next_read(
    need: &Need,
    half: u32,
    file: u32,
    room: u32,
    piece: u32,
) -> Option<(u32, u32, Stage)> {
    let end = if need.looping { need.to } else { need.frames };
    if file >= end {
        return None;
    }
    let fade_from = match need.fade {
        0 => u32::MAX,
        fade => need.to - fade,
    };
    if half > 0 && file >= fade_from {
        // What leads up to the loop, for the moments that are waiting.
        let stage = Stage::Second {
            into: file - fade_from,
            fade: need.fade,
        };
        return Some((file - (need.to - need.from), half, stage));
    }
    // A read ends where the fade begins, so that all of it is for the same.
    let (end, stage) = if file < fade_from {
        (end.min(fade_from), Stage::Plain)
    } else {
        (end, Stage::First)
    };
    let wanted = (end - file).min(piece);
    // Small reads are slow for the card, so wait until there is room for a fair one.
    (room >= wanted.min(piece / 2)).then_some((file, wanted.min(room), stage))
}

/// Blend the moments `which` of what was read into those of the ring from moment `at` on.
/// `share` is how much of the read one a moment gets, counted from the first of them.
fn blend(
    wav: &Wav,
    bytes: &[u8],
    which: core::ops::Range<usize>,
    ring: &mut [i16],
    at: usize,
    share: impl Fn(usize) -> f32,
) {
    let channels = usize::from(wav.channels);
    let size = ring.len() / channels;
    let mut read = [0; BLENDED];
    for (n, moment) in which.clone().step_by(BLENDED / channels).enumerate() {
        let count = (which.end - moment).min(BLENDED / channels);
        sample::copy(wav, bytes, moment, &mut read[..count * channels]);
        for (offset, one) in read[..count * channels].chunks_exact(channels).enumerate() {
            let step = n * (BLENDED / channels) + offset;
            let to = &mut ring[(at + step) % size * channels..][..channels];
            let part = share(step);
            for (value, &other) in to.iter_mut().zip(one) {
                let mixed = f32::from(*value) + (f32::from(other) - f32::from(*value)) * part;
                *value = mixed as i16;
            }
        }
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
