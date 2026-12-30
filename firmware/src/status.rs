//! What the screen shows while nothing else uses it: that we are ready, and the battery.

use core::fmt::Write;

use shokado_proto::charger::percent;
use shokado_proto::crash::Why;
use shokado_proto::ui::canvas::{Align, Canvas, Face, Rect, AMBER, BACKGROUND, DIM, GREEN, TEXT};

use crate::charger::Battery;
use crate::mmio::{write, write16};
use crate::screen;

/// The box is drawn into the fast memory next to the processor (DTCM), then copied.
const BOX: u32 = 0x2000_0000;
const WIDE: usize = 640;
const HIGH: usize = 100;
/// The top of a box in the middle of the screen.
const MIDDLE: i32 = (screen::HEIGHT as i32 - HIGH as i32) / 2;

struct Line<const ROOM: usize = 64> {
    bytes: [u8; ROOM],
    len: usize,
}

impl<const ROOM: usize> Line<ROOM> {
    fn text(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl<const ROOM: usize> Write for Line<ROOM> {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        let end = self.len + text.len();
        let to = self.bytes.get_mut(self.len..end).ok_or(core::fmt::Error)?;
        to.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// The whole screen, dark, then the box, and how to go on: the groovebox doesn't start by
/// itself.
pub fn show(battery: Option<Battery>, last_restart: Option<Why>) {
    screen::rect(0, 0, screen::WIDTH, screen::HEIGHT, 0); // like the boxes
    update(battery, last_restart);
    show_hint();
}

/// Under the box: how to go on from here.
fn show_hint() {
    in_box(screen::HEIGHT as i32 - 100, |canvas| {
        let words = "Press Play to start. A computer can load builds over USB.";
        let line = Rect::new(0, 0, WIDE as i32, 30);
        canvas.text(line, words, Face::S22, TEXT, Align::Center);
    });
}

/// What the screen shows in microSD mode (#103), and why there is no card if there isn't.
pub fn card_mode(trouble: Option<&str>) {
    screen::rect(0, 0, screen::WIDTH, screen::HEIGHT, 0);
    in_box(MIDDLE, |canvas| {
        let line = |y| Rect::new(0, y, WIDE as i32, 30);
        let (title, ink, words) = match trouble {
            None => ("microSD mode", TEXT, "The card is with the computer."),
            Some(why) => ("No card", AMBER, why),
        };
        canvas.text(line(0), title, Face::B31, ink, Align::Center);
        canvas.text(line(36), words, Face::S22, TEXT, Align::Center);
        let back = match trouble {
            None => "Eject it there first, then press Left.",
            Some(_) => "Press Left to go back.",
        };
        canvas.text(line(68), back, Face::S22, DIM, Align::Center);
    });
    screen::set_light(50);
}

/// Only the box.
pub fn update(battery: Option<Battery>, last_restart: Option<Why>) {
    let mut line = Line {
        bytes: [0; 64],
        len: 0,
    };
    let mut crash = Line {
        bytes: [0; 96],
        len: 0,
    };
    if let Some(why) = last_restart {
        let _ = write!(crash, "Last time it {why}");
    }
    let _ = match battery {
        None => write!(line, "Ready"),
        Some(Battery {
            millivolts,
            charging,
        }) => write!(
            line,
            "Ready. Battery {}%, {}.{:02} V{}",
            percent(millivolts, charging),
            millivolts / 1000,
            millivolts % 1000 / 10,
            if charging { ", charging" } else { "" }
        ),
    };
    let text = line.text();
    let crash = crash.text();
    // With something to say about the last restart, the lines move together.
    let (tall, second) = if crash.is_empty() { (52, 60) } else { (44, 44) };
    in_box(MIDDLE, |canvas| {
        let name = Rect::new(0, 0, WIDE as i32, tall);
        canvas.text(name, "Shokado", Face::B41, TEXT, Align::Center);
        let below = Rect::new(0, second, WIDE as i32, 28);
        canvas.text(below, text, Face::S22, DIM, Align::Center);
        let lowest = Rect::new(0, 74, WIDE as i32, 26);
        canvas.text(lowest, crash, Face::S19, AMBER, Align::Center);
    });
}

/// The whole screen, black, then a battery filled as far as it is charged.
pub fn show_charging(battery: Option<Battery>) {
    screen::rect(0, 0, screen::WIDTH, screen::HEIGHT, 0);
    let mut line = Line {
        bytes: [0; 64],
        len: 0,
    };
    let full = battery.map_or(0, |battery| percent(battery.millivolts, battery.charging));
    let _ = match battery {
        None => write!(line, "Battery not known"),
        Some(Battery { charging: true, .. }) => write!(line, "{full}%, charging"),
        // This picture only comes with USB power, so not charging at 100 is done.
        Some(_) if full == 100 => write!(line, "Battery full"),
        Some(_) => write!(line, "{full}%"),
    };
    let text = line.text();
    in_box(MIDDLE, |canvas| {
        canvas.outline(Rect::new(220, 0, 192, 64), 8, TEXT, 4);
        canvas.fill(Rect::new(412, 18, 10, 28), TEXT);
        canvas.fill(Rect::new(230, 10, 172 * full as i32 / 100, 44), GREEN);
        let below = Rect::new(0, 70, WIDE as i32, 30);
        canvas.text(below, text, Face::S22, DIM, Align::Center);
    });
}

/// Draw a box whose top is this far down.
fn in_box(top: i32, draw: impl FnOnce(&mut Canvas)) {
    // The memory checks what it holds against what was written, so write all of it in
    // whole words first.
    for at in (0..WIDE * HIGH * 2).step_by(4) {
        write(BOX + at as u32, 0);
    }
    // Safe: only this function uses the memory, and it isn't entered twice.
    let pixels = unsafe { core::slice::from_raw_parts_mut(BOX as *mut u16, WIDE * HIGH) };
    let mut canvas = Canvas::new(pixels, WIDE, HIGH);
    canvas.fill(Rect::new(0, 0, WIDE as i32, HIGH as i32), BACKGROUND);
    draw(&mut canvas);
    let left = (screen::WIDTH - WIDE as u32) / 2;
    for x in 0..WIDE {
        let column = screen::column(left + x as u32) + top as u32 * 2;
        for y in 0..HIGH {
            write16(column + y as u32 * 2, pixels[y * WIDE + x]);
        }
    }
}
