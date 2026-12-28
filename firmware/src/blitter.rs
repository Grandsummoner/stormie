//! The chip's blitter (DMA2D), which fills boxes and blends letters by itself. The second
//! core draws the screens with it, straight into the picture that isn't shown (issue #40).
//! Stock's second core works that way too.
//!
//! It writes wherever it is told, whatever the cores' memory protection says. So it only
//! gets addresses inside a picture: the canvas leaves out all that is off the screen, and
//! `ready_for` refuses what isn't on it.

use shokado_proto::ui::canvas::{self, Letter, Painter, Rect};
use shokado_proto::ui::{HEIGHT, WIDTH};

use crate::mmio::*;
use crate::screen;

/// The letters, turned like the panel, between the first picture and the files.
const LETTERS: u32 = 0xC014_0000;
const LETTERS_END: u32 = 0xC020_0000;
const _: () = assert!(LETTERS as usize + canvas::LETTERS <= LETTERS_END as usize);
const _: () = assert!(crate::sdram::START + screen::PICTURE_BYTES <= LETTERS);

const CLOCK: u32 = 1 << 4;
const DMA2D: u32 = 0x5200_1000;
const CONTROL: u32 = DMA2D;
const STATUS: u32 = DMA2D + 0x04;
const CLEAR: u32 = DMA2D + 0x08;
const FRONT_ADDRESS: u32 = DMA2D + 0x0C;
const FRONT_SKIP: u32 = DMA2D + 0x10;
const BACK_ADDRESS: u32 = DMA2D + 0x14;
const BACK_SKIP: u32 = DMA2D + 0x18;
const FRONT_FORMAT: u32 = DMA2D + 0x1C;
const FRONT_COLOR: u32 = DMA2D + 0x20;
const BACK_FORMAT: u32 = DMA2D + 0x24;
const OUT_FORMAT: u32 = DMA2D + 0x34;
const OUT_COLOR: u32 = DMA2D + 0x38;
const OUT_ADDRESS: u32 = DMA2D + 0x3C;
const OUT_SKIP: u32 = DMA2D + 0x40;
const SIZE: u32 = DMA2D + 0x44;

const START: u32 = 1;
const ABORT: u32 = 1 << 2;
const BLEND: u32 = 0b010 << 16;
const FILL: u32 = 0b011 << 16;
/// A bus error, or settings it doesn't take.
const WRONG: u32 = 1 | 1 << 5;
/// 5 bits red, 6 green, 5 blue.
const PIXELS: u32 = 2;
/// Only how much of the colour goes there, 0 to 255.
const PARTS: u32 = 9;
/// Instead of what the parts say, take the top byte for all.
const SAME_PART: u32 = 1 << 16;
/// Three quarters black.
const DARKEN: u32 = 191 << 24 | SAME_PART | PARTS;
/// How often to ask whether it is done. A whole screen takes a small part of this.
const PATIENCE: u32 = 5_000_000;

/// Give it its clock, and write the letters. On the M7, before anything is drawn.
pub fn start() {
    modify(RCC_AHB3ENR, 0, CLOCK);
    read(RCC_AHB3ENR);
    // Safe: the big memory runs, and nothing else uses this part of it.
    let letters = unsafe { core::slice::from_raw_parts_mut(LETTERS as *mut u8, canvas::LETTERS) };
    canvas::turn_letters(letters);
    cortex_m::asm::dsb();
}

/// Draws into one of the two pictures.
pub struct Blitter {
    picture: u32,
    failed: bool,
}

impl Blitter {
    pub fn new(picture: usize) -> Self {
        write(CLEAR, 0x3F);
        write(OUT_FORMAT, PIXELS);
        write(BACK_FORMAT, PIXELS);
        Self {
            // The screen's right column comes first.
            picture: screen::column_of(picture, WIDTH as u32 - 1),
            failed: false,
        }
    }

    /// Wait for the last box. False if anything went wrong since `new`.
    pub fn finish(mut self) -> bool {
        self.wait();
        !self.failed && read(STATUS) & WRONG == 0
    }

    /// False if it hangs. Then it gets nothing more to do, so that this core always ends.
    fn wait(&mut self) -> bool {
        if self.failed {
            return false;
        }
        for _ in 0..PATIENCE {
            if read(CONTROL) & START == 0 {
                return true;
            }
        }
        write(CONTROL, ABORT);
        self.failed = true;
        false
    }

    /// Wait, and check that the box is on the screen. If not, nothing more is drawn.
    fn ready_for(&mut self, rect: Rect) -> bool {
        let (wide, high) = (WIDTH as i32, HEIGHT as i32);
        let fits = (0..wide).contains(&rect.x)
            && (0..high).contains(&rect.y)
            && (1..=wide - rect.x).contains(&rect.wide)
            && (1..=high - rect.y).contains(&rect.high);
        let ready = self.wait();
        self.failed |= !fits;
        ready && fits
    }

    /// Say where a box is. A line for it is a column of the screen.
    fn place(&self, rect: Rect) -> (u32, u32) {
        let (left, top) = (rect.x as u32, rect.y as u32);
        let (wide, high) = (rect.wide as u32, rect.high as u32);
        let first = (WIDTH as u32 - left - wide) * HEIGHT as u32 + top;
        let (address, skip) = (self.picture + first * 2, HEIGHT as u32 - high);
        write(OUT_ADDRESS, address);
        write(OUT_SKIP, skip);
        write(SIZE, high << 16 | wide);
        (address, skip)
    }

    fn blend(&self, rect: Rect) {
        let (address, skip) = self.place(rect);
        write(BACK_ADDRESS, address);
        write(BACK_SKIP, skip);
        write(CONTROL, BLEND | START);
    }
}

impl Painter for Blitter {
    fn fill(&mut self, rect: Rect, color: u16) {
        if self.ready_for(rect) {
            self.place(rect);
            write(OUT_COLOR, u32::from(color));
            write(CONTROL, FILL | START);
        }
    }

    fn letter(&mut self, letter: Letter, color: u16) {
        if self.ready_for(letter.rect) {
            write(FRONT_ADDRESS, LETTERS + letter.first as u32);
            write(FRONT_SKIP, letter.skip as u32);
            write(FRONT_FORMAT, PARTS);
            write(FRONT_COLOR, full(color));
            self.blend(letter.rect);
        }
    }

    fn dim(&mut self, rect: Rect) {
        if self.ready_for(rect) {
            // What it reads as parts doesn't matter, only that it can be read.
            write(FRONT_ADDRESS, self.picture);
            write(FRONT_SKIP, 0);
            write(FRONT_FORMAT, DARKEN);
            write(FRONT_COLOR, 0);
            self.blend(rect);
        }
    }
}

/// A pixel as 0xRRGGBB, so that all of it gives the same pixel again.
fn full(color: u16) -> u32 {
    let color = u32::from(color);
    let (red, green, blue) = (color >> 11, color >> 5 & 0x3F, color & 0x1F);
    let five = |part: u32| part << 3 | part >> 2;
    five(red) << 16 | (green << 2 | green >> 4) << 8 | five(blue)
}
