//! The screen: 600x1280, on the chip's DSI port, with an ST7703 type controller.
//!
//! LTDC makes the picture, DSI sends it to the panel, TIM8 dims the backlight. The
//! register values and the panel's startup commands are what stock's disk mode
//! uses, but the timing is from stock's main app: with disk mode's short borders the
//! last row of the panel shows the opposite colour. tests/emulate.py compares every
//! write with what stock's own code does.
//!
//! The bento holds the panel sideways: 1280 wide, and only 480 of the 600 columns are
//! used. The left edge is the panel's last row, the top edge its column 60: measured
//! on the real one, 60 columns are hidden at the top and 60 at the bottom. Stock's main app
//! places its picture at 15 and disk mode at 0. We don't know why.

use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::clock::Millis;
use crate::mmio::*;
use crate::sdram;

const DSI: u32 = 0x5000_0000;
const LTDC: u32 = 0x5000_1000;
const TIM8: u32 = 0x4001_0400;

const DSI_ISR0: u32 = DSI + 0xBC;
const DSI_ISR1: u32 = DSI + 0xC0;
const DSI_COMMAND: u32 = DSI + 0x6C;
const DSI_DATA: u32 = DSI + 0x70;
const DSI_COMMAND_STATUS: u32 = DSI + 0x74;
const DSI_WRAPPER_STATUS: u32 = DSI + 0x40C;
const LTDC_LINE: u32 = LTDC + 0x44;
const LTDC_RELOAD: u32 = LTDC + 0x24;
/// Take the new layer settings between two pictures.
const AT_BLANK: u32 = 1 << 1;
const LAYER: u32 = LTDC + 0x84;
const BACKLIGHT: u32 = TIM8 + 0x38;

const PLL3_ON: u32 = 1 << 28;
const PLL3_READY: u32 = 1 << 29;

/// LTDC counts these before the first pixel, minus 1.
const BEFORE_COLUMNS: u32 = 129;
const BEFORE_ROWS: u32 = 17;

/// Register offset, bits to clear, bits to set.
type Step = (u32, u32, u32);

/// 40.45 MHz for 948 x 1316 pixels with borders, so about 32 pictures a second.
const LTDC_STEPS: [Step; 8] = [
    (0x18, 0xF000_0000, 0),
    (0x08, 0x0FFF_07FF, 0x0031_0003),
    (0x0C, 0x0FFF_07FF, BEFORE_COLUMNS << 16 | BEFORE_ROWS),
    (
        0x10,
        0x0FFF_07FF,
        (BEFORE_COLUMNS + 600) << 16 | (BEFORE_ROWS + 1280),
    ),
    (0x14, 0x0FFF_07FF, 0x03B3_0523),
    (0x2C, 0x00FF_FFFF, 0),
    (0x34, 0, 0b110),
    (0x18, 0, 1), // on
];

/// After the DSI clock runs: two lanes, 16 bit colour, burst video mode, with
/// panel commands in low power mode in between.
const DSI_STEPS: [Step; 66] = [
    (0x0A0, 0, 0b110),
    (0x094, 0b11, 1),
    (0x0A4, 0b11, 1),
    (0x008, 0xFF, 4),
    (0x418, 0x3F, 7),
    (0x0C4, !0, 0),
    (0x0C8, !0, 0),
    (0x098, 0x03FF_03FF, 0x0021_0021),
    (0x09C, 0xFFFF_7FFF, 0x1B18_0018),
    (0x0A4, 0xFF00, 0),
    (0x008, 0xFF00, 0x100),
    (0x078, !0, 0),
    (0x07C, 0xFFFF, 0),
    (0x080, 0xFFFF, 0),
    (0x084, 0x0100_FFFF, 0),
    (0x088, 0xFFFF, 0),
    (0x08C, 0xFFFF, 0),
    (0x068, 0x010F_7F00, 0x010F_3F00),
    (0x068, 0b10, 0),
    (0x034, 0, 1),
    (0x400, 1, 1),
    (0x00C, 0b11, 0),
    (0x014, 0b111, 0b110),
    (0x010, 0xF, 0),
    (0x400, 0xE, 0),
    (0x064, 0xFFFF, 0x186),
    (0x400, 0xF0, 0x60),
    (0x068, 1, 1),
    (0x408, 0, 1),
    (0x408, 0, 2),
    (0x408, 1, 0),
    (0x02C, 0x1F, 4),
    (0x41C, 0x0600_0000, 0x2000_0000),
    (0x41C, 0x0003_0000, 0x0003_0000),
    (0x41C, 0x000C_0000, 0x000C_0000),
    (0x034, 1, 0),
    (0x400, 1, 0),
    (0x038, 0b11, 2),
    (0x03C, 0x3FFF, 600),
    (0x040, 0x1FFF, 0),
    (0x044, 0x1FFF, 0xFFF),
    (0x00C, 0b11, 0),
    (0x014, 0b111, 0),
    (0x014, 0, 0b110),
    (0x010, 0xF, 0),
    (0x400, 0xE, 0),
    (0x048, 0xFFF, 0x4D),
    (0x04C, 0xFFF, 124),
    (0x050, 0x7FFF, 1476),
    (0x054, 0x3FF, 4),
    (0x058, 0x3FF, 14),
    (0x05C, 0x3FF, 18),
    (0x060, 0x3FFF, 1280),
    (0x038, 1 << 15, 1 << 15),
    (0x018, 0x00FF_0000, 0x0010_0000),
    (0x018, 0xFF, 0x10),
    (0x038, 1 << 13, 1 << 13),
    (0x038, 1 << 12, 1 << 12),
    (0x038, 1 << 11, 1 << 11),
    (0x038, 1 << 10, 1 << 10),
    (0x038, 1 << 9, 1 << 9),
    (0x038, 1 << 8, 1 << 8),
    (0x038, 1 << 14, 1 << 14),
    (0x030, 0b11, 0),
    (0x004, 0, 1), // DSI on
    (0x404, 0, 8), // and its wrapper
];

/// 8000 counts at 240 MHz is 30 kHz, too fast to see flicker.
const TIM8_STEPS: [Step; 12] = [
    (0x00, 0x3F0, 0x200),
    (0x2C, !0, LIGHT_FULL),
    (0x28, !0, 0),
    (0x30, !0, 0),
    (0x14, 0, 1),
    (0x20, 0b11_0000, 0),
    (0x04, 0x0C00, 0x0400),
    (0x18, 0x0100_7300, 0x6000),
    (0x18, 0x0400, 0x0800),
    (0x20, 0, 1 << 4),
    (0x44, 0, 1 << 15),
    (0x00, 0, 1),
];
const LIGHT_FULL: u32 = 8000;

const PANEL_SETUP: [&[u8]; 20] = [
    &[0xB9, 0xF1, 0x12, 0x87],
    &[0xB2, 0x40, 0x05, 0x78],
    &[0xB3, 0x10, 0x10, 0x28, 0x28, 0x03, 0xFF, 0, 0, 0, 0],
    &[0xB4, 0x80],
    &[0xB5, 0x0A, 0x0A],
    &[0xB6, 0x91, 0x91],
    &[0xB8, 0x26, 0x22, 0xF0, 0x13],
    &[
        0xBA, 0x31, 0x81, 0x05, 0xF9, 0x0E, 0x0E, 0x20, 0, 0, 0, 0, 0, 0, 0, 0x44, 0x25, 0, 0x91,
        0x0A, 0, 0, 0x01, 0x4F, 0x01, 0, 0, 0x37,
    ],
    &[0xBC, 0x47],
    &[0xBF, 0x02, 0x10, 0x00, 0x80, 0x04],
    &[0xC0, 0x73, 0x73, 0x50, 0x50, 0x00, 0x00, 0x12, 0x73, 0x00],
    &[
        0xC1, 0x57, 0x00, 0x32, 0x32, 0x77, 0xF4, 0x77, 0x77, 0xCC, 0xCC, 0xFF, 0xFF, 0x11, 0x11,
        0x00, 0x00, 0x32,
    ],
    &[
        0xC7, 0x10, 0x00, 0x0A, 0, 0, 0, 0, 0, 0xED, 0xC5, 0x00, 0xA5,
    ],
    &[0xC8, 0x10, 0x40, 0x1E, 0x03],
    &[0xCC, 0x0B],
    &[
        0xE0, 0x00, 0x01, 0x01, 0x1E, 0x38, 0x3F, 0x27, 0x1F, 0x04, 0x08, 0x0C, 0x0E, 0x11, 0x0E,
        0x10, 0x11, 0x19, 0x00, 0x01, 0x01, 0x1E, 0x38, 0x3F, 0x27, 0x1F, 0x04, 0x08, 0x0C, 0x0E,
        0x11, 0x0E, 0x10, 0x11, 0x19,
    ],
    &[0xE1, 0x11, 0x11, 0x91, 0, 0, 0, 0],
    &[
        0xE3, 0x07, 0x07, 0x0B, 0x0B, 0x0B, 0x0B, 0, 0, 0, 0, 0xFF, 0x04, 0xC0, 0x10,
    ],
    &[
        0xE9, 0xC8, 0x10, 0x07, 0x00, 0x00, 0x80, 0x81, 0x12, 0x31, 0x23, 0x4F, 0x86, 0x80, 0x28,
        0x47, 0x08, 0x00, 0x00, 0x04, 0, 0, 0, 0, 0, 0x04, 0x00, 0x00, 0x00, 0x98, 0x18, 0xFA,
        0xB3, 0x17, 0x58, 0x88, 0x88, 0x88, 0x88, 0x88, 0x98, 0x08, 0xFA, 0xB2, 0x06, 0x48, 0x88,
        0x88, 0x88, 0x88, 0x88, 0x00, 0x00, 0x00, 0x01, 0x00, 0x80, 0x28, 0x47, 0, 0, 0, 0, 0,
    ],
    &[
        0xEA, 0x97, 0x0C, 0x07, 0x07, 0x08, 0xB4, 0, 0, 0, 0, 0, 0, 0x9F, 0x08, 0x8A, 0xB4, 0x60,
        0x28, 0x88, 0x88, 0x88, 0x88, 0x88, 0x9F, 0x18, 0x8A, 0xB5, 0x71, 0x38, 0x88, 0x88, 0x88,
        0x88, 0x88, 0x23, 0x10, 0x00, 0x01, 0x1B, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0x44, 0x80, 0x81, 0x80, 0x81, 0x00, 0x00,
    ],
];
const PANEL_SETUP_END: &[u8] = &[0xEF, 0xFF, 0xFF, 0x01];
const PANEL_WAKE_UP: &[u8] = &[0x11];
const PANEL_ON: &[u8] = &[0x29];

/// What the hardware says after the start.
#[derive(Clone, Copy)]
pub struct Status {
    /// The panel's ID, if it answered. Stock asks too, but carries on without.
    pub panel_id: Option<[u8; 3]>,
    pub dsi_errors: (u32, u32),
    /// LTDC is drawing lines.
    pub running: bool,
}

/// Takes about 1.5 s and shows the picture. Needs the crystal and the SDRAM, so the bento
/// must run at full speed. Call [`draw`] first.
pub fn start(time: &mut Millis) -> Result<Status, &'static str> {
    if read(RCC_CR) & (1 << 17) == 0 {
        return Err("the crystal is not running");
    }
    // A build loaded over USB may find the screen running.
    stop(time);
    for (register, bits) in [(RCC_APB3RSTR, 0b11 << 3), (RCC_APB2RSTR, 1 << 1)] {
        modify(register, 0, bits);
        modify(register, bits, 0);
        read(register);
    }

    reset_panel(time);
    prepare_backlight();
    pixel_clock(time)?;
    modify(RCC_APB3ENR, 0, 1 << 3); // LTDC
    read(RCC_APB3ENR);
    run(LTDC, &LTDC_STEPS);
    show_picture();
    modify(RCC_APB3ENR, 0, 1 << 4); // DSI
    read(RCC_APB3ENR);
    dsi_clock(time)?;
    run(DSI, &DSI_STEPS);

    for command in PANEL_SETUP.into_iter().chain([PANEL_SETUP_END]) {
        send(time, command)?;
    }
    send(time, PANEL_WAKE_UP)?;
    time.pause(1000);
    send(time, PANEL_ON)?;
    time.pause(50);
    let panel_id = panel_id(time)?;
    set_light(50);
    STARTED.store(true, Ordering::Relaxed);

    let line = read(LTDC_LINE);
    time.pause(1);
    Ok(Status {
        panel_id,
        dsi_errors: (read(DSI_ISR0), read(DSI_ISR1)),
        running: read(LTDC_LINE) != line,
    })
}

/// Did this build start it? A loaded build may find the screen still on from before.
static STARTED: AtomicBool = AtomicBool::new(false);

pub fn started() -> bool {
    STARTED.load(Ordering::Relaxed)
}

fn has_clock() -> bool {
    read(RCC_APB3ENR) & (1 << 3) != 0 && read(RCC_APB2ENR) & (1 << 1) != 0
}

/// Two pictures in the SDRAM, two bytes per pixel: one is on the screen while the other
/// is drawn, so that nothing half drawn is seen (issue #30). In memory they lie the way
/// the panel wants it: 1280 rows of 480.
const PICTURES: [u32; 2] = [sdram::START, SECOND_PICTURE];
/// Where the second one is, and how much each takes. See the memory map in groove.rs.
pub const SECOND_PICTURE: u32 = 0xC480_0000;
pub const PICTURE_BYTES: u32 = WIDTH * ROW_BYTES;
/// The one on the screen.
static FRONT: AtomicUsize = AtomicUsize::new(0);
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 480;
const ROW_BYTES: u32 = HEIGHT * 2;

fn show_picture() {
    const FIRST_COLUMN: u32 = BEFORE_COLUMNS + 60;
    write(
        LAYER + 0x04,
        (FIRST_COLUMN + HEIGHT) << 16 | (FIRST_COLUMN + 1),
    );
    write(
        LAYER + 0x08,
        (BEFORE_ROWS + WIDTH) << 16 | (BEFORE_ROWS + 1),
    );
    write(LAYER + 0x10, 2); // 5 bits red, 6 green, 5 blue
    write(LAYER + 0x14, 0xFF);
    write(LAYER + 0x18, 0);
    write(LAYER + 0x1C, 0x607);
    write(LAYER + 0x28, PICTURES[front()]);
    write(LAYER + 0x2C, ROW_BYTES << 16 | (ROW_BYTES + 7));
    write(LAYER + 0x30, WIDTH);
    write(LAYER, 1);
    write(LTDC_RELOAD, 1); // use the new values
}

/// The number of the picture on the screen, or about to be: 0 or 1.
pub fn front() -> usize {
    FRONT.load(Ordering::Relaxed)
}

/// Where in memory a column of a picture starts, from the top down.
pub fn column_of(picture: usize, x: u32) -> u32 {
    PICTURES[picture] + (WIDTH - 1 - x) * ROW_BYTES
}

/// The same in the picture that is on the screen.
pub fn column(x: u32) -> u32 {
    column_of(front(), x)
}

/// The pixels on the screen, for the PC. Only right while nothing is drawn over them.
pub fn picture() -> &'static [u8] {
    // Safe: the memory is always there, and any bytes will do.
    unsafe { core::slice::from_raw_parts(PICTURES[front()] as *const u8, PICTURE_BYTES as usize) }
}

/// Show the other picture, from the next blank between two pictures on.
pub fn swap() {
    let next = 1 - front();
    FRONT.store(next, Ordering::Relaxed);
    write(LAYER + 0x28, PICTURES[next]);
    write(LTDC_RELOAD, AT_BLANK);
}

/// The last [`swap`] hasn't happened yet, so the other picture is still on the screen.
pub fn swapping() -> bool {
    has_clock() && read(LTDC_RELOAD) & AT_BLANK != 0
}

/// Fill a rectangle with 0xRRGGBB. x to the right, y down. Whatever is outside the
/// screen is left out.
pub fn rect(x: u32, y: u32, width: u32, height: u32, color: u32) {
    let color = (color >> 8 & 0xF800 | color >> 5 & 0x07E0 | color >> 3 & 0x001F) as u16;
    let (right, bottom) = ((x + width).min(WIDTH), (y + height).min(HEIGHT));
    for x in x..right {
        let row = column(x);
        for y in y..bottom {
            write16(row + y * 2, color);
        }
    }
}

/// The picture for now: "Shokado" on one colour, with a thin line around the edge and
/// blocks in the basic colours. Returns how many ms it took.
pub fn draw(time: &mut Millis, color: u32) -> u32 {
    const WHITE: u32 = 0xFF_FFFF;
    const BLOCKS: [u32; 8] = [
        0xFF_FFFF, 0xFF_FF00, 0x00_FFFF, 0x00_FF00, 0xFF_00FF, 0xFF_0000, 0x00_00FF, 0x00_0000,
    ];
    let begin = time.now();
    for x in (0..WIDTH).step_by(32) {
        rect(x, 0, 32, HEIGHT, color);
        time.now(); // it can't count more than 35 ms at once
    }
    for (n, block) in BLOCKS.into_iter().enumerate() {
        rect(n as u32 * 160, HEIGHT - 60, 160, 60, block);
        time.now();
    }
    rect(0, 0, WIDTH, 1, WHITE);
    rect(0, HEIGHT - 1, WIDTH, 1, WHITE);
    rect(1, 0, 1, HEIGHT, WHITE); // x = 0 doesn't show up on the real one
    rect(WIDTH - 1, 0, 1, HEIGHT, WHITE);
    name((WIDTH - NAME_WIDTH) / 2, (HEIGHT - NAME_HEIGHT) / 2, WHITE);
    time.now().wrapping_sub(begin)
}

/// Where the crosses of [`draw_targets`] are.
const TARGETS: [(u32, u32); 5] = [(100, 80), (1180, 80), (640, 240), (100, 400), (1180, 400)];

/// Dark, with five crosses to tap.
pub fn draw_targets(time: &mut Millis) {
    for x in (0..WIDTH).step_by(32) {
        rect(x, 0, 32, HEIGHT, BACKGROUND);
        time.now();
    }
    for (x, y) in TARGETS {
        rect(x - 20, y, 41, 1, 0xFF_FFFF);
        rect(x, y - 20, 1, 41, 0xFF_FFFF);
    }
}

/// A thick line from where a finger was to where it is, in a colour for each finger.
pub fn draw_touch(from: (u32, u32), to: (u32, u32), finger: u8) {
    const COLORS: [u32; 5] = [0xFF_8000, 0x00_C0FF, 0x60_FF40, 0xFF_40C0, 0xFF_FF00];
    let color = COLORS[usize::from(finger) % COLORS.len()];
    // A finger can move 60 pixels between two reports, so fill the way there.
    let steps = (from.0.abs_diff(to.0).max(from.1.abs_diff(to.1)) / 3).max(1);
    let between = |start: u32, end: u32, step: u32| (start * (steps - step) + end * step) / steps;
    for step in 0..=steps {
        let (x, y) = (between(from.0, to.0, step), between(from.1, to.1, step));
        rect(x.saturating_sub(4), y.saturating_sub(4), 9, 9, color);
    }
}

const BACKGROUND: u32 = 0x10_1018;
const EMPTY: u32 = 0x30_3038;

/// Three rows: 8 knobs, 16 pads, 16 buttons, each from left to right by number.
pub fn draw_controls(time: &mut Millis) {
    for x in (0..WIDTH).step_by(32) {
        rect(x, 0, 32, HEIGHT, BACKGROUND);
        time.now();
    }
    (0..8).for_each(|n| draw_knob(n, 0));
    (0..16).for_each(|n| draw_pad(n, 0));
    (0..16).for_each(|n| draw_button(n, false));
}

/// A mark that moves from left to right in one turn, 0 to 35999.
pub fn draw_knob(n: u32, angle: u16) {
    let x = 10 + n * 160;
    rect(x, 30, 140, 70, EMPTY);
    rect(x + u32::from(angle) * 130 / 36000, 30, 10, 70, 0x00_C0FF);
}

/// A column that fills up from the bottom.
pub fn draw_pad(n: u32, push: u16) {
    const TALL: u32 = 220;
    let x = 10 + n * 80;
    let full = (u32::from(push) * TALL).div_ceil(65535);
    rect(x, 140, 60, TALL - full, EMPTY);
    rect(x, 140 + TALL - full, 60, full, 0xFF_8000);
}

pub fn draw_button(n: u32, down: bool) {
    rect(
        10 + n * 80,
        400,
        60,
        50,
        if down { 0xFF_FFFF } else { EMPTY },
    );
}

const DOT: u32 = 12;
const NAME: [[u8; 7]; 7] = [
    [0x0E, 0x11, 0x10, 0x0E, 0x01, 0x11, 0x0E], // S
    [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11], // h
    [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E], // o
    [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12], // k
    [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F], // a
    [0x01, 0x01, 0x0D, 0x13, 0x11, 0x11, 0x0F], // d
    [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E], // o
];
const NAME_WIDTH: u32 = (7 * 6 - 1) * DOT;
const NAME_HEIGHT: u32 = 7 * DOT;

fn name(x: u32, y: u32, color: u32) {
    for (letter, lines) in (0..).zip(NAME) {
        for (row, line) in (0..).zip(lines) {
            for column in (0..5).filter(|column| line >> (4 - column) & 1 != 0) {
                let left = x + (letter * 6 + column) * DOT;
                rect(left, y + row * DOT, DOT, DOT, color);
            }
        }
    }
}

/// Dark, and nothing reads the picture any more. Fine to call when it is off.
pub fn stop(time: &mut Millis) {
    STARTED.store(false, Ordering::Relaxed);
    if !has_clock() {
        return;
    }
    set_light(0);
    write(LAYER, 0);
    write(LTDC_RELOAD, 1);
    time.pause(70); // two pictures
}

/// Backlight in percent.
pub fn set_light(percent: u32) {
    write(BACKLIGHT, percent.min(100) * (LIGHT_FULL / 100));
}

fn run(base: u32, steps: &[Step]) {
    for (register, clear, set) in steps {
        modify(base + register, *clear, *set);
    }
}

fn output(pin: u32) {
    modify(GPIOJ + 0x04, 1 << pin, 0);
    modify(GPIOJ + 0x0C, 0b11 << (pin * 2), 0);
    modify(GPIOJ, 0b11 << (pin * 2), 0b01 << (pin * 2));
}

/// PJ5 is the reset. PJ1 is low meanwhile, probably to choose the touch chip's address.
fn reset_panel(time: &mut Millis) {
    const SET: u32 = GPIOJ + 0x18;
    write(SET, 1 << (5 + 16));
    output(5);
    time.pause(100);
    write(SET, 1 << (1 + 16));
    output(1);
    time.pause(20);
    write(SET, 1 << 5);
    time.pause(100);
}

/// PJ6 is channel 2 of TIM8. Dark until [`set_light`].
fn prepare_backlight() {
    modify(RCC_APB2ENR, 0, 1 << 1);
    read(RCC_APB2ENR);
    run(TIM8, &TIM8_STEPS);
    modify(GPIOJ + 0x04, 1 << 6, 0);
    modify(GPIOJ + 0x08, 0b11 << 12, 0);
    modify(GPIOJ + 0x0C, 0b11 << 12, 0);
    modify(GPIOJ + 0x20, 0xF << 24, 3 << 24);
    modify(GPIOJ, 0b11 << 12, 0b10 << 12);
}

/// PLL3: crystal / 2 * 250 = 768 MHz. A 19th of that is the pixel clock, 0.07% slower than
/// stock's, and a 16th exactly the 48 MHz that the controller's USB port needs (#58), which
/// stock's settings can't give.
fn pixel_clock(time: &mut Millis) -> Result<(), &'static str> {
    const ERROR: &str = "the pixel clock doesn't start";
    modify(RCC_CR, PLL3_ON, 0);
    wait(time, RCC_CR, PLL3_READY, 0, ERROR)?;
    modify(RCC_PLLCKSELR, 0x3F << 20, 2 << 20);
    write(RCC_PLL3DIVR, 0x120F_06F9);
    modify(RCC_PLLCFGR, 0xF00, 0x400);
    write(RCC_PLL3FRACR, 0);
    modify(RCC_PLLCFGR, 0, 0x100 | 1 << 23 | 1 << 24);
    modify(RCC_CR, 0, PLL3_ON);
    wait(time, RCC_CR, PLL3_READY, PLL3_READY, ERROR)
}

/// DSI has its own PLL, also from the crystal: * 2 * 82.
fn dsi_clock(time: &mut Millis) -> Result<(), &'static str> {
    const PLL: u32 = DSI + 0x430;
    modify(PLL, 0, 1 << 24); // regulator
    wait(time, DSI_WRAPPER_STATUS, 1 << 12, 1 << 12, "no DSI power")?;
    modify(PLL, 0x0003_79FC, 0x948);
    modify(PLL, 0, 1);
    time.pause(2);
    wait(time, DSI_WRAPPER_STATUS, 1 << 8, 1 << 8, "no DSI clock")
}

fn wait(
    time: &mut Millis,
    register: u32,
    mask: u32,
    value: u32,
    error: &'static str,
) -> Result<(), &'static str> {
    if time.wait_for(register, mask, value) {
        Ok(())
    } else {
        Err(error)
    }
}

fn send(time: &mut Millis, command: &[u8]) -> Result<(), &'static str> {
    let kind = match command.len() {
        1 => 0x05,
        2 => 0x15,
        _ => 0x39,
    };
    let header = if kind == 0x39 {
        wait_for_queue(time)?;
        for part in command.chunks(4) {
            let mut word = [0; 4];
            word[..part.len()].copy_from_slice(part);
            write(DSI_DATA, u32::from_le_bytes(word));
        }
        (command.len() as u32) << 8
    } else {
        let parameter = command.get(1).copied().unwrap_or(0);
        u32::from(command[0]) << 8 | u32::from(parameter) << 16
    };
    packet(time, kind | header)?;
    time.pause(2);
    Ok(())
}

fn packet(time: &mut Millis, header: u32) -> Result<(), &'static str> {
    wait_for_queue(time)?;
    write(DSI_COMMAND, header);
    Ok(())
}

fn wait_for_queue(time: &mut Millis) -> Result<(), &'static str> {
    wait(time, DSI_COMMAND_STATUS, 1, 1, "panel commands get stuck")
}

fn panel_id(time: &mut Millis) -> Result<Option<[u8; 3]>, &'static str> {
    packet(time, 0x37 | 3 << 8)?; // answer with up to 3 bytes
    packet(time, 0x06 | 0x04 << 8)?;
    if !time.wait_for(DSI_COMMAND_STATUS, 1 << 4, 0) {
        return Ok(None);
    }
    let [first, second, third, _] = read(DSI_DATA).to_le_bytes();
    Ok(Some([first, second, third]))
}
