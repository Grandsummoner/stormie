//! Stormie's power-on picture: a storm, lightning, and the name in blocks. Drawn from
//! rectangles only, so that it needs no letters in the fonts.

use super::canvas::*;
use super::{HEIGHT, WIDTH};

/// Frames of the animation. The last one stays.
pub const BOOT_FRAMES: u8 = 14;

const fn rgb(red: u8, green: u8, blue: u8) -> u16 {
    ((red as u16 >> 3) << 11) | ((green as u16 >> 2) << 5) | (blue as u16 >> 3)
}

const GLOW: u16 = rgb(30, 60, 190);
const ELECTRIC: u16 = rgb(80, 210, 255);
const WHITE_HOT: u16 = rgb(245, 250, 255);

/// S T O R M I E, 5 wide and 7 high, a row in each number.
const LETTERS: [[u8; 7]; 7] = [
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x1F],
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
];
const BLOCK: i32 = 26;

/// The corners of the bolts, from the top down.
const BOLTS: [[(i32, i32); 6]; 3] = [
    [
        (170, 0),
        (120, 90),
        (175, 105),
        (90, 230),
        (140, 245),
        (60, 420),
    ],
    [
        (1090, 0),
        (1160, 80),
        (1105, 100),
        (1200, 220),
        (1150, 240),
        (1225, 430),
    ],
    [
        (700, 0),
        (640, 55),
        (690, 65),
        (610, 130),
        (660, 140),
        (625, 190),
    ],
];

fn bolt(canvas: &mut Canvas, corners: &[(i32, i32)], color: u16, thick: i32) {
    for pair in corners.windows(2) {
        let ((from_x, from_y), (to_x, to_y)) = (pair[0], pair[1]);
        let high = (to_y - from_y).max(1);
        for y in from_y..to_y {
            let x = from_x + (to_x - from_x) * (y - from_y) / high;
            canvas.fill(Rect::new(x - thick / 2, y, thick, 2), color);
        }
    }
}

fn name(canvas: &mut Canvas, shift: (i32, i32), color: u16, grow: i32) {
    let wide = 7 * 5 * BLOCK + 6 * BLOCK;
    for (number, letter) in LETTERS.iter().enumerate() {
        let left = (WIDTH as i32 - wide) / 2 + number as i32 * 6 * BLOCK;
        for (row, bits) in letter.iter().enumerate() {
            for column in 0..5 {
                if bits >> (4 - column) & 1 != 0 {
                    let x = left + column * BLOCK + shift.0 - grow;
                    let y = 196 + row as i32 * BLOCK + shift.1 - grow;
                    let size = BLOCK - 3 + 2 * grow;
                    canvas.fill(Rect::new(x, y, size, size), color);
                }
            }
        }
    }
}

pub fn draw_boot(canvas: &mut Canvas, frame: u8) {
    let last = frame + 1 >= BOOT_FRAMES;
    // Two flashes of the sky.
    let flash = matches!(frame, 3 | 8);
    for band in 0..12 {
        let shade = band * 3;
        let color = if flash {
            rgb(40 + shade, 70 + shade, 150 + shade)
        } else {
            rgb(2 + shade / 3, 3 + shade / 3, 14 + shade)
        };
        let high = HEIGHT as i32 / 12;
        canvas.fill(
            Rect::new(0, i32::from(band) * high, WIDTH as i32, high),
            color,
        );
    }
    let struck = [frame >= 1, frame >= 4, frame >= 7];
    for (number, corners) in BOLTS.iter().enumerate() {
        if struck[number] {
            bolt(canvas, corners, GLOW, 18);
            bolt(canvas, corners, ELECTRIC, 8);
            bolt(canvas, corners, WHITE_HOT, 3);
        }
    }
    if frame >= 3 {
        // It shakes as it comes in.
        let shake = if flash { 8 } else { 0 };
        name(canvas, (shake, 0), GLOW, 7);
        name(canvas, (-shake / 2, 0), ELECTRIC, 2);
        name(canvas, (0, 0), if flash { ELECTRIC } else { WHITE_HOT }, 0);
    }
    if last {
        canvas.fill(Rect::new(174, 404, 932, 5), ELECTRIC);
    }
}
