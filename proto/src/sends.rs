//! The shared reverb and delay: what the tracks send there, and what comes back.

use crate::beeps::RATE;
use crate::effects::{self, part};
use crate::project::{Insert, Project, TRACKS};
use crate::reverb;

/// The tone of the send's delay, which has no knob of its own.
const DELAY_TONE: u8 = 70;
/// With nothing sent, and this long as quiet as this, the two go to sleep.
const QUIET_FOR: u32 = 3 * RATE;
const QUIET: f32 = 0.000_1;

/// The two sends of a piece of sound of `N` moments.
#[derive(Debug, Clone, Copy)]
pub struct Returns<const N: usize> {
    reverb_in: [[f32; 2]; N],
    delay_in: [[f32; 2]; N],
    reverb: reverb::State,
    delay: effects::State,
    /// Something was sent, and may still ring.
    awake: bool,
    quiet: u32,
}

impl<const N: usize> Returns<N> {
    pub const NONE: Self = Self {
        reverb_in: [[0.0; 2]; N],
        delay_in: [[0.0; 2]; N],
        reverb: reverb::State::NONE,
        delay: effects::State::NONE,
        awake: false,
        quiet: 0,
    };

    /// Does this track send anything?
    pub fn sends(project: &Project, track: usize) -> bool {
        (project.sends.reverb[track], project.sends.delay[track]) != (0, 0)
    }

    /// Take a track's share of its sound.
    pub fn take(&mut self, project: &Project, track: usize, sound: &[[f32; 2]; N]) {
        if track >= TRACKS || !Self::sends(project, track) {
            return;
        }
        self.awake = true;
        let shares = [project.sends.reverb[track], project.sends.delay[track]].map(part);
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
        self.awake = true;
        for (delay, moment) in self.delay_in.iter_mut().zip(sound) {
            delay[0] += moment[0] * share;
            delay[1] += moment[1] * share;
        }
    }

    /// Add what comes back to `block`, and forget what was taken for this piece. Returns the
    /// loudest moment of what came back from the reverb and from the delay.
    pub fn give(
        &mut self,
        project: &Project,
        block: &mut [[f32; 2]; N],
        line: Option<&mut [i16]>,
        room: Option<&mut [f32]>,
    ) -> [f32; 2] {
        if !self.awake {
            return [0.0; 2];
        }
        let [level, size, tone, echo, time, feedback] = project.sends.returns;
        let mut heard = [0.0f32; 2];
        if let Some(room) = room {
            self.reverb.run(size, tone, &mut self.reverb_in, room);
            let level = part(level);
            for (out, back) in block.iter_mut().zip(&self.reverb_in) {
                heard[0] = heard[0].max(back[0].abs()).max(back[1].abs());
                out[0] += back[0] * level;
                out[1] += back[1] * level;
            }
        }
        if let Some(line) = line {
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
                heard[1] = heard[1].max(back[0].abs()).max(back[1].abs());
                out[0] += back[0];
                out[1] += back[1];
            }
        }
        let sending = (0..TRACKS).any(|track| Self::sends(project, track));
        self.quiet = if sending || heard[0].max(heard[1]) > QUIET {
            0
        } else {
            self.quiet + N as u32
        };
        if self.quiet > QUIET_FOR {
            *self = Self::NONE;
        }
        self.reverb_in = [[0.0; 2]; N];
        self.delay_in = [[0.0; 2]; N];
        [heard[0] * part(level), heard[1]]
    }
}
