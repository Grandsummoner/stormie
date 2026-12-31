//! The first instructions. The chip's bootloader jumps here, with its clocks still running.
//!
//! Its own flash holds that bootloader, and installing a bento2.bin depends on it. So the
//! first thing is to lock the flash until the next reset, and without that we don't run.

use core::arch::global_asm;

global_asm!(
    r#"
    .syntax unified
    .cpu cortex-m7

    .section .vectors, "a"
    .word __stack_top
    .word Reset
    .word hang          @ NMI
    .rept 4
    .word fault         @ hard, memory, bus and usage faults
    .endr
    .rept 63
    .word hang
    .endr
    .word lights_tick   @ TIM6 (lights.rs)
    .rept 95
    .word hang
    .endr

    .section .text.reset, "ax"
    .global Reset
    .type Reset, %function
    .thumb_func
Reset:
    cpsid i
    @ Set the lock bits, then write a wrong key to both key registers. That raises a bus
    @ fault on purpose, and FAULTMASK holds it back.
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

    ldr r1, [r3, #0x0C]
    ldr r0, [r3, #0x18]
    ands r1, r0
    lsls r1, #31
    beq hang

    movs r0, #0
    msr CONTROL, r0     @ privileged, main stack
    isb
    ldr r1, =__stack_top
    msr MSP, r1
    str r0, [r2, #0x10] @ SCR: no deep sleep
    str r0, [r2, #0x94] @ memory protection off, protection.rs sets it up
    ldr r1, =__vectors
    str r1, [r2, #0x08] @ VTOR
    ldr r1, [r2, #0x88] @ CPACR: FPU on
    orr r1, #0xF00000
    str r1, [r2, #0x88]
    dsb
    isb
    msr FAULTMASK, r0

    @ The watchdog. It can't be stopped, and uses its own clock: about 0.5 s, which the
    @ main loop has to beat. A restart goes through the bootloader and back here.
    ldr r1, =0x58004800 @ IWDG1
    movw r0, #0xCCCC
    str r0, [r1]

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
    b hang
    .size Reset, . - Reset

    @ A fault is noted for the main chip to be told (record.rs): the processor's word for
    @ it, and where it was.
    .type fault, %function
    .thumb_func
fault:
    cpsid i
    mrs r0, msp
    ldr r1, [r0, #24]   @ the place
    ldr r2, =0x38000010
    ldr r3, =0xE000ED28 @ CFSR
    ldr r3, [r3]
    str r3, [r2]
    str r1, [r2, #4]
    dsb
    b hang
    .size fault, . - fault

    @ Every fault ends here, until the watchdog restarts the chip.
    .global hang
    .type hang, %function
    .thumb_func
hang:
    cpsid i
    b hang
    .size hang, . - hang
    .ltorg
"#
);

extern "C" {
    pub fn hang() -> !;
}
