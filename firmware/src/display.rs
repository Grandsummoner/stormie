//! The screens of the proto crate on the real screen.
//!
//! Drawing all of it at once would take far longer than the sound can wait, so each turn
//! of the main loop draws one strip of 16 rows into the fast memory next to the processor
//! (DTCM, 40 KB from 0x20000000, which nothing else uses) and copies it into the picture
//! that isn't on the screen, turned the way the panel wants it. Once all strips are done,
//! the two pictures change places. A strip that looks as before isn't copied.

use shokado_proto::ui::canvas::{self, Canvas};
use shokado_proto::ui::{self, Studio, Ui, HEIGHT, WIDTH};

use crate::fast_stack;
use crate::mmio::write;
use crate::screen;
use crate::timing::{self, Part};
use crate::watchdog;

const STRIP: u32 = 0x2000_0000;
const ROWS: usize = 16;
const PIXELS: usize = WIDTH * ROWS;
const STRIPS: usize = HEIGHT / ROWS;
const _: () = assert!(HEIGHT.is_multiple_of(ROWS) && ROWS.is_multiple_of(2));
const _: () = assert!(ui::PROGRESS_HIGH == ROWS);

pub struct Display {
    pixels: &'static mut [u16],
    next: usize,
    /// What each strip of the two pictures looked like when it was copied.
    shown: [[u32; STRIPS]; 2],
}

impl Display {
    /// There is only ever one.
    pub fn new() -> Self {
        // The memory checks what it holds against what was written, so write all of it
        // in whole words first.
        for at in (0..PIXELS * 2).step_by(4) {
            write(STRIP + at as u32, 0);
        }
        // Safe: nothing else uses this memory, and the caller drops the old one first.
        let pixels = unsafe { core::slice::from_raw_parts_mut(STRIP as *mut u16, PIXELS) };
        Self {
            pixels,
            next: 0,
            shown: [[0; STRIPS]; 2],
        }
    }

    /// Someone else may have drawn into the pictures: start over.
    pub fn forget(&mut self) {
        self.next = 0;
        self.shown = [[0; STRIPS]; 2];
    }

    /// Draw the picture that is on the screen, before the groovebox runs.
    pub fn still(&mut self, draw: impl Fn(&mut Canvas)) {
        for strip in 0..STRIPS {
            let top = strip * ROWS;
            draw(&mut Canvas::strip(self.pixels, WIDTH, top));
            self.copy(screen::front(), top);
            watchdog::feed();
        }
    }

    /// Draw the whole screen, and show it.
    pub fn whole(&mut self, ui: &mut Ui, studio: &Studio) {
        self.forget();
        // At most one picture long.
        while screen::swapping() {}
        for _ in 0..STRIPS {
            self.strip(ui, studio, false);
            watchdog::feed();
        }
    }

    /// Move the progress bar on, along the bottom of a screen that both pictures already
    /// show: only that strip is drawn, into the hidden one, which then comes up. Not while
    /// the last swap still waits, as it isn't worth waiting for.
    pub fn progress(&mut self, done: usize, all: usize) {
        if screen::swapping() {
            return;
        }
        let hidden = 1 - screen::front();
        let top = HEIGHT - ROWS;
        ui::draw_progress(&mut Canvas::strip(self.pixels, WIDTH, top), done, all);
        self.copy(hidden, top);
        // Not what the strip held when a whole picture was last drawn.
        self.shown[hidden][STRIPS - 1] = 0;
        screen::swap();
    }

    /// No picture is half drawn.
    pub fn between_pictures(&self) -> bool {
        self.next == 0
    }

    /// Draw the next strip. Not the first one while the picture on the screen is `held`.
    pub fn strip(&mut self, ui: &mut Ui, studio: &Studio, held: bool) {
        // The picture to draw into is on the screen until the swap happens.
        if self.next == 0 && (held || screen::swapping()) {
            return;
        }
        let hidden = 1 - screen::front();
        let top = self.next * ROWS;
        let before = timing::now();
        // Drawing goes deep and never uses the card, so it runs on the stack that the sound
        // is mixed on, in the fast memory.
        let pixels = &mut *self.pixels;
        fast_stack::run(|| ui.draw(&mut Canvas::strip(pixels, WIDTH, top), studio));
        timing::took(Part::Draw, before);
        let before = timing::now();
        self.show(hidden, top);
        timing::took(Part::Show, before);
        self.next = (self.next + 1) % STRIPS;
        if self.next == 0 && self.shown[0] != self.shown[1] {
            screen::swap();
        }
    }

    /// Copy the strip into a picture, unless it holds that already.
    fn show(&mut self, hidden: usize, top: usize) {
        let looks = canvas::sum(self.pixels);
        if looks != self.shown[hidden][self.next] {
            self.shown[hidden][self.next] = looks;
            self.copy(hidden, top);
        }
    }

    fn copy(&self, picture: usize, top: usize) {
        // Where the screen's right column starts is where the picture does.
        let start = screen::column_of(picture, WIDTH as u32 - 1);
        // Safe: the picture is that much of the big memory, and nothing else borrows it.
        let words = unsafe {
            core::slice::from_raw_parts_mut(start as *mut u32, screen::PICTURE_BYTES as usize / 4)
        };
        canvas::turn::<{ ROWS / 2 }>(self.pixels, WIDTH, words, HEIGHT, top);
    }
}
