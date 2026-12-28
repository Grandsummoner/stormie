//! What tools/patch_controller.py adds to the end of stock's bento2.bin. It runs on the
//! second chip. Two things, nothing else:
//!
//! - lock that chip's flash before stock's first instruction, and never write it
//! - answer a question from the main chip with 32 bytes of the second chip's flash, or of
//!   its flash controller's registers, so we can read its bootloader
//!
//! Stock's main chip never asks, so for stock nothing changes. The messages are described in
//! proto/src/controls.rs. Not part of the Cargo workspace: the tool compiles this file.

#![no_std]

use core::arch::global_asm;

global_asm!(
    r#"
    .syntax unified
    .cpu cortex-m7
    .thumb
    .section .text.patch, "ax"

    b.w boot            @ +0: the new reset vector
    b.w answer          @ +4: called where stock fills its reply

    @ Lock the flash until the next reset, as our firmware does in start.rs, then start
    @ stock. Everything is inside FAULTMASK: the wrong keys raise a bus fault on purpose,
    @ and a write to an already locked register must not end up in a handler. Uses no stack.
boot:
    ldr r3, =0x52002000 @ FLASH
    ldr r2, =0xE000ED00 @ SCB
    movs r0, #1
    msr FAULTMASK, r0
    ldr r1, [r2, #0x14] @ CCR
    orr r1, r1, #0x100  @ BFHFNMIGN
    str r1, [r2, #0x14]
    ldr r1, [r2, #0x24] @ SHCSR
    orr r1, r1, #0x20000    @ BUSFAULTENA
    str r1, [r2, #0x24]
    dsb
    isb
    ldr r1, [r3, #0x0C] @ CR1
    orr r1, r1, #1
    str r1, [r3, #0x0C]
    ldr r1, [r3, #0x18] @ OPTCR
    orr r1, r1, #1
    str r1, [r3, #0x18]
    movs r0, #0
    str r0, [r3, #0x04] @ KEYR1
    str r0, [r3, #0x08] @ OPTKEYR
    dsb
    isb
    ldr r1, [r2, #0x24]
    bic r1, r1, #0x24000    @ drop the pending bus fault, disable BUSFAULTENA
    str r1, [r2, #0x24]
    mov r1, #0xFF00
    str r1, [r2, #0x28] @ clear the bus fault status
    ldr r1, [r2, #0x14]
    bic r1, r1, #0x100
    str r1, [r2, #0x14]
    dsb
    isb
    msr FAULTMASK, r0
    ldr r0, =0x900003c3 @ stock's reset handler
    bx r0

    @ r0 = stock's state. At +0x54 is the last message from the main chip and at +0xa4 the
    @ reply, both with their 72 bytes at +8.
answer:
    push {r4, r5, r6, lr}
    mov r4, r0
    ldr r3, =0x90001ded @ stock fills the reply first
    blx r3
    add r1, r4, #0x5c   @ the message that came
    add r2, r4, #0xac   @ the reply
    movs r0, #0
    str r0, [r2, #60]   @ stock leaves these 8 bytes 0, and so do we unless asked
    str r0, [r2, #64]
    ldrh r0, [r1]
    movw r3, #0x5A01    @ our question
    cmp r0, r3
    bne 9f
    ldr r3, [r1, #8]    @ the address
    tst r3, #31
    bne 9f
    ldr r0, =0x08000000 @ the 128 KB of flash
    subs r0, r3, r0
    cmp r0, #0x20000
    blo 1f
    ldr r0, =0x52002000 @ or the flash controller, which says how it is protected
    subs r0, r3, r0
    cmp r0, #0x100
    bhs 9f

    @ Read with bus faults held back: a protected place must not stop the chip.
1:  sub sp, #32
    ldr r4, =0xE000ED00
    ldr r5, [r4, #0x14]
    orr r0, r5, #0x100
    str r0, [r4, #0x14]
    movs r0, #1
    msr FAULTMASK, r0
    dsb
    isb
    mov r0, #0xFF00
    str r0, [r4, #0x28]
    movs r0, #0
2:  ldr r6, [r3, r0]
    str r6, [sp, r0]
    adds r0, #4
    cmp r0, #32
    bne 2b
    dsb
    ldr r6, [r4, #0x28]
    and r6, r6, #0xFF00 @ did the chip refuse?
    str r6, [r4, #0x28]
    ldr r0, [r4, #0x24]
    bic r0, r0, #0x4000 @ drop a pending bus fault
    str r0, [r4, #0x24]
    dsb
    movs r0, #0
    msr FAULTMASK, r0
    isb
    str r5, [r4, #0x14]

    str r3, [r2, #60]   @ which address this is
    ldr r0, =0x52440001 @ read
    cbz r6, 3f
    ldr r0, =0x52440002 @ refused
3:  str r0, [r2, #64]
    add r5, r2, #26     @ where the pads are in a normal reply
    movs r0, #0
4:  ldrh r3, [sp, r0]
    strh r3, [r5, r0]
    adds r0, #2
    cmp r0, #32
    bne 4b
    add sp, #32
9:  pop {r4, r5, r6, pc}
    .ltorg
"#,
    options(raw)
);
