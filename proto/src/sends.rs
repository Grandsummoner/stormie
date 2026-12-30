//! The shared reverb and delay: what the tracks send there, and what comes back.

use crate::beeps::RATE;
use crate::effects::{self, part};
use crate::project::{Insert, Project, TRACKS};
use crate::reverb;

/// The tone of the send's delay, which has no knob of its own.
const DELAY_TONE: u8 = 70;
/// With nothing sent, and this long as quiet as this, the reverb or the delay goes to sleep.
/// Each by itself, so that one that isn't used doesn't run for the other's sake (#152).
/// The inserts of a track go to sleep by the same measure (#151).
pub(crate) const QUIET_FOR: u32 = 3 * RATE;
pub(crate) const QUIET: f32 = 0.000_1;

/// The two sends of a piece of sound of `N` moments.
#[derive(Debug, Clone, Copy)]
pub struct Returns<const N: usize> {
    reverb_in: [[f32; 2]; N],
    delay_in: [[f32; 2]; N],
    reverb: reverb::State,
    delay: effects::State,
    reverb_runs: Runs,
    delay_runs: Runs,
}

/// Whether the reverb or the delay runs.
#[derive(Debug, Clone, Copy)]
struct Runs {
    /// Something was sent, and may still ring.
    awake: bool,
    quiet: u32,
}

impl Runs {
    const NOT: Self = Self {
        awake: false,
        quiet: 0,
    };

    fn fed(&mut self) {
        (self.awake, self.quiet) = (true, 0);
    }

    /// After a piece of `moments`, in which `heard` came back. False if it just went to sleep.
    fn goes_on(&mut self, sending: bool, heard: f32, moments: u32) -> bool {
        self.quiet = if sending || heard > QUIET {
            0
        } else {
            self.quiet + moments
        };
        if self.quiet > QUIET_FOR {
            *self = Self::NOT;
        }
        self.awake
    }
}

impl<const N: usize> Returns<N> {
    pub const NONE: Self = Self {
        reverb_in: [[0.0; 2]; N],
        delay_in: [[0.0; 2]; N],
        reverb: reverb::State::NONE,
        delay: effects::State::NONE,
        reverb_runs: Runs::NOT,
        delay_runs: Runs::NOT,
    };

    /// Does this track send anything?
    pub fn sends(project: &Project, track: usize) -> bool {
        (project.sends.reverb[track], project.sends.delay[track]) != (0, 0)
    }

    /// Take a track's share of its sound: these percents for the reverb and the delay.
    pub fn take(&mut self, track: usize, percents: [u8; 2], sound: &[[f32; 2]; N]) {
        if track >= TRACKS || percents == [0; 2] {
            return;
        }
        if percents[0] > 0 {
            self.reverb_runs.fed();
        }
        if percents[1] > 0 {
            self.delay_runs.fed();
        }
        let shares = percents.map(part);
        for ((reverb, delay), moment) in
            self.reverb_in.iter_mut().zip(&mut self.delay_in).zip(sound)
        {
            for side in 0..2 {
                reverb[side] += moment[side] * shares[0];
                delay[side] += moment[side] * shares[1];
            }
        }
    }

    /// Throw some of a track into the delay, whatever it sends there: a scene's echo tail
    /// (#52).
    pub fn throw(&mut self, share: f32, sound: &[[f32; 2]; N]) {
        self.delay_runs.fed();
        for (delay, moment) in self.delay_in.iter_mut().zip(sound) {
            delay[0] += moment[0] * share;
            delay[1] += moment[1] * share;
        }
    }

    /// Add what comes back to `block`, and forget what was taken for this piece. Returns the
    /// loudest moment of what came back from the reverb and from the delay, left and right.
    pub fn give(
        &mut self,
        project: &Project,
        block: &mut [[f32; 2]; N],
        line: Option<&mut [i16]>,
        room: Option<&mut [f32]>,
    ) -> [[f32; 2]; 2] {
        let [level, size, tone, echo, time, feedback] = project.sends.returns;
        let moments = N as u32;
        let mut heard = [[0.0f32; 2]; 2];
        if let Some(room) = room.filter(|_| self.reverb_runs.awake) {
            let sends = &project.sends;
            let cloud = sends.cloud.then_some(reverb::Cloud {
                shimmer: sends.shimmer,
                freeze: sends.freeze,
            });
            self.reverb
                .run([size, tone], cloud, &mut self.reverb_in, room);
            let level = part(level);
            for (out, back) in block.iter_mut().zip(&self.reverb_in) {
                heard[0] = [
                    heard[0][0].max(back[0].abs()),
                    heard[0][1].max(back[1].abs()),
                ];
                out[0] += back[0] * level;
                out[1] += back[1] * level;
            }
            let sending = project.sends.reverb != [0; TRACKS];
            if !self
                .reverb_runs
                .goes_on(sending, heard[0][0].max(heard[0][1]), moments)
            {
                self.reverb = reverb::State::NONE;
            }
            self.reverb_in = [[0.0; 2]; N];
        }
        if let Some(line) = line.filter(|_| self.delay_runs.awake) {
            let insert = Insert {
                kind: effects::DELAY,
                on: true,
                settings: [time, feedback, DELAY_TONE, echo],
                ping_pong: project.sends.ping_pong,
                key: 0,
            };
            self.delay
                .send_delay(insert, project.tempo, &mut self.delay_in, line);
            for (out, back) in block.iter_mut().zip(&self.delay_in) {
                heard[1] = [
                    heard[1][0].max(back[0].abs()),
                    heard[1][1].max(back[1].abs()),
                ];
                out[0] += back[0];
                out[1] += back[1];
            }
            let sending = project.sends.delay != [0; TRACKS];
            if !self
                .delay_runs
                .goes_on(sending, heard[1][0].max(heard[1][1]), moments)
            {
                self.delay = effects::State::NONE;
            }
            self.delay_in = [[0.0; 2]; N];
        }
        [heard[0].map(|side| side * part(level)), heard[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECE: usize = 32;

    #[test]
    fn only_what_is_sent_to_runs_and_its_tail_is_finished() {
        let mut project: std::boxed::Box<Project> =
            unsafe { std::boxed::Box::new_zeroed().assume_init() };
        project.clear();
        let mut line = std::vec![0i16; effects::MEMORY / effects::DELAY_LINES];
        let mut room = std::vec![0f32; reverb::MEMORY];
        let mut returns = Returns::<PIECE>::NONE;
        returns.take(0, [0, 50], &[[0.5; 2]; PIECE]);
        assert!(!returns.reverb_runs.awake && returns.delay_runs.awake);
        let mut blocks = 0;
        let mut loudest = 0.0f32;
        while returns.delay_runs.awake {
            let mut block = [[0.0; 2]; PIECE];
            let back = returns.give(&project, &mut block, Some(&mut line), Some(&mut room));
            assert!(!returns.reverb_runs.awake && back[0] == [0.0; 2]);
            loudest = loudest.max(back[1][0]).max(back[1][1]);
            blocks += 1;
            assert!(blocks < 60 * RATE / PIECE as u32, "never sleeps");
        }
        // It echoed, and stayed up a while after the last of it.
        assert!(loudest > 0.01 && blocks * PIECE as u32 > QUIET_FOR);
    }
}
