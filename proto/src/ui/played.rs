//! What was played on the pads while the sequencer ran, also without Rec (#89), so that it
//! can be kept as a pattern afterwards. Only the notes: when, how long, which and how hard.

use crate::engine::{swing_back, Engine};
use crate::modulation::{LANES, POINTS};
use crate::project::{Note, Pattern, BAR, PATTERNS, STEP, TRACKS};
use crate::when::FORWARDS;

/// Notes that are remembered, the newest ones.
const KEPT: usize = 256;
/// The bars that can be kept, in the order of the question's buttons.
pub const BARS: [u32; 3] = [1, 2, 4];

#[derive(Debug, Clone, Copy)]
struct Hit {
    /// The tick at which it went down, and for how many. 0 while it is held.
    at: u32,
    long: u32,
    track: u8,
    key: u8,
    velocity: u8,
}

const NO_HIT: Hit = Hit {
    at: 0,
    long: 0,
    track: 0,
    key: 0,
    velocity: 0,
};

#[derive(Debug)]
pub struct Played {
    hits: [Hit; KEPT],
    /// Where the next one goes, and how many there are.
    next: usize,
    count: usize,
}

/// The tick that was played last.
pub fn now(engine: &Engine) -> u32 {
    engine.ticks().saturating_sub(1)
}

impl Played {
    pub const NONE: Self = Self {
        hits: [NO_HIT; KEPT],
        next: 0,
        count: 0,
    };

    pub fn clear(&mut self) {
        (self.next, self.count) = (0, 0);
    }

    fn newest_first(&self) -> impl Iterator<Item = &Hit> {
        (1..=self.count).map(|back| &self.hits[(self.next + KEPT - back) % KEPT])
    }

    /// A pad went down at tick `at`. Returns the place to give back when it is let go.
    pub fn down(&mut self, at: u32, track: usize, key: u8, velocity: u8) -> u16 {
        // The song went back: what was played before is of another time.
        if self.newest_first().next().is_some_and(|hit| hit.at > at) {
            self.clear();
        }
        let place = self.next;
        self.hits[place] = Hit {
            at,
            long: 0,
            track: track as u8,
            key,
            velocity,
        };
        self.next = (place + 1) % KEPT;
        self.count = (self.count + 1).min(KEPT);
        place as u16
    }

    pub fn up(&mut self, place: u16, at: u32, key: u8) {
        let hit = &mut self.hits[usize::from(place) % KEPT];
        if hit.key == key && hit.long == 0 {
            hit.long = at.saturating_sub(hit.at).max(1);
        }
    }

    /// The hits of the last `bars` bars before tick `now`.
    fn window(&self, now: u32, bars: u32) -> impl Iterator<Item = &Hit> {
        let from = (now + 1).saturating_sub(bars * BAR);
        self.newest_first()
            .filter(move |hit| hit.at >= from && hit.at <= now)
    }

    /// The track to keep: `chosen` if it was played in that time, or else the one played last.
    pub fn track(&self, now: u32, bars: u32, chosen: usize) -> Option<usize> {
        let of_chosen = |hit: &Hit| usize::from(hit.track) == chosen;
        if self.window(now, bars).any(of_chosen) {
            return Some(chosen);
        }
        let last = self.window(now, bars).next()?;
        Some(usize::from(last.track) % TRACKS)
    }

    /// Write what `track` played into `pattern`, which becomes `bars` long. Each note keeps
    /// its place in the bars as the transport counts them. On the grid, or as played.
    pub fn keep(
        &self,
        (now, bars, track): (u32, u32, usize),
        on_grid: bool,
        swing: u8,
        pattern: &mut Pattern,
    ) {
        let length = bars * BAR;
        (pattern.steps, pattern.count) = ((length / STEP) as u16, 0);
        // It plays as it was heard.
        pattern.direction = FORWARDS;
        pattern.lanes = [[0; POINTS]; LANES];
        let played = self
            .window(now, bars)
            .filter(|hit| usize::from(hit.track) == track);
        // Newest first, so of two on one step the later one stays.
        for hit in played {
            let held = if hit.long == 0 {
                now.saturating_sub(hit.at).max(1)
            } else {
                hit.long
            };
            let (start, held, near) = if on_grid {
                let start = (hit.at + STEP / 2) / STEP * STEP;
                (start, ((held + STEP / 2) / STEP).max(1) * STEP, 1)
            } else {
                (swing_back(swing, hit.at), held, STEP / 2)
            };
            let start = (start % length) as u16;
            let there = |note: &Note| {
                let apart = u32::from(note.start.abs_diff(start));
                note.key == hit.key && apart.min(length - apart) < near
            };
            if !pattern.notes().iter().any(there) {
                pattern.add(Note {
                    start,
                    length: held.min(length) as u16,
                    key: hit.key,
                    velocity: hit.velocity,
                    chance: 100,
                    extra: 0,
                });
            }
        }
    }
}

/// The first empty pattern after `from`, going round.
pub fn empty_after(patterns: &[Pattern; PATTERNS], from: usize) -> Option<usize> {
    (1..=PATTERNS)
        .map(|on| (from + on) % PATTERNS)
        .find(|number| patterns[*number].count == 0)
}
