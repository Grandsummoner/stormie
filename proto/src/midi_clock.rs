//! MIDI clock (#73): 24 to a beat, four of our ticks each. Following the one that comes in,
//! or sending our own.

use crate::project::BEAT;

const PER_BEAT: u32 = 24;
const TICKS: u32 = BEAT / PER_BEAT;
/// The clocks that the tempo is measured over, four beats, and the fewest.
const WINDOW: usize = 96;
const FEWEST: usize = 24;
/// After a break this long the clock starts over.
const LOST_MS: u32 = 500;
/// The most that the sequencer is sped up or slowed to get back in step, in tenths of a
/// beat a minute.
const MOST_NUDGE: i32 = 50;

/// Listens to a clock.
#[derive(Debug, Clone, Copy)]
pub struct Follower {
    /// When the last clocks came.
    times: [u32; WINDOW + 1],
    count: usize,
}

impl Follower {
    pub const NEW: Self = Self {
        times: [0; WINDOW + 1],
        count: 0,
    };

    /// Is one coming in?
    pub fn follows(&self, now: u32) -> bool {
        self.count > 0 && now.wrapping_sub(self.time(0)) < LOST_MS
    }

    /// The time of the clock this many before the last.
    fn time(&self, back: usize) -> u32 {
        self.times[(self.count - 1 - back) % self.times.len()]
    }

    /// A clock came. The tempo in tenths, once enough of them did.
    pub fn clock(&mut self, now: u32) -> Option<u16> {
        if !self.follows(now) {
            self.count = 0;
        }
        self.times[self.count % self.times.len()] = now;
        self.count += 1;
        let over = (self.count - 1).min(WINDOW);
        if over < FEWEST {
            return None;
        }
        let ms = now.wrapping_sub(self.time(over)).max(1);
        // 24 clocks a beat: 25,000 tenths of a beat a minute for each clock a millisecond.
        let tempo = (over as u32 * 25_000 + ms / 2) / ms;
        // What comes in isn't even, so a whole number that is close is what was meant.
        let whole = (tempo + 5) / 10 * 10;
        let tempo = if tempo.abs_diff(whole) <= 3 {
            whole
        } else {
            tempo
        };
        Some(tempo.min(u16::MAX.into()) as u16)
    }
}

/// What to add to the tempo so that a sequencer at `ticks` gets to where the clock is,
/// `clocks` after the one that it started with.
pub fn nudge(clocks: u32, ticks: u32) -> i32 {
    let ahead = i64::from(clocks) * i64::from(TICKS) - i64::from(ticks);
    ahead
        .saturating_mul(5)
        .clamp((-MOST_NUDGE).into(), MOST_NUDGE.into()) as i32
}

/// Sends a clock.
#[derive(Debug, Clone, Copy)]
pub struct Sender {
    playing: bool,
    at: u32,
    /// Towards the next clock: milliseconds times tenths of a beat a minute times 24.
    part: u32,
}

/// A clock is due when [`Sender::part`] reaches this: a minute in milliseconds, in tenths.
const ONE: u32 = 600_000;
const CLOCK: u8 = 0xF8;
const START: u8 = 0xFA;
const STOP: u8 = 0xFC;

impl Sender {
    pub const NEW: Self = Self {
        playing: false,
        at: 0,
        part: 0,
    };

    /// Call often: what is due, one byte each.
    pub fn step(&mut self, now: u32, playing: bool, tempo: u16, send: &mut impl FnMut(u8)) {
        let past = now.wrapping_sub(self.at);
        self.at = now;
        if playing != self.playing {
            (self.playing, self.part) = (playing, 0);
            if playing {
                send(START);
                send(CLOCK);
            } else {
                send(STOP);
            }
            return;
        }
        if !playing {
            return;
        }
        // After a long stop of the program only a few are caught up with.
        self.part += past.min(100) * u32::from(tempo) * PER_BEAT;
        while self.part >= ONE {
            self.part -= ONE;
            send(CLOCK);
        }
    }

    /// Stop without saying so, as another clock has taken over.
    pub fn forget(&mut self) {
        self.playing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steady_clock_gives_its_tempo() {
        // 125 beats a minute: a clock every 20 ms.
        let mut follower = Follower::NEW;
        let mut tempo = None;
        for n in 0..200 {
            tempo = follower.clock(n * 20);
            assert_eq!(tempo.is_some(), n >= 24, "{n}");
        }
        assert_eq!(tempo, Some(1250));
        assert!(follower.follows(199 * 20 + 499) && !follower.follows(199 * 20 + 500));
        // After a break it measures anew.
        assert_eq!(follower.clock(60_000), None);
    }

    #[test]
    fn an_uneven_clock_still_gives_a_whole_number() {
        let mut follower = Follower::NEW;
        let mut tempo = None;
        for n in 0..300_u32 {
            // 120 beats a minute, each arriving up to 3 ms late.
            tempo = follower.clock(n * 125 / 6 + n * 7 % 4);
        }
        assert_eq!(tempo, Some(1200));
    }

    #[test]
    fn what_is_sent_keeps_its_tempo() {
        let mut sender = Sender::NEW;
        let mut sent = Vec::new();
        sender.step(5, false, 1200, &mut |byte| sent.push(byte));
        assert_eq!(sent, []);
        for now in 10..=60_010 {
            sender.step(now, true, 1234, &mut |byte| sent.push(byte));
        }
        assert_eq!(sent[..2], [START, CLOCK]);
        // A minute at 123.4: 2961.6 clocks after the first.
        assert_eq!(sent.len(), 2 + 2961);
        sent.clear();
        sender.step(60_020, false, 1234, &mut |byte| sent.push(byte));
        assert_eq!(sent, [STOP]);
    }

    #[test]
    fn the_nudge_pulls_towards_the_clock() {
        assert_eq!(nudge(24, 96), 0);
        assert_eq!(nudge(24, 94), 10);
        assert_eq!(nudge(24, 98), -10);
        assert_eq!(nudge(1000, 0), MOST_NUDGE);
    }
}
