//! microSD mode (#103), a part of app.rs: the card belongs to the computer, which may read
//! and write any block of it. Nothing of ours touches it meanwhile: the groovebox is closed,
//! and opens again afterwards, reading the card afresh.

use shokado_proto::mass_storage::{Disk, BLOCK};

use super::*;
use crate::card::Card;

const LEAVE_BUTTON: u16 = 1 << shokado_proto::ui::buttons::LEFT;
/// Left does nothing while the computer has written this recently.
const WRITING_MS: u32 = 2_000;

pub struct CardMode {
    /// None if it didn't start: the screen says why, and Left goes back.
    card: Option<Card>,
    written: Option<u32>,
}

/// The card, as the drive sees it.
pub struct CardDisk<'a> {
    card: &'a Card,
    written: &'a mut Option<u32>,
    time: &'a mut Millis,
}

impl Disk for CardDisk<'_> {
    fn blocks(&self) -> u32 {
        self.card.blocks
    }

    fn read(&mut self, at: u32, into: &mut [u8]) -> bool {
        let count = (into.len() / BLOCK) as u32;
        // The drive's buffer: ours, and in step with what the card asks.
        let read = unsafe {
            self.card
                .read(self.time, at, count, into.as_mut_ptr() as u32)
        };
        read.is_ok()
    }

    fn write(&mut self, at: u32, from: &[u8]) -> bool {
        *self.written = Some(self.time.now());
        self.card.write_any(self.time, at, from).is_ok()
    }
}

impl App {
    pub fn in_card_mode(&self) -> bool {
        self.card_mode.is_some()
    }

    pub fn card_disk<'a>(&'a mut self, time: &'a mut Millis) -> Option<CardDisk<'a>> {
        let mode = self.card_mode.as_mut()?;
        Some(CardDisk {
            card: mode.card.as_ref()?,
            written: &mut mode.written,
            time,
        })
    }

    /// Hand the card to the computer. Unsaved work was asked about already.
    #[inline(never)]
    pub(super) fn enter_card_mode(&mut self, time: &mut Millis, output: &mut Output) {
        (self.listing, self.streams, self.playing) = (None, None, None);
        if let Some(groove) = &mut self.groove {
            groove.save_volumes(time, output);
        }
        self.close_groove(time);
        self.stop_sound(time);
        crate::lights_off(&mut self.link, time);
        let card = Card::start(time);
        status::card_mode(card.as_ref().err().copied());
        self.showing_status = false;
        self.card_mode = Some(CardMode {
            card: card.ok(),
            written: None,
        });
        output.text("# card mode\r\n");
    }

    /// Take the card back, and open the groovebox again.
    pub fn leave_card_mode(&mut self, output: &mut Output) {
        if self.card_mode.take().is_some() {
            self.open = Some(self.used_controls.buttons);
            output.text("# card mode ended\r\n");
        }
    }

    /// The computer has the card, and the screen says so.
    pub(super) fn refused_in_card_mode(&self, command: &Command, output: &mut Output) -> bool {
        let harmless = matches!(
            command,
            Command::Hello
                | Command::Info
                | Command::Unknown
                | Command::Picture
                | Command::Press(_)
        );
        let refused = self.in_card_mode() && !harmless;
        if refused {
            output.text("# the computer has the card\r\n");
        }
        refused
    }

    /// Left ends the mode, unless the computer is writing.
    pub(super) fn card_button(&mut self, pressed: u16, output: &mut Output, now: u32) {
        let writing = self
            .card_mode
            .as_ref()
            .and_then(|mode| mode.written)
            .is_some_and(|at| now.wrapping_sub(at) < WRITING_MS);
        if pressed & LEAVE_BUTTON != 0 && !writing {
            self.leave_card_mode(output);
        }
    }
}
