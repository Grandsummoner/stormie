//! Sends the lights their patterns, one every 0.25 ms. All of them take 8 ms. A pattern's
//! time is its brightness, so it has to be the same for each: any difference shimmers. So
//! a timer's interrupt does it, whatever the main loop is at. It is the only interrupt.

use core::ptr::addr_of_mut;

use shokado_proto::second_chip::{Lamps, PATTERNS};

use crate::chip::*;
use crate::spi::{Spi, IN_CHARGE, ONE_MHZ, ONLY_SEND};

const SPI1: Spi = Spi(0x4001_3000);
/// Low while a pattern goes out, and it shows once this is high.
const SHOW: Pin = Pin(1, 8);
/// High is dark, while it goes from one half of the lights to the other.
const DARK: Pin = Pin(3, 5);

const EACH_US: u32 = 250;
/// A pattern goes out this long before it shows. It takes 40 us.
const SENDING_US: u32 = 50;

const RCC_APB1LENR: u32 = 0x5802_44E8;
const TIM6: u32 = 0x4000_1000;
const CR1: u32 = TIM6;
const DIER: u32 = TIM6 + 0x0C;
const SR: u32 = TIM6 + 0x10;
const EGR: u32 = TIM6 + 0x14;
const PSC: u32 = TIM6 + 0x28;
const ARR: u32 = TIM6 + 0x2C;
const TIM6_CLOCK: u32 = 1 << 4;
/// Its place among the chip's interrupts (start.rs).
const TIM6_INTERRUPT: u32 = 54;

/// What is switched off and forgotten of the interrupts, whatever the bootloader left.
const NVIC_ICER: u32 = 0xE000_E180;
const NVIC_ICPR: u32 = 0xE000_E280;
const NVIC_ISER: u32 = 0xE000_E100;
const SCB_ICSR: u32 = 0xE000_ED04;

struct Lights {
    lamps: Lamps,
    pattern: u8,
    sending: bool,
}

/// The interrupt's, and [`show`]'s with the interrupt held off.
static mut LIGHTS: Lights = Lights {
    lamps: Lamps::DARK,
    pattern: 0,
    sending: false,
};

pub fn start() {
    DARK.output(true);
    SHOW.output(false);
    Pin(6, 11).function(5);
    Pin(1, 5).function(5);
    SPI1.set_up(ONE_MHZ, IN_CHARGE | ONLY_SEND);

    modify(RCC_APB1LENR, 0, TIM6_CLOCK);
    read(RCC_APB1LENR);
    write(CR1, 1 << 2); // only an overflow interrupts
    write(PSC, 199); // 200 MHz to 1 us
    write(ARR, EACH_US - 1);
    write(EGR, 1); // take the prescaler now
    write(SR, 0);
    write(DIER, 1);
    for n in 0..5 {
        write(NVIC_ICER + n * 4, !0);
        write(NVIC_ICPR + n * 4, !0);
    }
    write(SCB_ICSR, 1 << 27 | 1 << 25); // nor the processor's own two
    write(
        NVIC_ISER + TIM6_INTERRUPT / 32 * 4,
        1 << (TIM6_INTERRUPT % 32),
    );
    write(CR1, 1 << 2 | 1);
    // Safe: the only interrupt that is on has its handler, and its data is ready.
    unsafe { cortex_m::interrupt::enable() };
}

/// What the lights show from now on.
pub fn show(lamps: Lamps) {
    cortex_m::interrupt::free(|_| {
        // Safe: the interrupt, the only other user, is held off.
        unsafe { (*addr_of_mut!(LIGHTS)).lamps = lamps };
    });
}

/// The timer's interrupt: it sends a pattern, and a moment later shows it.
#[no_mangle]
extern "C" fn lights_tick() {
    write(SR, 0);
    // Safe: nothing else uses it while this runs.
    unsafe { (*addr_of_mut!(LIGHTS)).tick() };
    cortex_m::asm::dsb();
}

impl Lights {
    fn tick(&mut self) {
        if self.sending {
            if !SPI1.ended() {
                return;
            }
            SPI1.stop();
            SHOW.set(true);
            DARK.set(false);
            write(ARR, EACH_US - SENDING_US - 1);
        } else {
            if self.pattern.is_multiple_of(PATTERNS / 2) {
                DARK.set(true);
            }
            SHOW.set(false);
            SPI1.start(&self.lamps.pattern(self.pattern));
            self.pattern = (self.pattern + 1) % PATTERNS;
            write(ARR, SENDING_US - 1);
        }
        self.sending = !self.sending;
    }
}
