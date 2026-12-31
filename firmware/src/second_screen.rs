//! Drawing the screens on the second core (issue #40). The M7 copies what they show into
//! the second core's memory, the M4 draws all of a picture from that copy with the blitter,
//! and the M7 shows it. So drawing no longer keeps the sound waiting, only the copying does.

use core::mem::size_of;

use shokado_proto::engine::{Bank, Engine};
use shokado_proto::project::Project;
use shokado_proto::ui::canvas::Canvas;
use shokado_proto::ui::{Studio, Ui, HEIGHT, WIDTH};

use crate::blitter::Blitter;
use crate::display::Display;
use crate::groove::{BANK, POOL, POOL_LEN, PROJECT};
use crate::screen;
use crate::second_core;
use crate::timing::{self, Part};

/// In the second core's memory, in this order. Its program, mailbox and stack come after,
/// see second_core.rs. Stock's sleeping stack at 3003BCD8 is left alone. The project and
/// the bank are too big for it: the second core reads those where they are.
const UI: u32 = 0x3000_A000;
const ENGINE: u32 = 0x3001_4000;
const END: u32 = 0x3003_5000;
const _: () = assert!(crate::far::END <= UI);
const _: () = assert!(size_of::<Ui>() <= (ENGINE - UI) as usize);
const _: () = assert!(size_of::<Engine>() <= (END - ENGINE) as usize);

/// A picture that we have waited this long for won't come. The loop can be busy for longer
/// than that, as when a project opens, so each turn counts for no more than `TURN_MS`.
const GIVE_UP_MS: u32 = 1_000;
const TURN_MS: u32 = 20;

/// Draws with the second core, if it runs our program.
#[derive(Default)]
pub struct SecondScreen {
    /// When the picture that is being drawn was asked for.
    since: Option<u32>,
    /// How long we have waited for it, and when we last looked.
    waited: u32,
    looked: u32,
    /// It didn't finish a picture in time: how long it had, until that was said.
    pub gave_up: Option<u32>,
    /// The longest a picture has taken, for the log.
    pub slowest_ms: u32,
    /// How long the last one took, and all of them since the monitor asked.
    pub last_ms: u32,
    drawing_ms: u32,
}

impl SecondScreen {
    /// Call at each turn. False: the second core doesn't draw, so the caller must.
    pub fn turn(
        &mut self,
        display: &mut Display,
        ui: &mut Ui,
        studio: &Studio,
        (now, held): (u32, bool),
    ) -> bool {
        if !second_core::ready() {
            return false;
        }
        if let Some(since) = self.since {
            let took = now.wrapping_sub(since);
            if second_core::busy() {
                self.waited += now.wrapping_sub(self.looked).min(TURN_MS);
                self.looked = now;
                if self.waited > GIVE_UP_MS {
                    second_core::give_up();
                    self.since = None;
                    self.gave_up = Some(took);
                }
                return true;
            }
            self.since = None;
            self.slowest_ms = self.slowest_ms.max(took);
            self.last_ms = took;
            self.drawing_ms += took;
            // Safe: the second core is done with the copy.
            ui.take_drawn(unsafe { &*(UI as *const Ui) });
            if second_core::result() == 0 {
                second_core::give_up();
                self.gave_up = Some(took);
                return false;
            }
            screen::swap();
        }
        let before = timing::now();
        // The picture to draw into is on the screen until the swap happens.
        if !held && !screen::swapping() {
            display.forget();
            copy(ui, UI);
            copy(&*studio.engine, ENGINE);
            second_core::run(draw_picture, 1 - screen::front() as u32);
            self.since = Some(now);
            (self.waited, self.looked) = (0, now);
        }
        timing::took(Part::Draw, before);
        true
    }

    /// Percent of the last `ms` milliseconds that the second core was drawing. Starts over.
    pub fn take_drawing(&mut self, ms: u32) -> u16 {
        let drawing = core::mem::take(&mut self.drawing_ms);
        (drawing * 100 / ms.max(1)).min(100) as u16
    }

    /// Wait until nothing draws any more: before the M7 draws itself, or uses the big
    /// memory for something else.
    pub fn rest(&mut self) {
        second_core::rest();
        self.since = None;
    }
}

fn copy<T>(from: &T, to: u32) {
    // Safe: the sizes are checked above, and the second core is between two jobs.
    unsafe { core::ptr::copy_nonoverlapping(from, to as *mut T, 1) }
}

/// Runs on the second core. 0 if the blitter failed.
extern "C" fn draw_picture(picture: u32) -> u32 {
    // Safe: the M7 wrote the copies before it gave this job, and leaves them alone until it
    // is done. The project and the bank it may change meanwhile, which shows in part until
    // the next picture: every number that is used to look something up is checked where it
    // is used, and before a project or sounds are replaced, the M7 waits for us.
    unsafe {
        let ui = &mut *(UI as *mut Ui);
        let studio = Studio {
            engine: &mut *(ENGINE as *mut Engine),
            // Drawing only reads it.
            project: &mut *(PROJECT as *mut Project),
            bank: &*(BANK as *const Bank),
            data: core::slice::from_raw_parts(POOL as *const i16, POOL_LEN),
        };
        let mut blitter = Blitter::new(picture as usize);
        ui.draw(&mut Canvas::painter(&mut blitter, WIDTH, HEIGHT), &studio);
        u32::from(blitter.finish())
    }
}
