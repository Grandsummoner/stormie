//! Mouse and keyboard, standing in for fingers.

use minifb::{Key, MouseButton, MouseMode, Window};
use shokado_proto::ui::{Ui, HEIGHT};

use crate::machine::Machine;
use crate::panel::{self, Panel};

/// Keys of the pads, the top row first.
const PADS: [Key; 16] = [
    Key::Q,
    Key::W,
    Key::E,
    Key::R,
    Key::T,
    Key::Y,
    Key::U,
    Key::I,
    Key::A,
    Key::S,
    Key::D,
    Key::F,
    Key::G,
    Key::H,
    Key::J,
    Key::K,
];
/// Keys of the buttons, in the bento's order.
const BUTTONS: [Key; 16] = [
    Key::Left,
    Key::Up,
    Key::F1,
    Key::F4,
    Key::F6,
    Key::F7,
    Key::F8,
    Key::F9,
    Key::Down,
    Key::Right,
    Key::F2,
    Key::F3,
    Key::F5,
    Key::Enter,
    Key::Backspace,
    Key::Space,
];
/// How far down the knob drawer reaches.
const DRAWER: i32 = 80;
/// Mouse travel for one step of a knob.
const DRAG: i32 = 6;

/// What the left mouse button holds.
#[derive(Clone, Copy)]
enum Grip {
    Nothing,
    Pad(usize),
    Button(usize),
    /// The knob, and where the last step was taken.
    Knob(usize, i32),
    Screen,
}

pub struct Hands {
    pads: [bool; 16],
    buttons: [bool; 16],
    /// Buttons held down by a right click.
    stuck: [bool; 16],
    grip: Grip,
    /// A finger left on the screen by a right click.
    resting: bool,
    pad_velocity: u8,
    was_down: (bool, bool),
}

impl Default for Hands {
    fn default() -> Self {
        Self {
            pads: [false; 16],
            buttons: [false; 16],
            stuck: [false; 16],
            grip: Grip::Nothing,
            resting: false,
            pad_velocity: 100,
            was_down: (false, false),
        }
    }
}

/// The knob whose box on the screen, or circle above it, is at this place.
fn knob_at(x: i32, y: i32, ui: &Ui) -> Option<usize> {
    let on_screen = y - panel::SCREEN_AT as i32;
    if ui.drawer_open() && (0..DRAWER).contains(&on_screen) {
        return usize::try_from(x / 160).ok().filter(|knob| *knob < 8);
    }
    (0..8).find(|knob| panel::knob_area(*knob).holds(x, y))
}

fn turn(knob: usize, steps: i32, ui: &mut Ui, machine: &mut Machine, panel: &mut Panel) {
    panel.turned[knob] += steps;
    ui.knob(knob, steps, &mut machine.studio());
}

impl Hands {
    fn click(&mut self, x: i32, y: i32, ui: &mut Ui, machine: &mut Machine) {
        if let Some(knob) = knob_at(x, y, ui) {
            self.grip = Grip::Knob(knob, y);
        } else if (0..HEIGHT as i32).contains(&(y - panel::SCREEN_AT as i32)) {
            ui.touch_down(x, y - panel::SCREEN_AT as i32, &mut machine.studio());
            self.grip = Grip::Screen;
        } else if let Some(pad) = (0..16).find(|pad| panel::pad_area(*pad).holds(x, y)) {
            let area = panel::pad_area(pad);
            // The lower on the pad, the harder.
            self.pad_velocity = (30 + (y - area.y) * 97 / area.high) as u8;
            self.grip = Grip::Pad(pad);
        } else if let Some(button) = (0..16).find(|n| panel::button_area(*n).holds(x, y)) {
            self.grip = Grip::Button(button);
        }
    }

    fn mouse(&mut self, window: &Window, ui: &mut Ui, machine: &mut Machine, panel: &mut Panel) {
        let Some((x, y)) = window.get_mouse_pos(MouseMode::Clamp) else {
            return;
        };
        let (x, y) = (x as i32, y as i32);
        let down = (
            window.get_mouse_down(MouseButton::Left),
            window.get_mouse_down(MouseButton::Right),
        );
        if down.0 && !self.was_down.0 {
            self.click(x, y, ui, machine);
        }
        if !down.0 {
            if matches!(self.grip, Grip::Screen) {
                ui.touch_up(&mut machine.studio());
            }
            self.grip = Grip::Nothing;
        }
        if down.1 && !self.was_down.1 {
            if let Some(button) = (0..16).find(|n| panel::button_area(*n).holds(x, y)) {
                self.stuck[button] = !self.stuck[button];
            }
            self.right_on_screen(x, y - panel::SCREEN_AT as i32, ui, machine);
        }
        self.was_down = down;
        if matches!(self.grip, Grip::Screen) {
            ui.touch_move(x, y - panel::SCREEN_AT as i32, &mut machine.studio());
        }
        if let Grip::Knob(knob, from) = self.grip {
            let steps = (from - y) / DRAG;
            if steps != 0 {
                self.grip = Grip::Knob(knob, from - steps * DRAG);
                turn(knob, steps, ui, machine, panel);
            }
        }
        if let Some((_, wheel)) = window.get_scroll_wheel() {
            if let Some(knob) = knob_at(x, y, ui).filter(|_| wheel != 0.0) {
                turn(knob, wheel.signum() as i32, ui, machine, panel);
            }
        }
    }

    /// A right click on the screen leaves a finger there, and the next one lifts it.
    fn right_on_screen(&mut self, x: i32, y: i32, ui: &mut Ui, machine: &mut Machine) {
        if !(0..HEIGHT as i32).contains(&y) {
            return;
        }
        if self.resting {
            ui.touch_up(&mut machine.studio());
        } else {
            ui.touch_down(x, y, &mut machine.studio());
        }
        self.resting = !self.resting;
    }

    /// Pass on what changed since the last time.
    pub fn apply(
        &mut self,
        window: &Window,
        ui: &mut Ui,
        machine: &mut Machine,
        panel: &mut Panel,
    ) {
        self.mouse(window, ui, machine, panel);
        for (button, key) in BUTTONS.into_iter().enumerate() {
            let held = matches!(self.grip, Grip::Button(held) if held == button);
            let down = window.is_key_down(key) || held || self.stuck[button];
            if down != self.buttons[button] {
                self.buttons[button] = down;
                ui.button(button, down, &mut machine.studio());
            }
        }
        for (pad, key) in PADS.into_iter().enumerate() {
            let held = matches!(self.grip, Grip::Pad(held) if held == pad);
            let down = window.is_key_down(key) || held;
            if down != self.pads[pad] {
                self.pads[pad] = down;
                let velocity = if held { self.pad_velocity } else { 100 };
                ui.pad(pad, if down { velocity } else { 0 }, &mut machine.studio());
            }
        }
        // Escape lets go of everything a right click holds.
        if window.is_key_down(Key::Escape) {
            self.stuck = [false; 16];
            if self.resting {
                self.resting = false;
                ui.touch_up(&mut machine.studio());
            }
        }
    }
}
