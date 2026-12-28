//! Undo and redo (#61). A second copy of the project is kept, and after each gesture the
//! bytes that differ from it become a step: where they are, what they were and what they are
//! now. So no edit has to say what it does. The mixer is left out: levels, pans, mutes and
//! sends.

use core::mem::{offset_of, size_of};
use core::ops::Range;

use crate::project::*;

/// Steps that are kept, if their bytes fit.
const STEPS: usize = 256;
/// Bytes of the log that say where each step ends.
pub const ENDS: usize = 4 * STEPS;
/// The project is compared in pieces of this many bytes.
const CHUNK: usize = 1024;
/// Pieces looked at in one turn.
const EACH_TURN: usize = 4;
const CHUNKS: usize = size_of::<Project>().div_ceil(CHUNK);
/// Changed bytes this close together are recorded as one run.
const GAP: usize = 8;
/// A run starts with where it is and how long it is.
const HEADER: usize = 8;

/// What an undo or redo changed, besides notes and settings.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Changed {
    /// The list of samples, so what is loaded may not match it.
    pub samples: bool,
    /// The sounds of a track, so what is sounding may not match them.
    pub sounds: bool,
}

/// The project as bytes.
pub fn bytes(project: &Project) -> &[u8] {
    // Safe: plain numbers, `repr(C)` all the way down, and the memory was zeroed before it
    // was filled, so the padding holds something too.
    unsafe { core::slice::from_raw_parts((project as *const Project).cast(), size_of::<Project>()) }
}

fn bytes_mut(project: &mut Project) -> &mut [u8] {
    // Safe: as above. Only bytes that the project held before are written into it.
    unsafe {
        core::slice::from_raw_parts_mut((project as *mut Project).cast(), size_of::<Project>())
    }
}

/// Where each track's volume, pan and mute are, and the sends.
fn mixer(number: usize) -> Range<usize> {
    if number < TRACKS {
        let track = offset_of!(Project, tracks) + number * size_of::<Track>();
        track + offset_of!(Track, volume)..track + offset_of!(Track, voicing)
    } else {
        let sends = offset_of!(Project, sends);
        sends..sends + size_of::<Sends>()
    }
}

fn in_mixer(at: usize) -> bool {
    (0..=TRACKS).any(|number| mixer(number).contains(&at))
}

/// Where the effects of all tracks and the master are.
pub fn effects() -> Range<usize> {
    let at = offset_of!(Project, inserts);
    at..at + size_of::<[[Insert; 2]; TRACKS + 1]>()
}

/// Where a pattern of a track is.
pub fn pattern(track: usize, number: usize) -> Range<usize> {
    let track = offset_of!(Project, tracks) + track * size_of::<Track>();
    let at = track + offset_of!(Track, patterns) + number * size_of::<Pattern>();
    at..at + size_of::<Pattern>()
}

pub struct History {
    /// The project as of the last step.
    shadow: &'static mut [u8],
    /// Where each step ends in the log. Not in this struct, which is moved about on the
    /// stack.
    ends: &'static mut [u8],
    /// The runs of all steps, one step after the other.
    log: &'static mut [u8],
    steps: usize,
    /// Steps that are in the project: those after them were undone.
    done: usize,
    /// Where the looking is, and which pieces were found to differ.
    at: usize,
    differs: [u32; CHUNKS.div_ceil(32)],
    seen: u32,
}

impl History {
    /// `shadow` has to be as long as the project is, or longer, and `log` longer than
    /// [`ENDS`].
    pub fn new(shadow: &'static mut [u8], log: &'static mut [u8], project: &Project) -> Self {
        let (ends, log) = log.split_at_mut(ENDS);
        let mut new = Self {
            shadow,
            log,
            ends,
            steps: 0,
            done: 0,
            at: 0,
            differs: [0; CHUNKS.div_ceil(32)],
            seen: 0,
        };
        new.reset(project);
        new
    }

    /// Another project: nothing to undo.
    pub fn reset(&mut self, project: &Project) {
        self.shadow[..size_of::<Project>()].copy_from_slice(bytes(project));
        (self.steps, self.done) = (0, 0);
        self.restart();
    }

    fn restart(&mut self) {
        self.at = 0;
        self.differs = [0; CHUNKS.div_ceil(32)];
    }

    /// Call often. `busy` is while a gesture goes on, and `events` counts the hands' doings:
    /// when one comes, the looking starts over, so that a step never holds half an edit.
    pub fn turn(&mut self, project: &Project, busy: bool, events: u32) {
        if events != self.seen || busy {
            self.seen = events;
            self.restart();
            return;
        }
        for _ in 0..EACH_TURN {
            self.compare(project, self.at);
            self.at += 1;
            if self.at == CHUNKS {
                self.commit(project);
                return;
            }
        }
    }

    fn compare(&mut self, project: &Project, chunk: usize) {
        let range = chunk * CHUNK..((chunk + 1) * CHUNK).min(size_of::<Project>());
        if bytes(project)[range.clone()] != self.shadow[range] {
            self.differs[chunk / 32] |= 1 << (chunk % 32);
        }
    }

    /// Make a step of everything that differs, now.
    pub fn capture(&mut self, project: &Project) {
        self.restart();
        for chunk in 0..CHUNKS {
            self.compare(project, chunk);
        }
        self.commit(project);
    }

    /// Make one step of what differs in these places only, which is quick.
    pub fn capture_in(&mut self, project: &Project, places: impl Iterator<Item = Range<usize>>) {
        let mut step = self.start_step();
        for place in places {
            self.record(&mut step, bytes(project), place);
        }
        self.end_step(step);
        self.restart();
    }

    /// Take these places into the copy without a step: what changed there wasn't an edit.
    pub fn absorb(&mut self, project: &Project, place: Range<usize>) {
        self.shadow[place.clone()].copy_from_slice(&bytes(project)[place]);
    }

    fn commit(&mut self, project: &Project) {
        let mut step = self.start_step();
        for chunk in 0..CHUNKS {
            if self.differs[chunk / 32] >> (chunk % 32) & 1 != 0 {
                let range = chunk * CHUNK..((chunk + 1) * CHUNK).min(size_of::<Project>());
                self.record(&mut step, bytes(project), range);
            }
        }
        self.end_step(step);
        self.restart();
    }

    fn end(&self, step: usize) -> usize {
        let at = 4 * step;
        u32::from_le_bytes([0, 1, 2, 3].map(|n| self.ends[at + n])) as usize
    }

    fn set_end(&mut self, step: usize, end: usize) {
        self.ends[4 * step..4 * step + 4].copy_from_slice(&(end as u32).to_le_bytes());
    }

    fn start(&self, step: usize) -> usize {
        step.checked_sub(1).map_or(0, |n| self.end(n))
    }

    fn start_step(&self) -> Step {
        let at = self.start(self.done);
        Step {
            from: at,
            to: at,
            lost: false,
        }
    }

    /// Add the runs of this range to the step, and bring the copy up to date.
    fn record(&mut self, step: &mut Step, now: &[u8], range: Range<usize>) {
        let differs = |shadow: &[u8], at: usize| now[at] != shadow[at] && !in_mixer(at);
        let mut at = range.start;
        while at < range.end {
            if !differs(self.shadow, at) {
                at += 1;
                continue;
            }
            // The run ends where nothing differs for a while, or the mixer begins.
            let mut end = at + 1;
            let mut ahead = end;
            while ahead < range.end && ahead < end + GAP && !in_mixer(ahead) {
                if differs(self.shadow, ahead) {
                    end = ahead + 1;
                }
                ahead += 1;
            }
            self.add_run(step, at..end, now);
            self.shadow[at..end].copy_from_slice(&now[at..end]);
            at = end;
        }
    }

    fn add_run(&mut self, step: &mut Step, range: Range<usize>, now: &[u8]) {
        if step.lost {
            return;
        }
        let len = range.len();
        let size = HEADER + 2 * len;
        // Room is made by forgetting the oldest steps. The first change after an undo also
        // forgets what could have been redone.
        self.steps = self.done;
        while step.to + size > self.log.len() {
            if self.done == 0 {
                step.lost = true;
                return;
            }
            self.forget_oldest(step);
        }
        let log = &mut self.log[step.to..step.to + size];
        log[..4].copy_from_slice(&(range.start as u32).to_le_bytes());
        log[4..HEADER].copy_from_slice(&(len as u32).to_le_bytes());
        log[HEADER..HEADER + len].copy_from_slice(&self.shadow[range.clone()]);
        log[HEADER + len..].copy_from_slice(&now[range]);
        step.to += size;
    }

    fn forget_oldest(&mut self, step: &mut Step) {
        let gone = self.end(0);
        self.log.copy_within(gone..step.to, 0);
        for n in 1..self.done {
            self.set_end(n - 1, self.end(n) - gone);
        }
        self.done -= 1;
        self.steps = self.done;
        (step.from, step.to) = (step.from - gone, step.to - gone);
    }

    fn end_step(&mut self, mut step: Step) {
        if step.lost {
            // Too big to undo, and what was before it no longer applies.
            (self.steps, self.done) = (0, 0);
            return;
        }
        if step.to == step.from {
            return;
        }
        if self.done == STEPS {
            self.forget_oldest(&mut step);
        }
        self.set_end(self.done, step.to);
        self.done += 1;
        self.steps = self.done;
    }

    /// Take the last step back. None if there is none.
    pub fn undo(&mut self, project: &mut Project) -> Option<Changed> {
        self.capture(project);
        self.done = self.done.checked_sub(1)?;
        Some(self.apply(project, self.done, false))
    }

    /// Bring back what was undone last. None if there is nothing, as after another edit.
    pub fn redo(&mut self, project: &mut Project) -> Option<Changed> {
        self.capture(project);
        if self.done == self.steps {
            return None;
        }
        self.done += 1;
        Some(self.apply(project, self.done - 1, true))
    }

    fn apply(&mut self, project: &mut Project, step: usize, again: bool) -> Changed {
        let mut changed = Changed::default();
        let samples = offset_of!(Project, sample_count);
        let tracks = offset_of!(Project, tracks);
        let mut at = self.start(step);
        while at < self.end(step) {
            let number = |from: usize| {
                let word = [0, 1, 2, 3].map(|n| self.log[from + n]);
                u32::from_le_bytes(word) as usize
            };
            let (to, len) = (number(at), number(at + 4));
            let from = at + HEADER + if again { len } else { 0 };
            let run = to..to + len;
            bytes_mut(project)[run.clone()].copy_from_slice(&self.log[from..from + len]);
            self.shadow[run.clone()].copy_from_slice(&self.log[from..from + len]);
            at += HEADER + 2 * len;

            let list = offset_of!(Project, samples)..offset_of!(Project, tracks);
            changed.samples |= overlaps(&run, &list) || run.contains(&samples);
            let sounds = |track: usize| {
                let from = tracks + track * size_of::<Track>();
                from..from + offset_of!(Track, patterns)
            };
            changed.sounds |= (0..TRACKS).any(|track| overlaps(&run, &sounds(track)));
        }
        self.restart();
        changed
    }
}

struct Step {
    from: usize,
    to: usize,
    /// It didn't fit.
    lost: bool,
}

fn overlaps(one: &Range<usize>, other: &Range<usize>) -> bool {
    one.start < other.end && other.start < one.end
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
