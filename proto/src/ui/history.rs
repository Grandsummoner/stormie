//! What the screens tell the undo history (`crate::history`): when a gesture is going on,
//! when a scene changed the effects by itself, and where a recording pass ends.

use super::*;
use crate::history::{self, Changed, History};

/// How long after the last nudge a knob still counts as being turned.
const TURNING_MS: u32 = 700;

#[derive(Debug, Clone, Copy)]
pub(super) struct Hands {
    /// Counts the presses, hits, taps and nudges.
    events: u32,
    finger: bool,
    /// When a knob was last turned, if it still counts.
    turned_at: Option<u32>,
    /// A scene brought its effects back.
    brought: bool,
    /// Which time round the pattern is being recorded.
    pass: Option<u32>,
}

impl Hands {
    pub(super) const NONE: Self = Self {
        events: 0,
        finger: false,
        turned_at: None,
        brought: false,
        pass: None,
    };

    pub(super) fn touched(&mut self) {
        self.events = self.events.wrapping_add(1);
    }

    pub(super) fn finger(&mut self, down: bool) {
        self.finger = down;
        self.touched();
    }

    pub(super) fn turned(&mut self, now: u32) {
        self.turned_at = Some(now);
        self.touched();
    }

    pub(super) fn brought_back(&mut self) {
        self.brought = true;
    }
}

impl Ui {
    /// Call often, but not while a preset is on trial. Makes a step of each gesture, and of
    /// each time round a recording.
    pub fn follow_history(&mut self, history: &mut History, studio: &Studio) {
        let project = &*studio.project;
        if core::mem::take(&mut self.hands.brought) {
            history.absorb(project, history::effects());
        }
        let turning = |at| self.now.wrapping_sub(at) < TURNING_MS;
        self.hands.turned_at = self.hands.turned_at.filter(|at| turning(*at));
        let engine = &studio.engine;
        let recording = self.recording && engine.playing();
        // On the grid, a hit up to half a step before the end already lands on the first
        // step, so it belongs to the next time round.
        let early = match self.extras.timing() {
            Timing::Grid => STEP / 2,
            Timing::Played => 0,
        };
        let pass = recording.then(|| engine.round(project, self.track, early));
        // While recording plays, a step ends with each time round, and only the patterns
        // that play are looked at, which is quick.
        if self.hands.pass.is_some() && pass != self.hands.pass {
            let playing = |track| history::pattern(track, engine.pattern(track));
            history.capture_in(project, (0..TRACKS).map(playing));
        }
        self.hands.pass = pass;
        let busy = recording || self.hands.finger || self.hands.turned_at.is_some();
        history.turn(project, busy, self.hands.events);
    }

    /// Rec with Left or Right. Returns what changed besides notes and settings, so that the
    /// caller can see to the samples and the sounds.
    pub fn step_history(
        &mut self,
        history: &mut History,
        studio: &mut Studio,
        redo: bool,
    ) -> Changed {
        // What the knobs of this page read, to see which of them the step turns. A chosen
        // note is let go of first, as it may be gone afterwards.
        let note = self.note.take();
        let before = self.knob_values(studio);
        let changed = if redo {
            history.redo(studio.project)
        } else {
            history.undo(studio.project)
        };
        let message = match (changed, redo) {
            (Some(_), false) => "Undone",
            (Some(_), true) => "Redone",
            (None, false) => "Nothing to undo",
            (None, true) => "Nothing to redo",
        };
        self.say(message);
        self.note = note;
        if changed.is_some() {
            let after = self.knob_values(studio);
            if let Some(knob) = (0..before.len()).find(|&n| before[n] != after[n]) {
                self.show_turned(knob, studio.project);
            }
            // What was chosen may be elsewhere now, or gone.
            self.note = None;
            self.press = None;
            self.selection.clear();
            let last = usize::from(studio.project.scene_count).max(1) - 1;
            self.scene = self.scene.min(last);
        }
        changed.unwrap_or_default()
    }
}
