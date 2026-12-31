//! Loading a build over USB into memory and starting it. Nothing here touches
//! flash: after a restart the loaded build is gone.
//!
//! | Memory              | Used for                                   |
//! |---------------------|--------------------------------------------|
//! | 24000000 - 2400EFFF | stack and data of whatever is running      |
//! | 2400F000 - 2400FFFF | the copy routine, and a note for the build |
//! | 24010000 - 2407FFFF | the loaded build                           |
//! | 00000000 - 0000FFFF | its code for the fast memory (ITCM)        |
//! | C1000000 - C108000F | a new build while it arrives, in the SDRAM |
//!
//! The picture is at the start of the SDRAM, see screen.rs.
//! So a loaded build can load the next one the same way.

use core::arch::global_asm;

use crate::clock::Millis;
use crate::crash;
use crate::mmio::{read, write};
use crate::{
    memory_protection, screen, second_core, sound, tick, usb, usb_audio, usb_host, watchdog,
};
use shokado_proto::{check_image, crc32, Parts, IMAGE_START, LOAD_MAX};

const COPY_ROUTINE: u32 = 0x2400_F000;
const NOTE: u32 = 0x2400_FFF8;
const NOTE_MAGIC: u32 = u32::from_le_bytes(*b"SHKN");
const ARRIVING: u32 = 0xC100_0000;
/// Says that the code for the fast memory is there: the build's checksum, changed by
/// `FAST_KEY`. Two words, as this memory checks itself in eights.
const FAST_NOTE: u32 = 0x2400_FFF0;
const FAST_KEY: u32 = u32::from_le_bytes(*b"FAST");

const SCB_CCR: u32 = 0xE000_ED14;
const DATA_CACHE_ON: u32 = 1 << 16;
const NO_DATA_TIMEOUT_MS: u32 = 3_000;

global_asm!(
    r#"
    .syntax unified
    .cpu cortex-m7
    .section .text.copy_and_start, "ax"
    .balign 4
    .global __copy_start
    .global __copy_end
__copy_start:           @ r0 from, r1 to, r2 number of words, r3 more for address 0
    mov r4, r1
1:  ldr r5, [r0], #4    @ not r3, which the second part needs
    str r5, [r1], #4
    subs r2, #1
    bne 1b
    cbz r3, 3f
    movs r1, #0         @ what follows is the code for the fast memory
2:  ldr r2, [r0], #4
    str r2, [r1], #4
    subs r3, #1
    bne 2b
3:  dsb
    movw r3, #0xEF50    @ ICIALLU: forget instructions seen before the copy
    movt r3, #0xE000
    movs r0, #0
    str r0, [r3]
    dsb
    isb
    ldr r3, [r4, #4]    @ the new build's reset vector
    bx r3
    .balign 4
__copy_end:
"#
);

extern "C" {
    static __copy_start: u32;
    static __copy_end: u32;
}

fn arriving(len: usize) -> &'static mut [u8] {
    assert!(len <= LOAD_MAX);
    // Outside everything the linker knows about, and only borrowed briefly.
    unsafe { core::slice::from_raw_parts_mut(ARRIVING as *mut u8, len) }
}

/// A build on its way in.
pub struct Load {
    len: usize,
    crc: u32,
    got: usize,
    last_data: u32,
}

impl Load {
    pub fn begin(len: u32, crc: u32, now: u32) -> Result<Self, &'static str> {
        let len = len as usize;
        if len == 0 || len > LOAD_MAX || !len.is_multiple_of(4) {
            return Err("wrong size");
        }
        // Screen start also starts the memory the build arrives in.
        if !screen::started() {
            return Err("the big memory is off, start it with: screen");
        }
        // The copy routine doesn't handle a data cache. Closing the groovebox turns it off.
        if read(SCB_CCR) & DATA_CACHE_ON != 0 {
            return Err("data cache is on");
        }
        for at in (0..len as u32).step_by(4) {
            write(ARRIVING + at, 0);
        }
        Ok(Self {
            len,
            crc,
            got: 0,
            last_data: now,
        })
    }

    /// Takes what it needs from `data` and returns how much that was.
    pub fn push(&mut self, data: &[u8], now: u32) -> usize {
        let n = data.len().min(self.len - self.got);
        arriving(self.len)[self.got..self.got + n].copy_from_slice(&data[..n]);
        self.got += n;
        self.last_data = now;
        n
    }

    pub fn complete(&self) -> bool {
        self.got == self.len
    }

    pub fn timed_out(&self, now: u32) -> bool {
        now.wrapping_sub(self.last_data) > NO_DATA_TIMEOUT_MS
    }

    /// Is it undamaged, and built to run from memory?
    pub fn check(&self) -> Result<Parts, &'static str> {
        let image = arriving(self.len);
        if !self.complete() || crc32(image) != self.crc {
            return Err("wrong checksum");
        }
        check_image(image)
    }

    /// Leave USB and start the new build. Call [`Load::check`] first.
    pub fn start(&self, time: &mut Millis) -> ! {
        // It was good, or we wouldn't be here.
        let parts = self.check().unwrap_or(Parts {
            ram: self.len,
            fast: 0,
        });
        tick::stop();
        usb_host::power_off();
        usb_audio::stop();
        usb::disconnect(time);
        sound::stop(time);
        second_core::rest(); // it runs code that is about to be replaced
        screen::stop(time); // the new build restarts the memory it reads from
        write(NOTE, NOTE_MAGIC);
        write(NOTE + 4, self.crc);
        if parts.fast > 0 {
            write(FAST_NOTE, self.crc ^ FAST_KEY);
            write(FAST_NOTE + 4, 0);
        }
        let (from, to) = (&raw const __copy_start, &raw const __copy_end);
        let words = (to as u32 - from as u32) / 4;
        for i in 0..words {
            write(COPY_ROUTINE + i * 4, read(from as u32 + i * 4));
        }
        // It takes over without a restart, which mustn't look like a hang to it.
        crash::leaving();
        // The new build locks the flash first thing, like every build. With the
        // memory protection still on, that would fault.
        memory_protection::off();
        watchdog::feed();
        unsafe {
            let copy_and_start: extern "C" fn(u32, u32, u32, u32) -> ! =
                core::mem::transmute((COPY_ROUTINE | 1) as *const ());
            let (ram, fast) = (parts.ram as u32 / 4, parts.fast as u32 / 4);
            copy_and_start(ARRIVING, IMAGE_START, ram, fast)
        }
    }
}

/// False if this build has code for the fast memory and it wasn't copied there, as when a
/// build from before there was such code loaded it. Must be asked before any of it is run.
pub fn fast_code_is_there() -> bool {
    extern "C" {
        static __itcm_start: u32;
        static __itcm_end: u32;
    }
    // Only their addresses are taken. The first 8 bytes are left empty.
    let len = &raw const __itcm_end as u32 - &raw const __itcm_start as u32;
    len <= 8 || running_build().is_some_and(|crc| read(FAST_NOTE) == crc ^ FAST_KEY)
}

/// The checksum of the running build if it was loaded over USB.
pub fn running_build() -> Option<u32> {
    (cfg!(feature = "ram") && read(NOTE) == NOTE_MAGIC).then(|| read(NOTE + 4))
}
