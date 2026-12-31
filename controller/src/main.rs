//! Our own bento2.bin. It runs on the bento's second chip, an STM32H750, and does what the
//! main chip can't reach itself: read the pads, knobs and buttons, and drive the lights. The
//! main chip asks for them and sends the lights over a wire between the two.
//!
//! One loop, and one interrupt, for the lights (lights.rs). A byte from the main chip has to be fetched within 170 us of its
//! arrival, so everything here is done in small pieces. What can be tested on a PC is in
//! `proto/src/second_chip.rs`.
//!
//! Two rules keep the way back to stock open. The chip's own flash, with its bootloader, is
//! locked before anything else (start.rs). And nothing may send commands to the QSPI chip,
//! from which this runs. protection.rs has the processor enforce both.

#![no_std]
#![no_main]

mod chip;
mod echo;
mod lights;
mod link;
mod protection;
mod record;
mod scan;
mod spi;
mod start;

use shokado_proto::controls::{parse_lights, reading, with_report};
use shokado_proto::second_chip::{Knobs, Pads};
use shokado_proto::sends::Settings;

use chip::Time;
use echo::Echo;
use link::Link;
use scan::{Buttons, Scan};

const UPDATE_US: u32 = 2000;

#[no_mangle]
extern "C" fn main() -> ! {
    // Nothing else takes them.
    let mut core = unsafe { cortex_m::Peripherals::steal() };
    chip::start_clocks();
    protection::start(&mut core);
    let mut time = Time::default();
    let mut scan = Scan::start(&mut time);
    let mut buttons = Buttons::start();
    buttons.ask();
    while !scan.ready() {
        scan.poll();
    }
    let (mut knobs, mut pads, mut pushes) = (Knobs::default(), Pads::default(), [0; 16]);
    for knob in 0..8 {
        knobs.update(knob, &scan.rounds);
    }
    let mut last = time.now();
    lights::start();
    let mut link = Link::start(reading(buttons.poll(), &knobs.angles(), &pushes));
    // After the link: whatever becomes of the sends, the controls have started.
    let mut echo = Echo::start();
    let mut press = 0;
    loop {
        chip::feed_watchdog();
        echo.poll();
        let now = time.now();
        scan.poll();
        let pressed = buttons.poll();
        if let Some(message) = link.poll() {
            let reply = reading(pressed, &knobs.angles(), &pushes);
            link.answer(match echo.report() {
                Some(report) => with_report(reply, report),
                None => reply,
            });
            if let Some(new) = parse_lights(&message) {
                let (lamps, pressing) = new;
                lights::show(lamps);
                press = pressing;
            } else if let Some(settings) = Settings::from_message(&message) {
                echo.set(settings);
            }
        }
        if now.wrapping_sub(last) >= UPDATE_US {
            last = now;
            buttons.ask();
            for knob in 0..8 {
                knobs.update(knob, &scan.rounds);
            }
            pads.read(scan.latest());
            for (pad, push) in pushes.iter_mut().enumerate() {
                *push = pads.update(pad, press);
            }
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { start::hang() }
}
