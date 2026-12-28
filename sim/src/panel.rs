//! The knobs above the screen, and the buttons and pads under it, placed as on the bento.

use shokado_proto::ui::canvas::*;
use shokado_proto::ui::{buttons, Lit, HEIGHT};

/// Where the screen starts: the knobs are above it.
pub const SCREEN_AT: usize = 80;
/// The height of the knobs, buttons and pads together.
pub const HIGH: usize = 320;
/// Where the buttons start.
const BUTTONS_AT: i32 = (SCREEN_AT + HEIGHT) as i32 + 8;

/// The key of each pad, button and knob.
pub const PAD_KEYS: [&str; 16] = [
    "Q", "W", "E", "R", "T", "Y", "U", "I", "A", "S", "D", "F", "G", "H", "J", "K",
];
pub const BUTTON_KEYS: [&str; 16] = [
    "Left",
    "Up",
    "F1",
    "F4",
    "F6",
    "F7",
    "F8",
    "F9",
    "Down",
    "Right",
    "F2",
    "F3",
    "F5",
    "Enter",
    "Backspace",
    "Space",
];

pub fn knob_area(knob: usize) -> Rect {
    Rect::new(knob as i32 * 160 + 52, 12, 56, 56)
}

pub fn pad_area(pad: usize) -> Rect {
    let (column, row) = ((pad % 8) as i32, (pad / 8) as i32);
    Rect::new(column * 160 + 8, BUTTONS_AT + 104 + row * 64, 144, 60)
}

/// The arrows are a group on the left: Left, Up over Down, Right. Then the pages.
pub fn button_area(button: usize) -> Rect {
    let (column, row) = ((button % 8) as i32, (button / 8) as i32);
    let y = BUTTONS_AT + row * 48;
    match button {
        buttons::LEFT => Rect::new(8, BUTTONS_AT, 88, 92),
        buttons::UP | buttons::DOWN => Rect::new(104, y, 88, 44),
        buttons::RIGHT => Rect::new(200, BUTTONS_AT, 88, 92),
        _ => Rect::new(296 + (column - 2) * 164, y, 156, 44),
    }
}

#[derive(Default)]
pub struct Panel {
    /// How far each knob was turned, only to draw its mark.
    pub turned: [i32; 8],
}

fn circle(canvas: &mut Canvas, middle: (i32, i32), radius: i32, color: u16) {
    for dy in -radius..=radius {
        let half = f64::from(radius * radius - dy * dy).sqrt() as i32;
        let line = Rect::new(middle.0 - half, middle.1 + dy, 2 * half + 1, 1);
        canvas.fill(line, color);
    }
}

impl Panel {
    pub fn draw(&self, canvas: &mut Canvas, lit: &Lit) {
        let case = rgb(0x0030_3236);
        canvas.fill(Rect::new(0, 0, 1280, SCREEN_AT as i32), case);
        let below = (SCREEN_AT + HEIGHT) as i32;
        canvas.fill(Rect::new(0, below, 1280, (HIGH - SCREEN_AT) as i32), case);
        for (knob, turned) in self.turned.iter().enumerate() {
            let middle = knob_area(knob).middle();
            circle(canvas, middle, 27, BACKGROUND);
            let angle = f64::from(*turned) * 0.2;
            let (sin, cos) = angle.sin_cos();
            let mark = (
                middle.0 + (sin * 18.0) as i32,
                middle.1 - (cos * 18.0) as i32,
            );
            circle(canvas, mark, 4, TEXT);
        }
        for (pad, color) in lit.pads.iter().enumerate() {
            let area = pad_area(pad);
            let fill = if *color == 0 { BACKGROUND } else { *color };
            canvas.round(area, 8, fill);
            let ink = if *color != 0 { INK } else { DIM };
            let at = Rect::new(area.x + 8, area.y + 4, 40, 20);
            canvas.text(at, PAD_KEYS[pad], Face::M17, ink, Align::Left);
        }
        for (button, on) in lit.buttons.iter().enumerate() {
            let area = button_area(button);
            canvas.round(area, 8, if *on { WHITE } else { PANEL });
            let ink = if *on { INK } else { TEXT };
            let arrow = matches!(
                button,
                buttons::LEFT | buttons::UP | buttons::DOWN | buttons::RIGHT
            );
            if arrow {
                canvas.text(area, buttons::NAMES[button], Face::M17, ink, Align::Center);
                continue;
            }
            let inner = Rect::new(area.x + 8, area.y, area.wide - 16, area.high);
            canvas.text(inner, buttons::NAMES[button], Face::M17, ink, Align::Left);
            let hint = if *on { INK } else { DIM };
            canvas.text(inner, BUTTON_KEYS[button], Face::M17, hint, Align::Right);
        }
    }
}
