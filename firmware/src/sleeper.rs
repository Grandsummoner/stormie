//! The M4's own program in flash, in place of stock's: it goes to sleep, and when it is woken
//! with an address in the mailbox it goes there. second_core.rs does that.
//!
//! The chip starts it at every reset. The bootloader needs something at this place too, or it
//! takes the firmware as missing, and it shows the text behind the number at the end as the
//! firmware's version. Only in the build for flash.

use core::arch::global_asm;

/// Where the chip starts the M4.
pub const AT: u32 = 0x0810_0000;
/// Behind its vectors: that it is this program, and not stock's.
pub const MARK_AT: u32 = AT + 0x40;
pub const MARK: u32 = 0x4D34_534C;
/// In the mailbox: where to go. [`MARK`] while it sleeps and has nowhere to go.
pub const DOOR: u32 = 0x3003_FF30;

global_asm!(
    r#"
    .syntax unified
    .cpu cortex-m4
    .section .sleeper, "a"
    .balign 4
__sleeper:
    .word 0x30048000            @ never used
    .word 0x08100000 + (1f - __sleeper) + 1
    .rept 14
    .word 0x08100000 + (3f - __sleeper) + 1
    .endr
    .word 0x4D34534C            @ MARK
    .thumb
1:  cpsid i
    movw r4, #0xFF00            @ the mailbox
    movt r4, #0x3003
    movs r0, #0
    str r0, [r4]                @ our other program isn't alive
    movw r5, #0x534C            @ MARK, over what an earlier run left there
    movt r5, #0x4D34
    str r5, [r4, #0x30]         @ DOOR
    movw r1, #0xED00            @ SCB
    movt r1, #0xE000
    movs r2, #4
    str r2, [r1, #0x10]         @ SCR: sleep deeply
    dsb
    isb
2:  wfe
    ldr r3, [r4, #0x30]
    cmp r3, r5
    beq 2b
    str r0, [r1, #0x10]
    dsb
    isb
    bx r3
3:  b 3b
    .balign 4
    .word 0x02110701            @ what the bootloader looks for
"#
);

global_asm!(concat!(
    ".section .sleeper, \"a\"\n__version: .ascii \"Shokado ",
    env!("CARGO_PKG_VERSION"),
    "\"\n.space 32 - (. - __version)\n.balign 32\n.previous\n.cpu cortex-m7"
));
