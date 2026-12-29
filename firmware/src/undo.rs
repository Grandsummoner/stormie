//! Undo and redo on the device (#61): the history's memory, and after a step the samples
//! that the project now wants, read from the card if they aren't loaded any more. A part of
//! groove.rs. `proto/src/history.rs` has the steps.

use core::fmt::Write;

use shokado_proto::history::History;

use super::*;

/// What was loaded before a step: the list of samples and where each one is.
struct Before {
    samples: [SamplePath; SAMPLES],
    bank: Bank,
}

const _: () = assert!(size_of::<Before>() <= project_file::TEXT_MAX);

/// The history of an empty project. Only for [`Session::start`].
pub(super) fn history(project: &Project) -> History {
    // Safe: the memory runs, only this uses these parts of it, and the caller drops the old
    // session first.
    let (shadow, log) = unsafe {
        (
            core::slice::from_raw_parts_mut(SHADOW as *mut u8, PROJECT_ROOM),
            core::slice::from_raw_parts_mut(UNDO_LOG as *mut u8, UNDO_LOG_BYTES),
        )
    };
    History::new(shadow, log, project)
}

impl Session {
    /// Call often.
    pub(super) fn follow_history(&mut self) {
        // While a preset is on trial the project isn't what it is.
        if self.trying.holds_a_track() {
            return;
        }
        let studio = Studio {
            engine: self.engine,
            project: self.project,
            bank: self.bank,
            data: self.pool,
        };
        self.screens.follow_history(&mut self.history, &studio);
    }

    /// Undo or redo. Not inlined, here and below: what it needs of the stack would then be
    /// taken by every other request too.
    #[inline(never)]
    pub(super) fn step_history(
        &mut self,
        time: &mut Millis,
        redo: bool,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        self.rest_screen();
        // Safe: only loading and saving use this part of the memory, one at a time, and
        // nothing is loaded from it below.
        let before = unsafe { &mut *(TEXT as *mut Before) };
        before.samples.copy_from_slice(&self.project.samples);
        before.bank.copy_from_slice(self.bank);
        let mut studio = Studio {
            engine: self.engine,
            project: self.project,
            bank: self.bank,
            data: self.pool,
        };
        let changed = self
            .screens
            .step_history(&mut self.history, &mut studio, redo);
        if changed.samples || changed.sounds {
            self.engine.cut();
        }
        if changed.samples {
            kit::rearrange(&before.samples, &before.bank, self.project, self.bank);
            self.state.used = kit::compact(self.bank, self.pool);
        }
        if changed.samples || changed.sounds {
            return self.load_missing(time, say);
        }
        Ok(())
    }

    /// Load the samples of the project that have no place in the pool.
    #[inline(never)]
    fn load_missing(
        &mut self,
        time: &mut Millis,
        say: &mut impl Write,
    ) -> Result<(), &'static str> {
        let count = usize::from(self.project.sample_count).min(SAMPLES);
        // An undone sampler may need all of a sample that only its start is there of.
        let fits = |session: &Self, number: usize| {
            let info = &session.bank[number];
            info.channels > 0 && Hold::wanted(session.project, number).fits(info)
        };
        if (0..count).all(|number| fits(self, number)) {
            return Ok(());
        }
        self.screens.say("Loading...");
        self.draw_all();
        let (card, volume) = files::open_card(time)?;
        let mut missing = 0;
        for number in 0..count {
            if fits(self, number) {
                continue;
            }
            watchdog::feed();
            let path = self.project.samples[number];
            let hold = Hold::wanted(self.project, number);
            let what = (path.as_str(), number);
            if let Err(why) = self.load_sample(time, &card, &volume, what, hold) {
                let _ = write!(say, "# groove {}: {why}\r\n", path.as_str());
                missing += 1;
            }
        }
        if missing > 0 {
            return Err("some samples are missing");
        }
        self.screens.say("Loaded");
        Ok(())
    }
}
