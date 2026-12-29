//! What is heard on the way into a scene (#52): in the last bars before it starts, a filter
//! sweep over the whole mix, a drum fill, or everything thrown into the delay, which rings on
//! into the new scene. The scene that comes in says which, and over how long.

use crate::effects;
use crate::project::{Insert, Project, BAR, DRUMS, PATTERNS, SCENES, TRACKS};

/// What [`crate::project::SceneMix::transition`] holds.
pub const NOTHING: u8 = 0;
pub const SWEEP: u8 = 1;
pub const FILL: u8 = 2;
pub const ECHO: u8 = 3;

/// Over how long it is heard, as [`crate::project::SceneMix::length`] counts.
pub const LENGTHS: [u32; 4] = [BAR / 2, BAR, 2 * BAR, 4 * BAR];
pub const LENGTH_NAMES: [&str; 4] = ["1/2 bar", "1 bar", "2 bars", "4 bars"];

/// How high the sweep's high pass gets, in percent of the filter's knob, and its resonance.
const SWEEP_TO: f32 = 68.0;
const SWEEP_RESONANCE: u8 = 30;
/// How much of each track goes into the delay at the end of the echo tail.
const THROWN: f32 = 0.9;

/// A change of scene that is near.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coming {
    /// The scene that comes in.
    pub scene: usize,
    /// The first tick of it.
    pub end: u32,
    /// The tick since when it has been known to come.
    pub known: u32,
}

/// What is heard at one tick of the way there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    Sweep(f32),
    /// The drum track, its pattern that is played in place of its own, and where in it.
    Fill {
        track: usize,
        pattern: usize,
        at: u32,
    },
    Echo(f32),
}

impl Coming {
    /// What is heard at this tick.
    pub fn way(&self, project: &Project, tick: u32) -> Option<Way> {
        let mix = project.mixes.get(self.scene.min(SCENES - 1))?;
        let long = LENGTHS[usize::from(mix.length).min(LENGTHS.len() - 1)];
        // With less time left than that, it takes what there is.
        let start = self.end.saturating_sub(long).max(self.known);
        if tick < start || tick >= self.end {
            return None;
        }
        let share = (tick - start + 1) as f32 / (self.end - start) as f32;
        match mix.transition {
            SWEEP => Some(Way::Sweep(share)),
            ECHO => Some(Way::Echo(share)),
            FILL => fill(project, usize::from(mix.fill), self.end - tick),
            _ => None,
        }
    }
}

/// The fill ends where the new scene begins: `left` ticks before the end of its pattern.
fn fill(project: &Project, pattern: usize, left: u32) -> Option<Way> {
    let pattern = pattern.min(PATTERNS - 1);
    // The first drum track that has something written there.
    let track = (0..TRACKS).find(|track| {
        let track = &project.tracks[*track];
        track.kind == DRUMS && track.patterns[pattern].count > 0
    })?;
    let long = project.tracks[track].patterns[pattern].ticks().max(1);
    let at = long - 1 - (left - 1) % long;
    Some(Way::Fill { track, pattern, at })
}

/// The high pass of the sweep, which takes the low end away more and more.
pub fn sweep(share: f32) -> Insert {
    let cutoff = (share.clamp(0.0, 1.0) * SWEEP_TO) as u8;
    Insert {
        kind: effects::FILTER,
        on: true,
        settings: [1, cutoff, SWEEP_RESONANCE, 100],
        ping_pong: false,
        key: 0,
    }
}

/// How much goes into the delay.
pub fn thrown(share: f32) -> f32 {
    share.clamp(0.0, 1.0) * THROWN
}
