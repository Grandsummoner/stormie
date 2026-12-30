//! The first instructions we run.
//!
//! Stock's M7 app jumps here, before it has locked the flash and without setting
//! our stack pointer. A build loaded over USB starts the same way, from load.rs. So, in this order: interrupts off, stack, lock the flash,
//! start the watchdog, then set up memory for Rust.

use core::arch::global_asm;

global_asm!(
    r#"
    .syntax unified
    .cpu cortex-m7

    .section .vectors, "a"
    .word __stack_top
    .word Reset
    .rept 68            @ 14 system exceptions and interrupts 0 to 53
    .word fault
    .endr
    .word usb_audio_tick  @ interrupt 54, TIM6: our only one (usb_audio.rs)
    .rept 95            @ interrupts 55 to 149
    .word fault
    .endr

    .section .text.reset, "ax"
    .global Reset
    .type Reset, %function
    .thumb_func
Reset:
    cpsid i
    ldr r0, =__stack_top
    movs r1, #0
    msr CONTROL, r1     @ privileged, main stack
    isb
    msr MSP, r0

    @ Lock the flash until the next reset, the same way stock does it: set the
    @ lock bits, then write a wrong key to each key register. The wrong key
    @ raises a bus fault, which FAULTMASK holds back so we can discard it.
    ldr r3, =0x52002000 @ FLASH
    ldr r2, =0xE000ED00 @ SCB
    ldr r1, [r3, #0x0C] @ CR1
    orr r1, #1
    str r1, [r3, #0x0C]
    ldr r1, [r3, #0x10C] @ CR2
    orr r1, #1
    str r1, [r3, #0x10C]
    ldr r1, [r3, #0x18] @ OPTCR
    orr r1, #1
    str r1, [r3, #0x18]
    movs r0, #1
    msr FAULTMASK, r0
    ldr r1, [r2, #0x24] @ SHCSR
    orr r1, #0x20000    @ BUSFAULTENA
    str r1, [r2, #0x24]
    dsb
    isb
    movs r0, #0
    str r0, [r3, #0x04] @ KEYR1
    str r0, [r3, #0x104] @ KEYR2
    str r0, [r3, #0x08] @ OPTKEYR
    dsb
    isb
    ldr r1, [r2, #0x24]
    bic r1, #0x24000    @ drop the pending bus fault, disable BUSFAULTENA
    str r1, [r2, #0x24]
    mov r1, #0xFF00
    str r1, [r2, #0x28] @ clear the bus fault status
    dsb
    isb
    msr FAULTMASK, r0

    @ Not locked? Then we don't run.
    ldr r1, [r3, #0x0C]
    ldr r0, [r3, #0x10C]
    ands r1, r0
    ldr r0, [r3, #0x18]
    ands r1, r0
    lsls r1, #31
    beq restart

    @ Start the watchdog. It can't be stopped, and it uses its own clock.
    @ Until watchdog::init() sets the real time, it fires after about 0.5 s.
    ldr r1, =0x58004800 @ IWDG1
    movw r0, #0xCCCC
    str r0, [r1]

    @ Leave stock's settings behind.
    movs r0, #0
    str r0, [r2, #0x10] @ SCR: no deep sleep
    str r0, [r2, #0x94] @ MPU off, memory_protection::init() sets it up
    ldr r1, =__vectors
    str r1, [r2, #0x08] @ VTOR
    ldr r1, [r2, #0x88] @ CPACR: FPU on
    orr r1, #0xF00000
    str r1, [r2, #0x88]
    dsb
    isb

    ldr r0, =__data_start
    ldr r1, =__data_end
    ldr r2, =__data_load
1:  cmp r0, r1
    beq 2f
    ldr r3, [r2], #4
    str r3, [r0], #4
    b 1b
2:  ldr r0, =__bss_start
    ldr r1, =__bss_end
    movs r3, #0
3:  cmp r0, r1
    beq 4f
    str r3, [r0], #4
    b 3b
4:  bl main
    b restart
    .size Reset, . - Reset

    @ Every fault and unexpected interrupt comes here. Keep the number of the
    @ exception and where it was for the next start (crash.rs), then restart.
    @ Uses no stack, and only reads it if it points into our RAM.
    .global fault
    .type fault, %function
    .thumb_func
fault:
    cpsid i
    mrs r1, IPSR
    movs r2, #0
    mrs r3, MSP
    ldr r0, =0x24000000
    cmp r3, r0
    blo 6f
    ldr r0, =0x2400F000 - 32
    cmp r3, r0
    bls 7f
6:  ldr r0, =0x20000000
    cmp r3, r0
    blo 8f
    ldr r0, =0x20020000 - 32
    cmp r3, r0
    bhi 8f
7:  ldr r2, [r3, #24]   @ the stacked program counter
8:  @ A fault switches the memory protection off, so the record would stay in the data
    @ cache and be lost with the restart. Turn that off; what it holds isn't needed.
    ldr r0, =0xE000ED14 @ CCR
    ldr r3, [r0]
    bic r3, #0x10000    @ DC
    dsb
    str r3, [r0]
    dsb
    isb
    ldr r0, =0x38000000
    ldr r3, =0x53484B46 @ crash::FAULT
    str r3, [r0]
    str r1, [r0, #4]
    str r2, [r0, #8]
    eors r3, r1
    eors r3, r2
    str r3, [r0, #12]
    dsb
    b restart
    .size fault, . - fault

    @ Every fault and panic ends here: reset the whole
    @ chip. Stock already set the backup register to "normal boot", so the bento
    @ comes back up in stock. Uses no stack, which may be what is broken.
    .global restart
    .type restart, %function
    .thumb_func
restart:
    cpsid i
    @ A restart that was asked for: don't have it taken for a hang (crash.rs).
    @ What a panic or a fault has written stays.
    ldr r0, =0x38000000
    ldr r1, [r0]
    ldr r2, =0x53484B41 @ crash::ALIVE
    cmp r1, r2
    bne 9f
    movs r1, #0
    str r1, [r0]
    dsb
9:  ldr r0, =0xE000ED0C @ AIRCR
    ldr r1, =0x05FA0004 @ SYSRESETREQ
    dsb
    str r1, [r0]
    dsb
5:  b 5b
    .size restart, . - restart
    .ltorg
"#
);

extern "C" {
    /// Reset the whole chip.
    pub fn restart() -> !;
}
